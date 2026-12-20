//! Reading the books folder into the database. The folder is only read, never written; a book that is no longer there
//! is marked missing (its readers' progress stays), and comes back when the files do.

use crate::domain::db::{ScriptoriumError, books_dir, covers_dir, pool, schema};
use quench_core::uuid::Uuid;
use quench_db::prelude::Db;
use scriptorium_core::opf::{self, Meta};
use scriptorium_core::{Entry, group};
use std::path::{Path, PathBuf};

/// What a scan found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Report {
    pub books: usize,
    pub files: usize,
    pub missing: u64,
}

/// Every file under `root`, as its path relative to it (with `/`) and its size. Unreadable folders are skipped.
fn walk(root: &Path) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for item in read.flatten() {
            let path = item.path();
            let Ok(kind) = item.file_type() else {
                continue;
            };
            if kind.is_dir() {
                stack.push(path);
            } else if kind.is_file()
                && let Ok(rel) = path.strip_prefix(root)
            {
                let parts: Vec<_> = rel.iter().map(|p| p.to_string_lossy()).collect();
                let size = item.metadata().map_or(0, |m| m.len());
                out.push((parts.join("/"), size));
            }
        }
    }
    out
}

/// `Surname, Given|series|0003|title`: the order books are listed in.
fn sort_key(entry: &Entry) -> String {
    let author = entry
        .authors
        .first()
        .map_or(String::new(), |a| a.sort.to_lowercase());
    format!(
        "{author}|{}|{:04}|{}",
        entry.series.as_deref().unwrap_or("").to_lowercase(),
        entry.series_index.unwrap_or(9999),
        entry.title.to_lowercase()
    )
}

/// Reads the books folder (`BOOKS_DIR`) and brings the database to what is in it.
pub async fn run(db: &Db) -> Result<Report, ScriptoriumError> {
    run_in(db, &books_dir()).await
}

/// Reads `root` and brings the database to what is in it.
pub async fn run_in(db: &Db, root: &Path) -> Result<Report, ScriptoriumError> {
    let root = root.to_path_buf();
    let walked = {
        let root = root.clone();
        tokio::task::spawn_blocking(move || walk(&root))
            .await
            .map_err(|e| ScriptoriumError::Folder(e.to_string()))?
    };
    if walked.is_empty() && !root.is_dir() {
        return Err(ScriptoriumError::Folder(root.display().to_string()));
    }
    let sizes: std::collections::HashMap<&str, u64> =
        walked.iter().map(|(p, s)| (p.as_str(), *s)).collect();
    let paths: Vec<String> = walked.iter().map(|(p, _)| p.clone()).collect();
    let entries = group(&paths);

    let scan_id = Uuid::new_v4().to_string();
    let mut files = 0;
    for entry in &entries {
        files += entry.files.len();
        store(db, &root, entry, &scan_id, &sizes).await?;
    }

    let pool = pool(db)?;
    let schema = schema();
    let missing = pool
        .execute(
            &format!("UPDATE {schema}.books SET missing = TRUE WHERE scan_id IS DISTINCT FROM $1 AND NOT missing"),
            &[&scan_id],
        )
        .await?;
    Ok(Report {
        books: entries.len(),
        files,
        missing,
    })
}

/// What the EPUB said of itself, kept between scans.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Known {
    size: Option<i64>,
    title: Option<String>,
    series: Option<String>,
    index: Option<i32>,
    isbn: Option<String>,
}

/// What the folder says, with what the EPUB says laid over it: the series a path did not name, and a title where the
/// folder only repeats the series name.
fn overlay(entry: &Entry, known: &Known) -> Entry {
    let mut out = entry.clone();
    let weak = entry
        .series
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case(&entry.title));
    if let Some(title) = known.title.as_ref().filter(|_| weak) {
        out.title.clone_from(title);
    }
    if entry.series.is_none()
        && let Some(series) = &known.series
    {
        out.series = Some(series.clone());
        out.series_index = known.index;
    }
    out
}

async fn store(
    db: &Db,
    root: &Path,
    entry: &Entry,
    scan_id: &str,
    sizes: &std::collections::HashMap<&str, u64>,
) -> Result<(), ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();

    let (known, cover) = read_known(db, root, entry, sizes).await?;
    let effective = overlay(entry, &known);

    let (author_ids, series_id) = name_links(db, &effective).await?;

    let row = pool
        .query_one(
            &format!(
                "INSERT INTO {schema}.books \
                   (id, key, title, sort_key, collection, series_id, series_index, year, cover_path, opf_path, scan_id, \
                    meta_size, meta_title, meta_series, meta_series_index, isbn) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16) \
                 ON CONFLICT (key) DO UPDATE SET \
                   scan_id = EXCLUDED.scan_id, missing = FALSE, \
                   cover_path = EXCLUDED.cover_path, opf_path = EXCLUDED.opf_path, \
                   meta_size = EXCLUDED.meta_size, meta_title = EXCLUDED.meta_title, \
                   meta_series = EXCLUDED.meta_series, meta_series_index = EXCLUDED.meta_series_index, \
                   isbn = EXCLUDED.isbn, \
                   title = CASE WHEN {schema}.books.locked THEN {schema}.books.title ELSE EXCLUDED.title END, \
                   sort_key = CASE WHEN {schema}.books.locked THEN {schema}.books.sort_key ELSE EXCLUDED.sort_key END, \
                   series_id = CASE WHEN {schema}.books.locked THEN {schema}.books.series_id ELSE EXCLUDED.series_id END, \
                   series_index = CASE WHEN {schema}.books.locked THEN {schema}.books.series_index ELSE EXCLUDED.series_index END, \
                   year = CASE WHEN {schema}.books.locked THEN {schema}.books.year ELSE EXCLUDED.year END \
                 RETURNING id, locked"
            ),
            &[
                &Uuid::new_v4().to_string(),
                &entry.key,
                &effective.title,
                &sort_key(&effective),
                &effective.collection,
                &series_id,
                &effective.series_index,
                &effective.year,
                &entry.cover,
                &entry.opf,
                &scan_id,
                &known.size,
                &known.title,
                &known.series,
                &known.index,
                &known.isbn,
            ],
        )
        .await?;
    let book_id: String = row.get("id")?;
    let locked: bool = row.get("locked")?;

    if !locked {
        pool.execute(
            &format!("DELETE FROM {schema}.book_authors WHERE book_id = $1"),
            &[&book_id],
        )
        .await?;
        for (position, author_id) in author_ids.iter().enumerate() {
            let position = i32::try_from(position).unwrap_or(i32::MAX);
            pool.execute(
                &format!(
                    "INSERT INTO {schema}.book_authors (book_id, author_id, position) VALUES ($1, $2, $3) \
                     ON CONFLICT DO NOTHING"
                ),
                &[&book_id, author_id, &position],
            )
            .await?;
        }
    }

    replace_files(db, &book_id, entry, sizes).await?;
    if entry.cover.is_none()
        && let Some((bytes, extension)) = cover
    {
        keep_cover(db, &book_id, bytes, &extension).await?;
    }
    Ok(())
}

/// What an EPUB holds, read from the file: its package metadata and its cover image with the extension to keep it by.
type Extracted = (Meta, Option<(Vec<u8>, String)>);

fn read_epub(path: &Path) -> Option<Extracted> {
    const LIMIT: u64 = 32 * 1024 * 1024;
    let mut zip = quench_archive::zip::Archive::new(std::fs::File::open(path).ok()?).ok()?;
    let container =
        String::from_utf8(zip.read_by_name("META-INF/container.xml", LIMIT).ok()?).ok()?;
    let package = opf::rootfile(&container)?;
    let meta = opf::parse(&String::from_utf8_lossy(
        &zip.read_by_name(&package, LIMIT).ok()?,
    ));
    let cover = meta.cover.as_deref().and_then(|href| {
        let inside = opf::resolve(&package, href);
        let extension = inside
            .rsplit('.')
            .next()
            .map(str::to_lowercase)
            .filter(|e| matches!(e.as_str(), "jpg" | "jpeg" | "png" | "gif" | "webp"))?;
        Some((zip.read_by_name(&inside, LIMIT).ok()?, extension))
    });
    Some((meta, cover))
}

async fn read_known(
    db: &Db,
    root: &Path,
    entry: &Entry,
    sizes: &std::collections::HashMap<&str, u64>,
) -> Result<(Known, Option<(Vec<u8>, String)>), ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    // What was read of the EPUB last time, and whether it has to be read again.
    let epub = entry.files.iter().find(|f| f.format == "epub");
    let epub_size = epub.map(|f| {
        i64::try_from(sizes.get(f.path.as_str()).copied().unwrap_or(0)).unwrap_or(i64::MAX)
    });
    let before = pool
        .query_opt(
            &format!("SELECT meta_size, meta_title, meta_series, meta_series_index, isbn FROM {schema}.books WHERE key = $1"),
            &[&entry.key],
        )
        .await?;
    let mut known = match &before {
        Some(row) => Known {
            size: row.get("meta_size")?,
            title: row.get("meta_title")?,
            series: row.get("meta_series")?,
            index: row.get("meta_series_index")?,
            isbn: row.get("isbn")?,
        },
        None => Known::default(),
    };
    let mut cover: Option<(Vec<u8>, String)> = None;
    if let (Some(epub), Some(size)) = (epub, epub_size)
        && known.size != Some(size)
    {
        let path = root.join(&epub.path);
        let read = tokio::task::spawn_blocking(move || read_epub(&path))
            .await
            .map_err(|e| ScriptoriumError::Folder(e.to_string()))?;
        // An EPUB that cannot be read is noted at its size all the same, so it is not opened again until it changes.
        known = Known {
            size: Some(size),
            ..Known::default()
        };
        if let Some((meta, image)) = read {
            known.title = meta.title;
            known.series = meta.series;
            known.index = meta.series_index;
            known.isbn = meta.isbn;
            cover = image;
        }
    }
    Ok((known, cover))
}

async fn replace_files(
    db: &Db,
    book_id: &str,
    entry: &Entry,
    sizes: &std::collections::HashMap<&str, u64>,
) -> Result<(), ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    pool.execute(
        &format!("DELETE FROM {schema}.book_files WHERE book_id = $1"),
        &[&book_id],
    )
    .await?;
    for file in &entry.files {
        let size =
            i64::try_from(sizes.get(file.path.as_str()).copied().unwrap_or(0)).unwrap_or(i64::MAX);
        pool.execute(
            &format!(
                "INSERT INTO {schema}.book_files (book_id, format, path, size) VALUES ($1, $2, $3, $4) \
                 ON CONFLICT (book_id, format) DO UPDATE SET path = EXCLUDED.path, size = EXCLUDED.size"
            ),
            &[&book_id, &file.format, &file.path, &size],
        )
        .await?;
    }

    Ok(())
}

/// Keeps a cover taken out of an EPUB in the covers folder, and notes it on the book.
async fn keep_cover(
    db: &Db,
    book_id: &str,
    bytes: Vec<u8>,
    extension: &str,
) -> Result<(), ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let name = format!("{book_id}.{extension}");
    let dir = covers_dir();
    let target = dir.join(&name);
    let written = tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(target, bytes))
    })
    .await
    .map_err(|e| ScriptoriumError::Folder(e.to_string()))?;
    if written.is_ok() {
        pool.execute(
            &format!("UPDATE {schema}.books SET cover_cache = $2 WHERE id = $1"),
            &[&book_id, &name],
        )
        .await?;
    }
    Ok(())
}

/// The ids of a book's authors, in order, and of its series, each created when it is new.
async fn name_links(
    db: &Db,
    effective: &Entry,
) -> Result<(Vec<String>, Option<String>), ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let mut author_ids = Vec::new();
    for author in &effective.authors {
        let row = pool
            .query_one(
                &format!(
                    "INSERT INTO {schema}.authors (id, key, name, sort, given_name, surname) VALUES ($1, $2, $3, $4, $5, $6) \
                     ON CONFLICT (key) DO UPDATE SET key = EXCLUDED.key RETURNING id"
                ),
                &[
                    &Uuid::new_v4().to_string(),
                    &author.key(),
                    &author.name,
                    &author.sort,
                    &author.given,
                    &author.surname,
                ],
            )
            .await?;
        author_ids.push(row.get::<String, _>("id")?);
    }

    let series_id: Option<String> = match &effective.series {
        Some(name) => {
            let owner = effective
                .authors
                .first()
                .map(scriptorium_core::Person::key)
                .unwrap_or_default();
            let key = format!("{owner}|{}", name.to_lowercase());
            let row = pool
                .query_one(
                    &format!(
                        "INSERT INTO {schema}.series (id, key, name, author_id) VALUES ($1, $2, $3, $4) \
                         ON CONFLICT (key) DO UPDATE SET author_id = COALESCE({schema}.series.author_id, EXCLUDED.author_id) \
                         RETURNING id"
                    ),
                    &[&Uuid::new_v4().to_string(), &key, name, &author_ids.first()],
                )
                .await?;
            Some(row.get::<String, _>("id")?)
        }
        None => None,
    };
    Ok((author_ids, series_id))
}
