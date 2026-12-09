//! Folio's HTTP API; everything under `/api/v1` sits behind the realm's `Auth`, and each route checks the caller's grants and
//! that the set is theirs (see [`authz`]).

use quench_auth::domain::jwt::JwtConfig;
use quench_auth::http::middleware::auth::Auth;
use quench_http::prelude::{Endpoint, OnPathPrefix, Response, http::StatusCode, wrap};
use quench_serde::Serialize;

use crate::store::{StoreError, sets};
use folio_core::wire::Problem;

pub mod authz;
pub mod learn;
pub mod library;
pub mod sharing;

use authz::Access;

/// `Auth` over all of `/api/v1` (incl. its 404 fallback, so unmapped paths 401 not 404).
pub fn wrap_auth(
    app: std::sync::Arc<dyn Endpoint>,
    jwt_config: JwtConfig,
    base_path: &str,
) -> std::sync::Arc<dyn Endpoint> {
    let prefix: &'static str = Box::leak(protected_prefix(base_path).into_boxed_str());
    wrap(app, OnPathPrefix::new(prefix, Auth::new(jwt_config)))
}

/// The path prefix `Auth` guards. `BASE_PATH=/` is "/" after normalising: without the trim the prefix would be `//api/v1`
/// and protect nothing.
#[must_use]
pub fn protected_prefix(base_path: &str) -> String {
    format!("{}/api/v1", base_path.trim_end_matches('/'))
}

pub fn ok<T: Serialize>(value: &T) -> Response {
    Response::json(StatusCode::OK, value)
        .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

pub fn created<T: Serialize>(value: &T) -> Response {
    Response::json(StatusCode::CREATED, value)
        .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

#[must_use]
pub fn no_content() -> Response {
    Response::new(StatusCode::NO_CONTENT)
}

#[must_use]
pub fn problem(status: StatusCode, message: &str, field: &str) -> Response {
    Response::json(
        status,
        &Problem {
            error: message.to_string(),
            field: field.to_string(),
        },
    )
    .unwrap_or_else(|_| Response::new(status))
}

#[must_use]
pub fn forbidden() -> Response {
    problem(StatusCode::FORBIDDEN, "you may not do that", "")
}

#[must_use]
pub fn missing(what: &str) -> Response {
    problem(StatusCode::NOT_FOUND, &format!("no such {what}"), "")
}

/// A store failure as the answer to give: a form field that cannot be saved is the caller's to fix, the rest is ours.
#[must_use]
pub fn failed(e: &StoreError) -> Response {
    match e {
        StoreError::Invalid { field, message } => {
            problem(StatusCode::UNPROCESSABLE_ENTITY, message, field)
        }
        other => {
            quench_log::error!("folio: {other}");
            problem(
                StatusCode::INTERNAL_SERVER_ERROR,
                "the database refused",
                "",
            )
        }
    }
}

#[must_use]
pub fn done(r: Result<(), StoreError>) -> Response {
    match r {
        Ok(()) => no_content(),
        Err(e) => failed(&e),
    }
}

#[must_use]
pub fn found(r: Result<bool, StoreError>, what: &str) -> Response {
    match r {
        Ok(true) => no_content(),
        Ok(false) => missing(what),
        Err(e) => failed(&e),
    }
}

/// Lets a caller who may read (or write) through when the set is theirs; otherwise the answer to give.
pub async fn guard(access: &Access, set: &str, write: bool) -> Result<(), Response> {
    if write && !access.can_write() || !write && !access.can_read() {
        return Err(forbidden());
    }
    match sets::owns(access.who(), set).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(missing("set")),
        Err(e) => Err(failed(&e)),
    }
}

pub fn register_routes() {
    library::register_routes();
    learn::register_routes();
    sharing::register_routes();
}
