//! Reading the books folder again, on request.

use crate::domain::scan;
use crate::routers::api::{ApiError, OptionalClaims, can, json_error, json_ok};
use quench_auth::domain::jwt::JwtConfig;
use quench_db::prelude::Db;
use quench_http::prelude::{Inject, Response, http::StatusCode, post};
use quench_serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Scanned {
    pub books: usize,
    pub files: usize,
    pub missing: u64,
}

#[post("/api/v1/scan")]
pub async fn run(
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !can(claims.as_ref(), &config, "write") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no write access here"));
    }
    let report = scan::run(&db).await?;
    Ok(json_ok(&Scanned {
        books: report.books,
        files: report.files,
        missing: report.missing,
    }))
}

pub fn register_routes() {
    let _ = run as fn(_, _, _) -> _;
}
