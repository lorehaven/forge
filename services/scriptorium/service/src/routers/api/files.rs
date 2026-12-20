//! The files of a book: a format to download or read, and the cover.

use crate::domain::books::Cover;
use crate::domain::db::{books_dir, covers_dir};
use crate::domain::{books, facets};
use crate::routers::api::{ApiError, OptionalClaims, can, json_error};
use quench_auth::domain::jwt::JwtConfig;
use quench_core::bytes::Bytes;
use quench_db::prelude::Db;
use quench_http::prelude::{Inject, Path, Query, Response, get, http::StatusCode};

fn content_type(extension: &str) -> &'static str {
    match extension {
        "epub" => "application/epub+zip",
        "pdf" => "application/pdf",
        "mobi" | "azw3" => "application/x-mobipocket-ebook",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        _ => "application/octet-stream",
    }
}

/// The bytes of a file under the books folder. The path came from the scan, but is checked again: it must stay inside.
async fn serve(root: &std::path::Path, relative: &str, download_as: Option<&str>) -> Response {
    if relative
        .split('/')
        .any(|part| part == ".." || part.is_empty())
    {
        return json_error(StatusCode::NOT_FOUND, "no such file");
    }
    let path = root.join(relative);
    let Ok(body) = tokio::fs::read(&path).await else {
        return json_error(StatusCode::NOT_FOUND, "the file is not on disk");
    };
    let extension = relative.rsplit('.').next().unwrap_or("").to_lowercase();
    let mut response = Response::from_bytes(StatusCode::OK, Bytes::from(body))
        .header("content-type", content_type(&extension))
        .header("cache-control", "private, max-age=3600");
    if let Some(name) = download_as {
        let safe: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        response = response.header(
            "content-disposition",
            format!("attachment; filename=\"{safe}\""),
        );
    }
    response
}

#[derive(Debug, Default, quench_serde::Deserialize)]
pub struct Inline {
    #[serde(default)]
    pub inline: Option<String>,
}

#[get("/api/v1/books/{id}/file/{format}")]
pub async fn file(
    Path((id, format)): Path<(String, String)>,
    Query(how): Query<Inline>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no read access here"));
    }
    let Some(path) = books::file(&db, &id, &format).await? else {
        return Ok(json_error(StatusCode::NOT_FOUND, "no such file"));
    };
    let name = path.rsplit('/').next().unwrap_or("book").to_string();
    Ok(serve(
        &books_dir(),
        &path,
        how.inline.is_none().then_some(name.as_str()),
    )
    .await)
}

#[get("/api/v1/books/{id}/cover")]
pub async fn cover(
    Path(id): Path<String>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no read access here"));
    }
    Ok(match books::cover(&db, &id).await? {
        Some(Cover::Beside(path)) => serve(&books_dir(), &path, None).await,
        Some(Cover::Cached(name)) => serve(&covers_dir(), &name, None).await,
        None => json_error(StatusCode::NOT_FOUND, "no cover"),
    })
}

/// The photo of an author, when one was found.
#[get("/api/v1/authors/{id}/photo")]
pub async fn photo(
    Path(id): Path<String>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no read access here"));
    }
    Ok(match facets::author_photo(&db, &id).await? {
        Some(name) => serve(&covers_dir(), &name, None).await,
        None => json_error(StatusCode::NOT_FOUND, "no photo"),
    })
}

pub fn register_routes() {
    let _ = file as fn(_, _, _, _, _) -> _;
    let _ = cover as fn(_, _, _, _) -> _;
    let _ = photo as fn(_, _, _, _) -> _;
}
