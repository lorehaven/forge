//! The repositories there are, for gatehouse's permission editor: it asks with a `warehouse:read` realm token, which the
//! registry protocol (`/v2`, its own tokens) does not take.

use crate::routers::docker::registry::storage::list_repositories;
use crate::routers::files::{OptionalClaims, authz};
use quench_auth::domain::jwt::JwtConfig;
use quench_http::prelude::{Inject, Response, get, http::StatusCode};
use quench_serde::Serialize;
use quench_starter::http::domain::error;

#[derive(Debug, Serialize)]
struct RepositoryEntry {
    name: String,
}

#[get("/api/v1/repositories")]
pub async fn handle(
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Response {
    if !authz::has_blanket(claims.as_ref(), &config, "read") {
        return error::response(
            StatusCode::FORBIDDEN,
            error::DENIED,
            "listing the repositories needs the warehouse:read grant",
        );
    }
    let repositories: Vec<RepositoryEntry> = list_repositories()
        .into_iter()
        .map(|name| RepositoryEntry { name })
        .collect();
    Response::json(StatusCode::OK, &repositories)
        .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

pub fn register_routes() {
    let _ = handle as fn(_, _) -> _;
}
