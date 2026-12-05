//! Gantry's HTTP API; everything sits behind the realm's `Auth`.

use crate::domain::GantryError;
use quench_auth::domain::jwt::{Claims, JwtConfig};
use quench_auth::http::middleware::auth::Auth;
use quench_core::async_trait;
use quench_http::prelude::{
    Endpoint, FromRequest, HttpError, OnPathPrefix, Request, http::StatusCode, wrap,
};
pub use quench_starter::http::domain::api_error::{ApiError, json_error};

pub mod authz;
pub mod cluster;
pub mod deployments;
pub mod info;
pub mod operations;
pub mod pulley;
pub mod resources;
pub mod targets;

/// The verified identity, if any - `Auth` puts it in the request extensions.
#[derive(Debug)]
pub struct OptionalClaims(pub Option<Claims>);

#[async_trait]
impl FromRequest for OptionalClaims {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        Ok(Self(req.extensions().get::<Claims>().cloned()))
    }
}

/// Who is making this request, for the `requested_by` column: the token's subject (a person, or an OAuth
/// client id for a machine), or `dev` when auth is switched off.
#[must_use]
pub fn actor(claims: Option<&Claims>) -> String {
    claims.map_or_else(|| "dev".to_string(), |claims| claims.sub.clone())
}

/// `Auth` over all of `/api/v1` (incl. its 404 fallback, so unmapped paths 401 not 404); what a caller may
/// *do* is checked per route against `authz`.
pub fn wrap_auth(
    app: std::sync::Arc<dyn Endpoint>,
    jwt_config: JwtConfig,
    base_path: &str,
) -> std::sync::Arc<dyn Endpoint> {
    let prefix: &'static str = Box::leak(format!("{base_path}/api/v1").into_boxed_str());
    wrap(app, OnPathPrefix::new(prefix, Auth::new(jwt_config)))
}

pub fn register_routes() {
    cluster::register_routes();
    info::register_routes();
    deployments::register_routes();
    operations::register_routes();
    pulley::register_routes();
    resources::register_routes();
    targets::register_routes();
}

impl From<GantryError> for ApiError {
    fn from(error: GantryError) -> Self {
        if error.is_unstorable_value() {
            return Self::new(
                StatusCode::BAD_REQUEST,
                "a value in the request cannot be stored: it is too long, out of range, or holds a character that is not allowed",
            );
        }

        if error.is_unique_violation() {
            return Self::new(
                StatusCode::CONFLICT,
                "a record with that identity already exists",
            );
        }

        // The database's own words (a column, a constraint, a SQLSTATE) stay in the log.
        if let GantryError::Sql(_) = &error {
            quench_log::error!("gantry: database error: {error}");
            return Self::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "the database could not complete the request",
            );
        }

        let status = match &error {
            // Not the caller's fault: deployment has no real database.
            GantryError::NotPostgres => StatusCode::SERVICE_UNAVAILABLE,
            GantryError::Sql(_) | GantryError::Plan(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };

        Self::new(status, error.to_string())
    }
}
