//! Workbench's HTTP API; everything sits behind the realm's `Auth`.

use crate::domain::WorkbenchError;
use quench_auth::domain::jwt::{Claims, JwtConfig};
use quench_auth::http::middleware::auth::Auth;
use quench_core::async_trait;
use quench_http::prelude::{
    Endpoint, FromRequest, HttpError, OnPathPrefix, Request, Response, http::StatusCode, wrap,
};
pub use quench_starter::http::domain::api_error::{ApiError, json_error};

pub mod authz;
pub mod comments;
pub mod issue_links;
pub mod issues;
pub mod labels;
pub mod people;
pub mod projects;

/// `?page=` and `?per_page=` of a list endpoint. Without either, the whole list, as before paging existed.
#[derive(Debug, Default, quench_serde::Deserialize)]
pub struct PageQuery {
    #[serde(default)]
    pub page: Option<usize>,
    #[serde(default)]
    pub per_page: Option<usize>,
}

pub const DEFAULT_PER_PAGE: usize = 50;
pub const MAX_PER_PAGE: usize = 200;

impl PageQuery {
    /// The requested page of `items` (`page` counts from 1), and the number of the one after it, if any.
    #[must_use]
    pub fn slice<T>(&self, items: Vec<T>) -> (Vec<T>, Option<usize>) {
        if self.page.is_none() && self.per_page.is_none() {
            return (items, None);
        }
        let size = self
            .per_page
            .unwrap_or(DEFAULT_PER_PAGE)
            .clamp(1, MAX_PER_PAGE);
        let page = self.page.unwrap_or(1).max(1);
        let skip = (page - 1).saturating_mul(size);
        let next = (skip.saturating_add(size) < items.len()).then(|| page + 1);
        (items.into_iter().skip(skip).take(size).collect(), next)
    }

    /// The page as JSON, with `X-Total-Count` for the whole list and `X-Next-Page` when there is more.
    #[must_use]
    pub fn respond<T: quench_serde::Serialize>(&self, items: Vec<T>) -> Response {
        let total = items.len();
        let (page, next) = self.slice(items);
        let Ok(mut response) = Response::json(StatusCode::OK, &page) else {
            return Response::new(StatusCode::INTERNAL_SERVER_ERROR);
        };
        response = response.header("x-total-count", total.to_string());
        if let Some(next) = next {
            response = response.header("x-next-page", next.to_string());
        }
        response
    }
}

/// The verified identity, if any - `Auth` puts it in the request extensions.
#[derive(Debug)]
pub struct OptionalClaims(pub Option<Claims>);

#[async_trait]
impl FromRequest for OptionalClaims {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        Ok(Self(req.extensions().get::<Claims>().cloned()))
    }
}

/// Who is making this request, for `reporter` and `author` columns.
#[must_use]
pub fn actor(claims: Option<&Claims>) -> String {
    claims.map_or_else(|| "dev".to_string(), |claims| claims.sub.clone())
}

/// `Auth` over all of `/api/v1` (incl. its 404 fallback, so unmapped
/// paths 401 not 404); writes are guarded per-route via `authz` instead.
pub fn wrap_auth(
    app: std::sync::Arc<dyn Endpoint>,
    jwt_config: JwtConfig,
    base_path: &str,
) -> std::sync::Arc<dyn Endpoint> {
    let prefix: &'static str = Box::leak(format!("{base_path}/api/v1").into_boxed_str());
    wrap(app, OnPathPrefix::new(prefix, Auth::new(jwt_config)))
}

pub fn register_routes() {
    comments::register_routes();
    issue_links::register_routes();
    issues::register_routes();
    labels::register_routes();
    people::register_routes();
    projects::register_routes();
}

impl From<WorkbenchError> for ApiError {
    fn from(error: WorkbenchError) -> Self {
        if error.is_foreign_key_violation() {
            return Self::new(
                StatusCode::BAD_REQUEST,
                "the id given for a related record (project, issue, ...) does not exist",
            );
        }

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

        let status = match &error {
            // Not the caller's fault: deployment has no real database.
            WorkbenchError::NotPostgres => StatusCode::SERVICE_UNAVAILABLE,
            WorkbenchError::Sql(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };

        // The database's own words (a column, a constraint, a SQLSTATE) stay in the log; the caller is told only that it
        // was not their request.
        if let WorkbenchError::Sql(_) = &error {
            quench_log::error!("workbench: database error: {error}");
            return Self::new(status, "internal error");
        }
        Self::new(status, error.to_string())
    }
}
