//! Books: the list a person browses, one book, their progress and the tags.

use crate::domain::books::{self, Filter};
use crate::domain::progress::{self};
use crate::routers::api::{ApiError, OptionalClaims, actor, can, json_error, json_ok};
use quench_auth::domain::jwt::JwtConfig;
use quench_db::prelude::Db;
use quench_http::prelude::{Inject, Json, Path, Query, Response, get, http::StatusCode, put};
use quench_serde::Deserialize;
use scriptorium_core::SetProgress;

/// `?q=`, `?author=` (an id), `?series=` (an id), `?collection=`, `?tag=`, `?status=`, and the page.
#[derive(Debug, Default, Deserialize)]
pub struct BookQuery {
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub series: Option<String>,
    #[serde(default)]
    pub collection: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub page: Option<i64>,
    #[serde(default)]
    pub per_page: Option<i64>,
}

const DEFAULT_PER_PAGE: i64 = 48;
const MAX_PER_PAGE: i64 = 200;

fn present(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

#[get("/api/v1/books")]
pub async fn list(
    Query(query): Query<BookQuery>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no read access here"));
    }
    let size = query
        .per_page
        .unwrap_or(DEFAULT_PER_PAGE)
        .clamp(1, MAX_PER_PAGE);
    let page = query.page.unwrap_or(1).max(1);
    let filter = Filter {
        text: present(query.q),
        author: present(query.author),
        series: present(query.series),
        collection: present(query.collection),
        tag: present(query.tag),
        status: present(query.status),
    };
    let found = books::list(
        &db,
        &actor(claims.as_ref()),
        &filter,
        size,
        (page - 1).saturating_mul(size),
    )
    .await?;
    Ok(json_ok(&found))
}

#[get("/api/v1/books/{id}")]
pub async fn read(
    Path(id): Path<String>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no read access here"));
    }
    Ok(books::read(&db, &actor(claims.as_ref()), &id)
        .await?
        .map_or_else(
            || json_error(StatusCode::NOT_FOUND, "no such book"),
            |book| json_ok(&book),
        ))
}

/// A reader reports where they are, or marks the book read or unread.
#[put("/api/v1/books/{id}/progress")]
pub async fn set_progress(
    Path(id): Path<String>,
    Json(body): Json<SetProgress>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no read access here"));
    }
    Ok(
        match progress::set(&db, &actor(claims.as_ref()), &id, &body).await? {
            None => json_error(StatusCode::NOT_FOUND, "no such book"),
            Some(Err(refused)) => json_error(StatusCode::BAD_REQUEST, refused.text()),
            Some(Ok(state)) => json_ok(&state),
        },
    )
}

#[derive(Debug, Deserialize)]
pub struct Tags {
    pub tags: Vec<String>,
}

/// Replaces the tags of a book. Tags are shared by everyone, so this takes write access.
#[put("/api/v1/books/{id}/tags")]
pub async fn set_tags(
    Path(id): Path<String>,
    Json(body): Json<Tags>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "write") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no write access here"));
    }
    if !books::set_tags(&db, &id, &body.tags).await? {
        return Ok(json_error(StatusCode::NOT_FOUND, "no such book"));
    }
    Ok(books::read(&db, &actor(claims.as_ref()), &id)
        .await?
        .map_or_else(
            || json_error(StatusCode::NOT_FOUND, "no such book"),
            |book| json_ok(&book),
        ))
}

pub fn register_routes() {
    let _ = list as fn(_, _, _, _) -> _;
    let _ = read as fn(_, _, _, _) -> _;
    let _ = set_progress as fn(_, _, _, _, _) -> _;
    let _ = set_tags as fn(_, _, _, _, _) -> _;
}
