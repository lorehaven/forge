//! Reading the library: lists of books narrowed by what a person browses by, and one book with its files.

use crate::domain::db::{ScriptoriumError, pool, schema};
use quench_db::prelude::Db;
use scriptorium_core::{Book, BookPage, Facet};

/// What narrows a list. Every part is optional.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub text: Option<String>,
    pub author: Option<String>,
    pub series: Option<String>,
    pub collection: Option<String>,
    pub tag: Option<String>,
    pub status: Option<String>,
}

const COLUMNS: &str = "b.id, b.title, b.series_index, b.year, b.collection, b.series_id, b.cover_path, b.cover_cache, b.cover_fetched, b.cover_source, \
    CASE WHEN b.cover_fetched IS NOT NULL AND (b.cover_source = 'manual' OR (b.cover_path IS NULL AND b.cover_cache IS NULL)) \
         THEN GREATEST(EXTRACT(EPOCH FROM b.cover_checked_at)::bigint, 1) ELSE 0 END AS cover_rev, \
    COALESCE(p.status, 'unread') AS status, COALESCE(p.percent, 0) AS percent, \
    s.name AS series_name";

/// `id<TAB>name` per line, in the order of the book's authors.
fn authors_sql(schema: &str) -> String {
    format!(
        "(SELECT string_agg(a.id || E'\\t' || COALESCE(NULLIF(a.sort, ''), a.name), E'\\n' ORDER BY ba.position) \
           FROM {schema}.book_authors ba JOIN {schema}.authors a ON a.id = ba.author_id \
          WHERE ba.book_id = b.id) AS authors, \
         (SELECT string_agg(f.format, ',' ORDER BY f.format) FROM {schema}.book_files f WHERE f.book_id = b.id) AS formats, \
         (SELECT string_agg(t.name, E'\\n' ORDER BY t.name) \
           FROM {schema}.book_tags bt JOIN {schema}.tags t ON t.id = bt.tag_id WHERE bt.book_id = b.id) AS tags"
    )
}

fn from(schema: &str) -> String {
    format!(
        "FROM {schema}.books b \
         LEFT JOIN {schema}.series s ON s.id = b.series_id \
         LEFT JOIN {schema}.progress p ON p.book_id = b.id AND p.username = $1"
    )
}

/// The WHERE shared by the page and the count: parameters 2 to 7 are the filter, in the order of `Filter`.
fn narrowing(schema: &str) -> String {
    format!(
        "WHERE NOT b.missing \
           AND ($2::text IS NULL OR b.title ILIKE '%' || $2 || '%' OR s.name ILIKE '%' || $2 || '%' OR EXISTS ( \
                SELECT 1 FROM {schema}.book_authors ba JOIN {schema}.authors a ON a.id = ba.author_id \
                 WHERE ba.book_id = b.id AND a.name ILIKE '%' || $2 || '%')) \
           AND ($3::text IS NULL OR EXISTS (SELECT 1 FROM {schema}.book_authors ba WHERE ba.book_id = b.id AND ba.author_id = $3)) \
           AND ($4::text IS NULL OR b.series_id = $4) \
           AND ($5::text IS NULL OR b.collection = $5) \
           AND ($6::text IS NULL OR EXISTS ( \
                SELECT 1 FROM {schema}.book_tags bt JOIN {schema}.tags t ON t.id = bt.tag_id \
                 WHERE bt.book_id = b.id AND t.name = $6)) \
           AND ($7::text IS NULL OR COALESCE(p.status, 'unread') = $7)"
    )
}

/// A page of books, in reading order, with this person's state for each.
pub async fn list(
    db: &Db,
    user: &str,
    filter: &Filter,
    limit: i64,
    offset: i64,
) -> Result<BookPage, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let (from, narrowing) = (from(&schema), narrowing(&schema));
    let params_total = pool
        .query_one(
            &format!("SELECT COUNT(*) AS n {from} {narrowing}"),
            &[
                &user,
                &filter.text,
                &filter.author,
                &filter.series,
                &filter.collection,
                &filter.tag,
                &filter.status,
            ],
        )
        .await?;
    let total: i64 = params_total.get("n")?;
    let rows = pool
        .query(
            &format!(
                "SELECT {COLUMNS}, {} {from} {narrowing} ORDER BY b.sort_key, b.id LIMIT $8 OFFSET $9",
                authors_sql(&schema)
            ),
            &[
                &user,
                &filter.text,
                &filter.author,
                &filter.series,
                &filter.collection,
                &filter.tag,
                &filter.status,
                &limit,
                &offset,
            ],
        )
        .await?;
    let books = rows.iter().map(book).collect::<Result<_, _>>()?;
    Ok(BookPage { books, total })
}

/// One book, or none when there is no such book.
pub async fn read(db: &Db, user: &str, id: &str) -> Result<Option<Book>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let row = pool
        .query_opt(
            &format!(
                "SELECT {COLUMNS}, {} {} WHERE b.id = $2",
                authors_sql(&schema),
                from(&schema)
            ),
            &[&user, &id],
        )
        .await?;
    row.as_ref().map(book).transpose()
}

/// The path of one format of a book under the books folder, with its size.
pub async fn file(db: &Db, id: &str, format: &str) -> Result<Option<String>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let row = pool
        .query_opt(
            &format!("SELECT path FROM {schema}.book_files WHERE book_id = $1 AND format = $2"),
            &[&id, &format],
        )
        .await?;
    row.map(|r| r.get::<String, _>("path").map_err(Into::into))
        .transpose()
}

/// Where a book's cover is.
#[derive(Debug, PartialEq, Eq)]
pub enum Cover {
    /// An image next to the book: a path under the books folder.
    Beside(String),
    /// One taken out of the EPUB, or found online: a name in the covers folder.
    Cached(String),
}

pub async fn cover(db: &Db, id: &str) -> Result<Option<Cover>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let row = pool
        .query_opt(
            &format!(
                "SELECT cover_path, cover_cache, cover_fetched, cover_source FROM {schema}.books WHERE id = $1"
            ),
            &[&id],
        )
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    // A cover chosen by hand wins over the book's own.
    if row.get::<Option<String>, _>("cover_source")?.as_deref() == Some("manual")
        && let Some(name) = row.get::<Option<String>, _>("cover_fetched")?
    {
        return Ok(Some(Cover::Cached(name)));
    }
    Ok(
        match (
            row.get::<Option<String>, _>("cover_path")?,
            row.get::<Option<String>, _>("cover_cache")?,
            row.get::<Option<String>, _>("cover_fetched")?,
        ) {
            (Some(path), _, _) => Some(Cover::Beside(path)),
            (None, Some(name), _) | (None, None, Some(name)) => Some(Cover::Cached(name)),
            (None, None, None) => None,
        },
    )
}

/// Replaces a book's tags with these (names), creating the ones that do not exist yet.
pub async fn set_tags(db: &Db, id: &str, tags: &[String]) -> Result<bool, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let exists = pool
        .query_opt(
            &format!("SELECT 1 AS one FROM {schema}.books WHERE id = $1"),
            &[&id],
        )
        .await?
        .is_some();
    if !exists {
        return Ok(false);
    }
    pool.execute(
        &format!("DELETE FROM {schema}.book_tags WHERE book_id = $1"),
        &[&id],
    )
    .await?;
    for name in tags {
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let tag = pool
            .query_one(
                &format!(
                    "INSERT INTO {schema}.tags (id, name) VALUES ($1, $2) \
                     ON CONFLICT (name) DO UPDATE SET name = EXCLUDED.name RETURNING id"
                ),
                &[&quench_core::uuid::Uuid::new_v4().to_string(), &name],
            )
            .await?;
        let tag_id: String = tag.get("id")?;
        pool.execute(
            &format!("INSERT INTO {schema}.book_tags (book_id, tag_id) VALUES ($1, $2) ON CONFLICT DO NOTHING"),
            &[&id, &tag_id],
        )
        .await?;
    }
    Ok(true)
}

fn book(row: &quench_pg::Row) -> Result<Book, ScriptoriumError> {
    let authors = row
        .get::<Option<String>, _>("authors")?
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(id, name)| Facet {
            id: id.to_string(),
            name: name.to_string(),
            count: 0,
        })
        .collect();
    let series = row
        .get::<Option<String>, _>("series_id")?
        .zip(row.get::<Option<String>, _>("series_name")?)
        .map(|(id, name)| Facet { id, name, count: 0 });
    let collection: String = row.get("collection")?;
    let split = |column: &str, on: char| -> Result<Vec<String>, ScriptoriumError> {
        Ok(row
            .get::<Option<String>, _>(column)?
            .unwrap_or_default()
            .split(on)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect())
    };
    Ok(Book {
        id: row.get("id")?,
        title: row.get("title")?,
        authors,
        series,
        series_index: row.get("series_index")?,
        year: row.get("year")?,
        collection: Facet {
            id: collection.clone(),
            name: collection,
            count: 0,
        },
        formats: split("formats", ',')?,
        tags: split("tags", '\n')?,
        has_cover: row.get::<Option<String>, _>("cover_path")?.is_some()
            || row.get::<Option<String>, _>("cover_cache")?.is_some()
            || row.get::<Option<String>, _>("cover_fetched")?.is_some(),
        cover_rev: row.get("cover_rev")?,
        status: row.get("status")?,
        percent: row.get("percent")?,
    })
}
