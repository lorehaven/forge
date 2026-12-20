//! What books are browsed by.

use crate::domain::facets;
use crate::routers::api::{ApiError, OptionalClaims, can, json_error, json_ok};
use quench_auth::domain::jwt::JwtConfig;
use quench_db::prelude::Db;
use quench_http::prelude::{Inject, Query, Response, get, http::StatusCode};
use quench_serde::Deserialize;

/// `?collection=`: the library (a top-level folder) the lists are of; none or empty is all of them.
#[derive(Debug, Default, Deserialize)]
pub struct Scope {
    #[serde(default)]
    pub collection: Option<String>,
}

impl Scope {
    fn name(&self) -> &str {
        self.collection.as_deref().map_or("", str::trim)
    }
}

#[get("/api/v1/authors")]
pub async fn authors(
    Query(scope): Query<Scope>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no read access here"));
    }
    Ok(json_ok(&facets::authors(&db, scope.name()).await?))
}

#[get("/api/v1/series")]
pub async fn series(
    Query(scope): Query<Scope>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no read access here"));
    }
    Ok(json_ok(&facets::series(&db, scope.name()).await?))
}

#[get("/api/v1/collections")]
pub async fn collections(
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no read access here"));
    }
    Ok(json_ok(&facets::collections(&db).await?))
}

#[get("/api/v1/tags")]
pub async fn tags(
    Query(scope): Query<Scope>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "read") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no read access here"));
    }
    Ok(json_ok(&facets::tags(&db, scope.name()).await?))
}

pub fn register_routes() {
    let _ = authors as fn(_, _, _, _) -> _;
    let _ = series as fn(_, _, _, _) -> _;
    let _ = collections as fn(_, _, _) -> _;
    let _ = tags as fn(_, _, _, _) -> _;
}
