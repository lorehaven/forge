//! The metadata sync: pictures of the authors and the books that have none, from Open Library and Wikipedia.
//!
//! What the folder and the EPUBs say is kept as they say it; this only fills what is missing. A picture is taken only when what
//! the catalogue found is plainly the same book or person (see `scriptorium_core::lookup`): a wrong picture is worse than none.
//! What no catalogue has is noted with the time, so a run asks again only after a month (or when asked to retry).
//!
//! The pictures are files in the covers folder (`authors/<id>.jpg`, `fetched/<id>.jpg`); the books folder is never written to.

use crate::domain::db::{ScriptoriumError, books_dir, covers_dir, pool, schema};
use crate::domain::jobs::Log;
use quench_client::transport::Client;
use quench_db::prelude::Db;
use quench_serde::Deserialize;
use scriptorium_core::lookup::{
    distinctive, looks_like_writer, same_numbered, same_person, same_title, strip_edition,
};
use scriptorium_core::{Person, encode};
use std::time::Duration;

/// How many answers in a row may fail before the run stops: the network is down, not the pictures missing.
const MAX_DOWN: u32 = 10;
/// A picture smaller than this is a placeholder, one larger is not a portrait.
const MIN_IMAGE: usize = 2 * 1024;
const MAX_IMAGE: usize = 6 * 1024 * 1024;
const USER_AGENT: &str = "Scriptorium/0.1 (ebook library metadata sync)";

/// Where the lookups go. Overridable, for a mirror or for tests.
#[derive(Debug, Clone)]
pub struct Sources {
    /// `OPENLIBRARY_URL`.
    pub openlibrary: String,
    /// `OPENLIBRARY_COVERS_URL`.
    pub covers: String,
    /// `WIKIPEDIA_URL`.
    pub wikipedia: String,
    /// `METADATA_DELAY_MS`: the pause between two requests, to be polite.
    pub delay: Duration,
}

impl Sources {
    #[must_use]
    pub fn from_env() -> Self {
        let url = |name: &str, default: &str| {
            quench_core::env::get_or(name, default)
                .trim_end_matches('/')
                .to_string()
        };
        Self {
            openlibrary: url("OPENLIBRARY_URL", "https://openlibrary.org"),
            covers: url("OPENLIBRARY_COVERS_URL", "https://covers.openlibrary.org"),
            wikipedia: url("WIKIPEDIA_URL", "https://en.wikipedia.org"),
            delay: Duration::from_millis(
                quench_core::env::get_or("METADATA_DELAY_MS", "300")
                    .parse()
                    .unwrap_or(300),
            ),
        }
    }

    /// Whether a picture may be fetched from `url`: Wikimedia's image host, or the configured Wikipedia (a mirror).
    fn allows_image(&self, url: &str) -> bool {
        url.starts_with("https://upload.wikimedia.org/") || url.starts_with(&self.wikipedia)
    }
}

/// The network did not answer.
#[derive(Debug)]
struct Down;

#[derive(Debug, Default, Deserialize)]
struct AuthorDocs {
    #[serde(default)]
    docs: Vec<AuthorDoc>,
}

#[derive(Debug, Default, Deserialize)]
struct AuthorDoc {
    #[serde(default)]
    key: String,
    #[serde(default)]
    name: String,
}

#[derive(Debug, Default, Deserialize)]
struct BookDocs {
    #[serde(default)]
    docs: Vec<BookDoc>,
}

#[derive(Debug, Default, Deserialize)]
struct BookDoc {
    #[serde(default)]
    title: String,
    #[serde(default)]
    author_name: Vec<String>,
    #[serde(default)]
    cover_i: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
struct Image {
    #[serde(default)]
    source: String,
}

#[derive(Debug, Default, Deserialize)]
struct Summary {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    thumbnail: Option<Image>,
    #[serde(default)]
    originalimage: Option<Image>,
}

/// A picture and where it came from.
struct Photo {
    bytes: Vec<u8>,
    source: &'static str,
}

/// `jpg` or `png` when the bytes are a picture of a sensible size (an error page is not).
fn extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < MIN_IMAGE {
        return None;
    }
    picture_kind(bytes)
}

/// `jpg` or `png` by what the bytes begin with, when there are not more than the most a picture may be.
fn picture_kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() > MAX_IMAGE {
        return None;
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("png")
    } else {
        None
    }
}

fn client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| e.to_string())
}

/// A page of text: none when it is not there, `Down` when nobody answered.
async fn text(http: &Client, url: &str, query: &[(&str, &str)]) -> Result<Option<String>, Down> {
    let response = http.get(url).query(query).send().await.map_err(|_| Down)?;
    if !response.status().is_success() {
        return Ok(None);
    }
    response.text().await.map(Some).map_err(|_| Down)
}

/// A picture: none when it is not there or is not a picture.
async fn picture(http: &Client, url: &str) -> Result<Option<Vec<u8>>, Down> {
    let response = http.get(url).send().await.map_err(|_| Down)?;
    if !response.status().is_success() {
        return Ok(None);
    }
    let bytes = response.bytes().await.map_err(|_| Down)?.to_vec();
    Ok(extension(&bytes).map(|_| bytes))
}

/// The Open Library id of this person, when its catalogue has them.
async fn open_library_author(
    http: &Client,
    sources: &Sources,
    person: &Person,
) -> Result<Option<String>, Down> {
    let url = format!("{}/search/authors.json", sources.openlibrary);
    let Some(body) = text(http, &url, &[("q", person.name.as_str()), ("limit", "5")]).await? else {
        return Ok(None);
    };
    let docs: AuthorDocs = quench_serde::json::from_str(&body).unwrap_or_default();
    Ok(docs
        .docs
        .into_iter()
        .find(|doc| !doc.key.is_empty() && same_person(person, &doc.name))
        .map(|doc| doc.key))
}

/// A photo of the person: Open Library's, else Wikipedia's. Also the Open Library id found on the way.
async fn author_photo(
    http: &Client,
    sources: &Sources,
    person: &Person,
    known_key: Option<&str>,
) -> Result<(Option<Photo>, Option<String>), Down> {
    let key = if let Some(key) = known_key {
        Some(key.to_string())
    } else {
        let found = open_library_author(http, sources, person).await?;
        tokio::time::sleep(sources.delay).await;
        found
    };
    if let Some(key) = &key {
        let url = format!("{}/a/olid/{key}-L.jpg?default=false", sources.covers);
        if let Some(bytes) = picture(http, &url).await? {
            return Ok((
                Some(Photo {
                    bytes,
                    source: "openlibrary",
                }),
                key.clone().into(),
            ));
        }
        tokio::time::sleep(sources.delay).await;
    }
    Ok((wikipedia_photo(http, sources, person).await?, key))
}

async fn wikipedia_photo(
    http: &Client,
    sources: &Sources,
    person: &Person,
) -> Result<Option<Photo>, Down> {
    let url = format!(
        "{}/api/rest_v1/page/summary/{}",
        sources.wikipedia,
        encode(&person.name.replace(' ', "_"))
    );
    let Some(body) = text(http, &url, &[]).await? else {
        return Ok(None);
    };
    let summary: Summary = quench_serde::json::from_str(&body).unwrap_or_default();
    let about_them = summary.kind == "standard"
        && same_person(person, &summary.title)
        && summary
            .description
            .as_deref()
            .is_some_and(looks_like_writer);
    if !about_them {
        return Ok(None);
    }
    let Some(image) = summary
        .thumbnail
        .or(summary.originalimage)
        .map(|image| image.source)
        .filter(|source| sources.allows_image(source))
    else {
        return Ok(None);
    };
    tokio::time::sleep(sources.delay).await;
    Ok(picture(http, &image).await?.map(|bytes| Photo {
        bytes,
        source: "wikipedia",
    }))
}

/// A cover for the book: by its ISBN when it has one, else by title and author.
async fn book_cover(
    http: &Client,
    sources: &Sources,
    title: &str,
    isbn: Option<&str>,
    author: Option<&Person>,
    numbered: Option<(&str, i32)>,
) -> Result<Option<Photo>, Down> {
    let found = |bytes, source| Photo { bytes, source };
    if let Some(isbn) = isbn {
        let url = format!("{}/b/isbn/{isbn}-L.jpg?default=false", sources.covers);
        if let Some(bytes) = picture(http, &url).await? {
            return Ok(Some(found(bytes, "openlibrary")));
        }
        tokio::time::sleep(sources.delay).await;
    }
    let wanted = strip_edition(title);
    let fields = "title,author_name,cover_i";
    let url = format!("{}/search.json", sources.openlibrary);
    // A book named only for its series ("Condemned", number 1) is "Condemned Book 1" in a catalogue.
    let limit = if numbered.is_some() { "10" } else { "5" };
    let mut query = vec![
        ("title", wanted.as_str()),
        ("limit", limit),
        ("fields", fields),
    ];
    if let Some(author) = author {
        query.push(("author", author.surname.as_str()));
    }
    if let Some(body) = text(http, &url, &query).await? {
        let docs: BookDocs = quench_serde::json::from_str(&body).unwrap_or_default();
        let cover = docs.docs.into_iter().find_map(|doc| {
            let id = doc.cover_i?;
            let title_fits = same_title(&wanted, &doc.title)
                || numbered.is_some_and(|(series, index)| same_numbered(series, index, &doc.title));
            let author_fits =
                author.is_none_or(|a| doc.author_name.iter().any(|n| same_person(a, n)));
            (title_fits && author_fits).then_some(id)
        });
        if let Some(id) = cover {
            tokio::time::sleep(sources.delay).await;
            let url = format!("{}/b/id/{id}-L.jpg?default=false", sources.covers);
            return Ok(picture(http, &url)
                .await?
                .map(|bytes| found(bytes, "openlibrary")));
        }
    }
    // Looser: the title alone, when it is long enough to be one book's (a translation is often filed under another author or an
    // editor), and only when the catalogue has one cover for it. Marked as such (`cover_source`), so it can be looked over.
    if numbered.is_none() && distinctive(&wanted) {
        tokio::time::sleep(sources.delay).await;
        let query = [
            ("title", wanted.as_str()),
            ("limit", "10"),
            ("fields", fields),
        ];
        let Some(body) = text(http, &url, &query).await? else {
            return Ok(None);
        };
        let docs: BookDocs = quench_serde::json::from_str(&body).unwrap_or_default();
        let covers: std::collections::BTreeSet<_> = docs
            .docs
            .iter()
            .filter(|doc| same_title(&wanted, &doc.title))
            .filter_map(|doc| doc.cover_i)
            .collect();
        if let (1, Some(id)) = (covers.len(), covers.first()) {
            tokio::time::sleep(sources.delay).await;
            let url = format!("{}/b/id/{id}-L.jpg?default=false", sources.covers);
            return Ok(picture(http, &url)
                .await?
                .map(|bytes| found(bytes, "openlibrary-title")));
        }
    }
    Ok(None)
}

/// Keeps a picture in the covers folder under `folder`, written whole. The name to store, relative to the covers folder.
async fn keep(folder: &str, id: &str, bytes: Vec<u8>) -> Result<String, ScriptoriumError> {
    let extension = picture_kind(&bytes).unwrap_or("jpg");
    let name = format!("{folder}/{id}.{extension}");
    let dir = covers_dir().join(folder);
    let target = covers_dir().join(&name);
    tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&dir)?;
        let temp = target.with_extension("tmp");
        std::fs::write(&temp, bytes)?;
        std::fs::rename(&temp, &target)
    })
    .await
    .map_err(|e| ScriptoriumError::Folder(e.to_string()))?
    .map_err(|e| ScriptoriumError::Folder(e.to_string()))?;
    Ok(name)
}

/// What one run did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub found: u32,
    pub nothing: u32,
}

fn person_of(name: String, given: String, surname: String) -> Person {
    Person {
        sort: if given.is_empty() {
            surname.clone()
        } else {
            format!("{surname}, {given}")
        },
        name,
        given,
        surname,
    }
}

async fn authors(
    db: &Db,
    http: &Client,
    sources: &Sources,
    retry: bool,
    log: &Log,
) -> Result<Counts, String> {
    let pool = pool(db).map_err(|e| e.to_string())?;
    let schema = schema();
    let rows = pool
        .query(
            &format!(
                "SELECT a.id, a.name, a.given_name, a.surname, a.ol_key FROM {schema}.authors a \
                  WHERE a.photo IS NULL \
                    AND EXISTS (SELECT 1 FROM {schema}.book_authors ba JOIN {schema}.books b ON b.id = ba.book_id AND NOT b.missing \
                                 WHERE ba.author_id = a.id) \
                    AND ($1 OR a.photo_checked_at IS NULL OR a.photo_checked_at < NOW() - INTERVAL '30 days') \
                  ORDER BY LOWER(a.sort)"
            ),
            &[&retry],
        )
        .await
        .map_err(|e| e.to_string())?;
    log.line(format!(
        "authors without a photo to look for: {}",
        rows.len()
    ));
    let (mut counts, mut down) = (Counts::default(), 0_u32);
    for row in &rows {
        let get = |e: quench_pg::Error| e.to_string();
        let id: String = row.get("id").map_err(get)?;
        let name: String = row.get("name").map_err(get)?;
        let person = person_of(
            name.clone(),
            row.get("given_name").map_err(get)?,
            row.get("surname").map_err(get)?,
        );
        let known: Option<String> = row.get("ol_key").map_err(get)?;
        match author_photo(http, sources, &person, known.as_deref()).await {
            Err(Down) => {
                down += 1;
                log.line(format!("  {name}: no answer"));
                if down >= MAX_DOWN {
                    return Err("the catalogues do not answer: stopping (try again later)".into());
                }
            }
            Ok((photo, key)) => {
                down = 0;
                if save_author(db, &id, &name, photo, key, log).await? {
                    counts.found += 1;
                } else {
                    counts.nothing += 1;
                }
            }
        }
        tokio::time::sleep(sources.delay).await;
    }
    Ok(counts)
}

/// Notes what was found of an author (a photo kept, or only that nobody has one). Whether there was a photo.
async fn save_author(
    db: &Db,
    id: &str,
    name: &str,
    photo: Option<Photo>,
    key: Option<String>,
    log: &Log,
) -> Result<bool, String> {
    let pool = pool(db).map_err(|e| e.to_string())?;
    let schema = schema();
    let Some(photo) = photo else {
        pool.execute(
            &format!(
                "UPDATE {schema}.authors SET ol_key = COALESCE($2, ol_key), photo_checked_at = NOW() WHERE id = $1"
            ),
            &[&id, &key],
        )
        .await
        .map_err(|e| e.to_string())?;
        log.line(format!("  {name}: none found"));
        return Ok(false);
    };
    let file = keep("authors", id, photo.bytes)
        .await
        .map_err(|e| e.to_string())?;
    pool.execute(
        &format!(
            "UPDATE {schema}.authors SET photo = $2, photo_source = $3, ol_key = COALESCE($4, ol_key), \
                    photo_checked_at = NOW() WHERE id = $1"
        ),
        &[&id, &file, &photo.source, &key],
    )
    .await
    .map_err(|e| e.to_string())?;
    log.line(format!("  {name}: photo from {}", photo.source));
    Ok(true)
}

async fn covers(
    db: &Db,
    http: &Client,
    sources: &Sources,
    retry: bool,
    log: &Log,
) -> Result<Counts, String> {
    let pool = pool(db).map_err(|e| e.to_string())?;
    let schema = schema();
    let rows = pool
        .query(
            &format!(
                "SELECT b.id, b.title, b.isbn, b.series_index, s.name AS series_name, a.name AS author_name, a.given_name, a.surname \
                   FROM {schema}.books b \
                   LEFT JOIN {schema}.series s ON s.id = b.series_id \
                   LEFT JOIN {schema}.book_authors ba ON ba.book_id = b.id AND ba.position = 0 \
                   LEFT JOIN {schema}.authors a ON a.id = ba.author_id \
                  WHERE NOT b.missing AND b.cover_path IS NULL AND b.cover_cache IS NULL AND b.cover_fetched IS NULL \
                    AND ($1 OR b.cover_checked_at IS NULL OR b.cover_checked_at < NOW() - INTERVAL '30 days') \
                  ORDER BY b.sort_key"
            ),
            &[&retry],
        )
        .await
        .map_err(|e| e.to_string())?;
    log.line(format!("books without a cover to look for: {}", rows.len()));
    let (mut counts, mut down) = (Counts::default(), 0_u32);
    for row in &rows {
        let get = |e: quench_pg::Error| e.to_string();
        let id: String = row.get("id").map_err(get)?;
        let title: String = row.get("title").map_err(get)?;
        let isbn: Option<String> = row.get("isbn").map_err(get)?;
        let author_name: Option<String> = row.get("author_name").map_err(get)?;
        let author = match author_name {
            Some(name) => Some(person_of(
                name,
                row.get("given_name").map_err(get)?,
                row.get("surname").map_err(get)?,
            )),
            None => None,
        };
        let series_name: Option<String> = row.get("series_name").map_err(get)?;
        let series_index: Option<i32> = row.get("series_index").map_err(get)?;
        // Only a book whose title is just its series' name is matched by its number.
        let numbered = match (series_name.as_deref(), series_index) {
            (Some(name), Some(index)) if same_title(name, &title) => Some((name, index)),
            _ => None,
        };
        match book_cover(
            http,
            sources,
            &title,
            isbn.as_deref(),
            author.as_ref(),
            numbered,
        )
        .await
        {
            Err(Down) => {
                down += 1;
                log.line(format!("  {title}: no answer"));
                if down >= MAX_DOWN {
                    return Err("the catalogues do not answer: stopping (try again later)".into());
                }
            }
            Ok(Some(photo)) => {
                down = 0;
                let file = keep("fetched", &id, photo.bytes)
                    .await
                    .map_err(|e| e.to_string())?;
                pool.execute(
                    &format!(
                        "UPDATE {schema}.books SET cover_fetched = $2, cover_source = $3, cover_checked_at = NOW() WHERE id = $1"
                    ),
                    &[&id, &file, &photo.source],
                )
                .await
                .map_err(|e| e.to_string())?;
                log.line(format!("  {title}: cover from {}", photo.source));
                counts.found += 1;
            }
            Ok(None) => {
                down = 0;
                pool.execute(
                    &format!("UPDATE {schema}.books SET cover_checked_at = NOW() WHERE id = $1"),
                    &[&id],
                )
                .await
                .map_err(|e| e.to_string())?;
                log.line(format!("  {title}: none found"));
                counts.nothing += 1;
            }
        }
        tokio::time::sleep(sources.delay).await;
    }
    Ok(counts)
}

/// The sync: photos for the authors that have none, then covers for the books that have none.
///
/// # Errors
/// The reason the run stopped: the database failed, or the catalogues did not answer ten times in a row.
pub async fn run(db: &Db, sources: &Sources, retry: bool, log: &Log) -> Result<(), String> {
    let http = client()?;
    let photos = authors(db, &http, sources, retry, log).await?;
    log.line(format!(
        "authors: {} photos found, {} without",
        photos.found, photos.nothing
    ));
    let books = covers(db, &http, sources, retry, log).await?;
    log.line(format!(
        "books: {} covers found, {} without",
        books.found, books.nothing
    ));
    let pages = first_pages(db, log).await?;
    log.line(format!(
        "first pages: {} used as covers, {} could not be",
        pages.found, pages.nothing
    ));
    Ok(())
}

/// Why page one of a PDF could not be had.
enum PageError {
    /// `pdftoppm` (poppler) is not installed.
    NoTool,
    /// It could not be read: damaged, encrypted, too slow.
    Failed,
}

/// Page one of a PDF as a JPEG about 600 pixels wide, written to `<prefix>.jpg` by `pdftoppm`.
async fn first_page(pdf: &std::path::Path, prefix: &std::path::Path) -> Result<(), PageError> {
    let mut command = tokio::process::Command::new("pdftoppm");
    command
        .args([
            "-f",
            "1",
            "-l",
            "1",
            "-jpeg",
            "-scale-to-x",
            "600",
            "-scale-to-y",
            "-1",
            "-singlefile",
        ])
        .arg(pdf)
        .arg(prefix)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let mut child = command.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            PageError::NoTool
        } else {
            PageError::Failed
        }
    })?;
    match tokio::time::timeout(Duration::from_secs(60), child.wait()).await {
        Ok(Ok(status)) if status.success() => Ok(()),
        _ => Err(PageError::Failed),
    }
}

/// For the books still without a cover that have a PDF: its first page, which is usually the cover. The last resort, after the
/// catalogues; marked `cover_source = 'pdf'`, so these can be looked over, and not made again for a book whose cover was taken off.
async fn first_pages(db: &Db, log: &Log) -> Result<Counts, String> {
    let pool = pool(db).map_err(|e| e.to_string())?;
    let schema = schema();
    let rows = pool
        .query(
            &format!(
                "SELECT b.id, b.title, f.path FROM {schema}.books b \
                   JOIN {schema}.book_files f ON f.book_id = b.id AND f.format = 'pdf' \
                  WHERE NOT b.missing AND b.cover_path IS NULL AND b.cover_cache IS NULL AND b.cover_fetched IS NULL \
                    AND b.cover_source IS DISTINCT FROM 'removed' \
                  ORDER BY b.sort_key"
            ),
            &[],
        )
        .await
        .map_err(|e| e.to_string())?;
    log.line(format!(
        "books without a cover that have a PDF: {}",
        rows.len()
    ));
    let mut counts = Counts::default();
    let folder = covers_dir().join("pdf");
    tokio::fs::create_dir_all(&folder)
        .await
        .map_err(|e| e.to_string())?;
    for row in &rows {
        let get = |e: quench_pg::Error| e.to_string();
        let id: String = row.get("id").map_err(get)?;
        let title: String = row.get("title").map_err(get)?;
        let path: String = row.get("path").map_err(get)?;
        if path.split('/').any(|part| part == ".." || part.is_empty()) {
            continue;
        }
        let file = folder.join(format!("{id}.jpg"));
        match first_page(&books_dir().join(&path), &folder.join(&id)).await {
            Err(PageError::NoTool) => {
                log.line("pdftoppm is not installed: the first pages of PDFs are not used");
                return Ok(counts);
            }
            Err(PageError::Failed) => {
                counts.nothing += 1;
                log.line(format!("  {title}: the first page could not be read"));
                continue;
            }
            Ok(()) => {}
        }
        let sensible = tokio::fs::read(&file)
            .await
            .is_ok_and(|bytes| bytes.len() >= MIN_CHOSEN && picture_kind(&bytes).is_some());
        if !sensible {
            let _ = tokio::fs::remove_file(&file).await;
            counts.nothing += 1;
            continue;
        }
        pool.execute(
            &format!(
                "UPDATE {schema}.books SET cover_fetched = $2, cover_source = 'pdf', cover_checked_at = NOW() WHERE id = $1"
            ),
            &[&id, &format!("pdf/{id}.jpg")],
        )
        .await
        .map_err(|e| e.to_string())?;
        counts.found += 1;
        log.line(format!("  {title}: the first page of the PDF used"));
    }
    Ok(counts)
}

/// What putting a cover on a book came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverChange {
    Done,
    NoSuchBook,
    /// Not a JPEG or a PNG, or too small or too big to be a cover.
    NotAPicture,
    /// The cover is the book's own (beside it or in its EPUB), which is not ours to take off.
    NotRemovable,
}

/// The smallest a cover somebody chose may be: a few hundred bytes cannot be a picture of a book.
const MIN_CHOSEN: usize = 200;

/// The most a cover that is put by hand may be, in bytes.
pub const MAX_CHOSEN: usize = MAX_IMAGE;

/// Takes the file of an online or a chosen cover away (best effort: the database no longer points at it).
async fn forget(name: Option<String>) {
    let Some(name) = name else { return };
    if ["fetched/", "manual/", "pdf/"]
        .iter()
        .any(|folder| name.starts_with(folder))
    {
        let _ = tokio::fs::remove_file(covers_dir().join(name)).await;
    }
}

/// Puts a picture a person chose as the cover of a book. It wins over the cover in the EPUB and the one beside the book, is not
/// looked for again by the sync, and a rescan leaves it.
pub async fn set_cover(db: &Db, id: &str, bytes: Vec<u8>) -> Result<CoverChange, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let Some(row) = pool
        .query_opt(
            &format!("SELECT cover_fetched FROM {schema}.books WHERE id = $1"),
            &[&id],
        )
        .await?
    else {
        return Ok(CoverChange::NoSuchBook);
    };
    if bytes.len() < MIN_CHOSEN || picture_kind(&bytes).is_none() {
        return Ok(CoverChange::NotAPicture);
    }
    let before: Option<String> = row.get("cover_fetched")?;
    let name = keep("manual", id, bytes).await?;
    pool.execute(
        &format!(
            "UPDATE {schema}.books SET cover_fetched = $2, cover_source = 'manual', cover_checked_at = NOW() WHERE id = $1"
        ),
        &[&id, &name],
    )
    .await?;
    if before.as_deref() != Some(name.as_str()) {
        forget(before).await;
    }
    Ok(CoverChange::Done)
}

/// Takes off a cover that was found online or put there by hand (the book's own cannot be). The sync does not look again for 30 days.
pub async fn remove_cover(db: &Db, id: &str) -> Result<CoverChange, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let Some(row) = pool
        .query_opt(
            &format!("SELECT cover_fetched, cover_path, cover_cache, cover_source FROM {schema}.books WHERE id = $1"),
            &[&id],
        )
        .await?
    else {
        return Ok(CoverChange::NoSuchBook);
    };
    let fetched: Option<String> = row.get("cover_fetched")?;
    let source: Option<String> = row.get("cover_source")?;
    let own = row.get::<Option<String>, _>("cover_path")?.is_some()
        || row.get::<Option<String>, _>("cover_cache")?.is_some();
    // A book's own cover under a chosen one: taking the chosen one off brings it back. Without a chosen or found one: nothing to take.
    if fetched.is_none() || (own && source.as_deref() != Some("manual")) {
        return Ok(CoverChange::NotRemovable);
    }
    pool.execute(
        &format!(
            "UPDATE {schema}.books SET cover_fetched = NULL, cover_source = 'removed', cover_checked_at = NOW() WHERE id = $1"
        ),
        &[&id],
    )
    .await?;
    forget(fetched).await;
    Ok(CoverChange::Done)
}
