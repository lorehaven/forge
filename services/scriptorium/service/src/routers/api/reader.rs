//! Reading an EPUB in the browser: its chapters, and every file inside it.

use crate::domain::db::books_dir;
use crate::domain::{books, epub, progress};
use crate::routers::api::{ApiError, OptionalClaims, actor, can, json_error, json_ok};
use quench_auth::domain::jwt::JwtConfig;
use quench_core::bytes::Bytes;
use quench_db::prelude::Db;
use quench_http::prelude::{Inject, Path, Query, Response, get, http::StatusCode};
use quench_serde::Deserialize;
use scriptorium_core::reader::{Locator, span};
use scriptorium_core::{ReaderInfo, encode};

/// The service's path prefix, with no trailing slash (empty when it has none).
fn prefix() -> String {
    let base = quench_core::env::get_or("BASE_PATH", "/");
    let base = base.trim_matches('/');
    if base.is_empty() {
        String::new()
    } else {
        format!("/{base}")
    }
}

/// Where a chapter of a book is served from, as an address.
fn address(book: &str, path: &str) -> String {
    let path: Vec<String> = path.split('/').map(encode).collect();
    format!(
        "{}/api/v1/books/{}/epub/{}",
        prefix(),
        encode(book),
        path.join("/")
    )
}

async fn epub_path(db: &Db, id: &str) -> Result<Option<std::path::PathBuf>, ApiError> {
    Ok(books::file(db, id, "epub")
        .await?
        .map(|relative| books_dir().join(relative)))
}

async fn package(path: std::path::PathBuf) -> Option<epub::Package> {
    tokio::task::spawn_blocking(move || epub::load(&path))
        .await
        .ok()
        .flatten()
}

/// The chapters of a book and the one to open.
#[get("/api/v1/books/{id}/epub")]
pub async fn info(
    Path(id): Path<String>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no read access here"));
    }
    let Some(path) = epub_path(&db, &id).await? else {
        return Ok(json_error(StatusCode::NOT_FOUND, "this book has no EPUB"));
    };
    let Some(package) = package(path).await else {
        return Ok(json_error(StatusCode::NOT_FOUND, "the EPUB cannot be read"));
    };
    let place = progress::read(&db, &actor(claims.as_ref()), &id)
        .await?
        .and_then(|(_, _, locator)| locator)
        .and_then(|text| Locator::parse(&text))
        .filter(|place| place.chapter < package.chapters.len());
    #[allow(clippy::cast_possible_truncation)]
    let at = place.map_or(0, |p| (f64::from(p.at) * 1000.0).round() as i32);
    Ok(json_ok(&ReaderInfo {
        title: package.title,
        chapter: place.map_or(0, |p| p.chapter),
        chapters: package.chapters,
        at,
    }))
}

#[derive(Debug, Default, Deserialize)]
pub struct At {
    #[serde(default)]
    pub at: Option<String>,
}

/// A file of the EPUB. A chapter comes with the tracker added; every file comes under a policy that lets only the tracker run.
#[get("/api/v1/books/{id}/epub/{name:.+}")]
pub async fn file(
    Path((id, name)): Path<(String, String)>,
    Query(at): Query<At>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no read access here"));
    }
    if !epub::servable(&name) {
        return Ok(json_error(StatusCode::NOT_FOUND, "no such file"));
    }
    let Some(path) = epub_path(&db, &id).await? else {
        return Ok(json_error(StatusCode::NOT_FOUND, "this book has no EPUB"));
    };
    let script = format!("{}/ui/assets/reader.js", prefix());
    let body = {
        let (path, name) = (path.clone(), name.clone());
        tokio::task::spawn_blocking(move || epub::entry(&path, &name))
            .await
            .ok()
            .flatten()
    };
    let Some(body) = body else {
        return Ok(json_error(
            StatusCode::NOT_FOUND,
            "no such file in the book",
        ));
    };
    let kind = epub::content_type(&name);
    let policy = epub::policy(&script);
    let chapter = if kind.starts_with("text/html") {
        package(path).await.and_then(|package| {
            let index = package.chapters.iter().position(|c| c == &name)?;
            Some((index, package))
        })
    } else {
        None
    };
    let body = match chapter {
        Some((index, package)) => {
            let (base, width) = span(index, &package.weights);
            let last = package.chapters.len() - 1;
            let start = at
                .at
                .as_deref()
                .and_then(|a| a.parse::<f32>().ok())
                .filter(|a| a.is_finite())
                .unwrap_or(0.0);
            let tracker = epub::Tracker {
                api: format!("{}/api/v1", prefix()),
                script,
                book: id.clone(),
                chapter: index,
                chapters: package.chapters.len(),
                base,
                span: width,
                at: start.clamp(0.0, 1.0),
                previous: if index == 0 {
                    String::new()
                } else {
                    address(&id, &package.chapters[index - 1])
                },
                next: if index == last {
                    String::new()
                } else {
                    address(&id, &package.chapters[index + 1])
                },
            };
            epub::page(&String::from_utf8_lossy(&body), &tracker).into_bytes()
        }
        None => body,
    };
    Ok(Response::from_bytes(StatusCode::OK, Bytes::from(body))
        .header("content-type", kind)
        .header("content-security-policy", policy)
        .header("cache-control", "private, no-cache"))
}

pub fn register_routes() {
    let _ = info as fn(_, _, _, _) -> _;
    let _ = file as fn(_, _, _, _, _) -> _;
}
