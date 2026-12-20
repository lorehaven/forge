//! What books are browsed by: authors, series, collections and tags, each with how many books it holds.

use crate::domain::db::{ScriptoriumError, pool, schema};
use quench_db::prelude::Db;
use scriptorium_core::{Author, Facet, SeriesCard};

fn facets(rows: &[quench_pg::Row]) -> Result<Vec<Facet>, ScriptoriumError> {
    rows.iter()
        .map(|row| {
            Ok(Facet {
                id: row.get("id")?,
                name: row.get("name")?,
                count: row.get("n")?,
            })
        })
        .collect()
}

/// Every author with books (in the collection, when one is named: "" is all), by surname (then given name), with how many
/// books and whether a photo is held.
pub async fn authors(db: &Db, collection: &str) -> Result<Vec<Author>, ScriptoriumError> {
    fetch_authors(db, collection, "").await
}

/// One author as the Authors page shows them (counted over every library).
pub async fn author(db: &Db, id: &str) -> Result<Option<Author>, ScriptoriumError> {
    Ok(fetch_authors(db, "", id).await?.into_iter().next())
}

/// Puts an author's name right by hand: the parts, and the names made of them. The books keep their links; what no catalogue had a
/// photo for is looked for again under the new name. `None`: no such author.
pub async fn rename_author(
    db: &Db,
    id: &str,
    given: &str,
    surname: &str,
) -> Result<Option<Author>, ScriptoriumError> {
    let person = scriptorium_core::Person::from_parts(given, surname);
    let pool = pool(db)?;
    let schema = schema();
    let done = pool
        .execute(
            &format!(
                "UPDATE {schema}.authors SET given_name = $2, surname = $3, name = $4, sort = $5, \
                        photo_checked_at = CASE WHEN photo IS NULL THEN NULL ELSE photo_checked_at END, \
                        ol_key = CASE WHEN photo IS NULL THEN NULL ELSE ol_key END \
                  WHERE id = $1"
            ),
            &[&id, &person.given, &person.surname, &person.name, &person.sort],
        )
        .await?;
    if done == 0 {
        return Ok(None);
    }
    author(db, id).await
}

async fn fetch_authors(
    db: &Db,
    collection: &str,
    only: &str,
) -> Result<Vec<Author>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let rows = pool
        .query(
            &format!(
                "SELECT a.id, COALESCE(NULLIF(a.sort, ''), a.name) AS name, a.given_name, a.surname, (a.photo IS NOT NULL) AS has_photo, COUNT(b.id) AS n \
                   FROM {schema}.authors a \
                   JOIN {schema}.book_authors ba ON ba.author_id = a.id \
                   JOIN {schema}.books b ON b.id = ba.book_id AND NOT b.missing AND ($1 = '' OR b.collection = $1) \
                  WHERE ($2 = '' OR a.id = $2) \
                  GROUP BY a.id, a.name, a.given_name, a.surname, a.photo, a.sort \
                  ORDER BY LOWER(a.surname), LOWER(a.given_name), LOWER(a.sort)"
            ),
            &[&collection, &only],
        )
        .await?;
    rows.iter()
        .map(|row| {
            Ok(Author {
                id: row.get("id")?,
                name: row.get("name")?,
                given: row.get("given_name")?,
                surname: row.get("surname")?,
                count: row.get("n")?,
                has_photo: row.get("has_photo")?,
            })
        })
        .collect()
}

/// The file name (in the covers folder) of an author's photo.
pub async fn author_photo(db: &Db, id: &str) -> Result<Option<String>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let row = pool
        .query_opt(
            &format!("SELECT photo FROM {schema}.authors WHERE id = $1"),
            &[&id],
        )
        .await?;
    match row {
        Some(row) => Ok(row.get::<Option<String>, _>("photo")?),
        None => Ok(None),
    }
}

/// Every series (of the collection, when one is named: "" is all), by name, with its author, how many books, and up to three
/// covers to draw it with.
pub async fn series(db: &Db, collection: &str) -> Result<Vec<SeriesCard>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let rows = pool
        .query(
            &format!(
                "SELECT s.id, s.name, a.id AS author_id, COALESCE(NULLIF(a.sort, ''), a.name) AS author_name, COUNT(b.id) AS n, \
                        (SELECT string_agg(x.id, ',' ORDER BY x.series_index NULLS LAST, x.sort_key) FROM ( \
                            SELECT c.id, c.series_index, c.sort_key FROM {schema}.books c \
                             WHERE c.series_id = s.id AND NOT c.missing AND ($1 = '' OR c.collection = $1) \
                               AND (c.cover_path IS NOT NULL OR c.cover_cache IS NOT NULL OR c.cover_fetched IS NOT NULL) \
                             ORDER BY c.series_index NULLS LAST, c.sort_key LIMIT 3) x) AS covers \
                   FROM {schema}.series s \
                   JOIN {schema}.books b ON b.series_id = s.id AND NOT b.missing AND ($1 = '' OR b.collection = $1) \
                   LEFT JOIN {schema}.authors a ON a.id = s.author_id \
                  GROUP BY s.id, s.name, a.id, a.name, a.sort \
                  ORDER BY LOWER(s.name), s.id"
            ),
            &[&collection],
        )
        .await?;
    rows.iter()
        .map(|row| {
            let author = match (
                row.get::<Option<String>, _>("author_id")?,
                row.get::<Option<String>, _>("author_name")?,
            ) {
                (Some(id), Some(name)) => Some(Facet { id, name, count: 0 }),
                _ => None,
            };
            let covers: Option<String> = row.get("covers")?;
            Ok(SeriesCard {
                id: row.get("id")?,
                name: row.get("name")?,
                author,
                count: row.get("n")?,
                covers: covers
                    .unwrap_or_default()
                    .split(',')
                    .filter(|id| !id.is_empty())
                    .map(str::to_string)
                    .collect(),
            })
        })
        .collect()
}

/// The top-level folders of the books folder.
pub async fn collections(db: &Db) -> Result<Vec<Facet>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let rows = pool
        .query(
            &format!(
                "SELECT collection AS id, collection AS name, COUNT(*) AS n FROM {schema}.books \
                  WHERE NOT missing GROUP BY collection ORDER BY LOWER(collection)"
            ),
            &[],
        )
        .await?;
    facets(&rows)
}

/// The tags of the books of the collection ("" is all of them).
pub async fn tags(db: &Db, collection: &str) -> Result<Vec<Facet>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let rows = pool
        .query(
            &format!(
                "SELECT t.name AS id, t.name, COUNT(b.id) AS n FROM {schema}.tags t \
                   JOIN {schema}.book_tags bt ON bt.tag_id = t.id \
                   JOIN {schema}.books b ON b.id = bt.book_id AND NOT b.missing AND ($1 = '' OR b.collection = $1) \
                  GROUP BY t.name ORDER BY LOWER(t.name)"
            ),
            &[&collection],
        )
        .await?;
    facets(&rows)
}
