//! Scriptorium's HTTP API; everything sits behind the realm's `Auth`.

use crate::domain::ScriptoriumError;
use quench_auth::domain::jwt::{Claims, JwtConfig};
use quench_auth::http::middleware::auth::Auth;
use quench_core::async_trait;
use quench_http::prelude::{
    Endpoint, FromRequest, HttpError, OnPathPrefix, Request, Response, http::StatusCode, wrap,
};
pub use quench_starter::http::domain::api_error::{ApiError, json_error};

pub mod books;
pub mod devices;
pub mod facets;
pub mod files;
pub mod jobs;
pub mod people;
pub mod reader;
pub mod scan;

/// The verified identity, if any - `Auth` puts it in the request extensions.
#[derive(Debug)]
pub struct OptionalClaims(pub Option<Claims>);

#[async_trait]
impl FromRequest for OptionalClaims {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        Ok(Self(req.extensions().get::<Claims>().cloned()))
    }
}

/// Who is making this request, for the progress rows.
#[must_use]
pub fn actor(claims: Option<&Claims>) -> String {
    claims.map_or_else(|| "dev".to_string(), |claims| claims.sub.clone())
}

/// Whether the caller may do `action` on the library. `auth_enabled` off is the realm-wide dev bypass.
#[must_use]
pub fn can(claims: Option<&Claims>, config: &JwtConfig, action: &str) -> bool {
    if !config.auth_enabled {
        return true;
    }
    claims.is_some_and(|claims| claims.can("scriptorium", action))
}

/// `Auth` over all of `/api/v1` (incl. its 404 fallback, so unmapped paths 401 not 404).
pub fn wrap_auth(
    app: std::sync::Arc<dyn Endpoint>,
    jwt_config: JwtConfig,
    base_path: &str,
) -> std::sync::Arc<dyn Endpoint> {
    let prefix: &'static str = Box::leak(format!("{base_path}/api/v1").into_boxed_str());
    wrap(app, OnPathPrefix::new(prefix, Auth::new(jwt_config)))
}

pub fn register_routes() {
    books::register_routes();
    devices::register_routes();
    facets::register_routes();
    files::register_routes();
    jobs::register_routes();
    people::register_routes();
    reader::register_routes();
    scan::register_routes();
}

pub fn json_ok<T: quench_serde::Serialize>(value: &T) -> Response {
    Response::json(StatusCode::OK, value)
        .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

impl From<ScriptoriumError> for ApiError {
    fn from(error: ScriptoriumError) -> Self {
        if error.is_unstorable_value() {
            return Self::new(
                StatusCode::BAD_REQUEST,
                "a value in the request cannot be stored: it is too long, out of range, or holds a character that is not allowed",
            );
        }
        if error.is_foreign_key_violation() {
            return Self::new(
                StatusCode::BAD_REQUEST,
                "that person or book does not exist",
            );
        }
        match &error {
            ScriptoriumError::NotPostgres | ScriptoriumError::Folder(_) => {
                Self::new(StatusCode::SERVICE_UNAVAILABLE, error.to_string())
            }
            ScriptoriumError::Sql(_) => {
                quench_log::error!("scriptorium: database error: {error}");
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
            }
        }
    }
}
