//! Reading the audit log, for literal administrators: `GET /api/v1/audit?name=`.

use crate::api::users::SubjectClaims;
use crate::audit;
use gatehouse_core::{AuditEntry, AuditLog};
use quench_auth::domain::auth::Role;
use quench_db::prelude::Db;
use quench_http::http::StatusCode;
use quench_http::prelude::{Inject, Query, Response, get};
use quench_serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct AuditQuery {
    /// Only what this person did, or had done to them.
    #[serde(default)]
    pub name: Option<String>,
}

/// The latest entries as they are shown.
///
/// # Errors
/// The database cannot be read.
pub async fn log(db: &Db, name: Option<String>) -> Result<AuditLog, Response> {
    let name = name.map(|name| name.trim().to_string()).unwrap_or_default();
    let rows = audit::recent(db, Some(&name)).await.map_err(|err| {
        quench_log::error!("could not read the audit log: {err}");
        Response::new(StatusCode::INTERNAL_SERVER_ERROR)
    })?;
    let entries = rows
        .into_iter()
        .map(|row| AuditEntry {
            at: row.at.format("%Y-%m-%d %H:%M:%S UTC"),
            actor: row.actor,
            action: row.action,
            target: row.target,
            detail: row.detail,
        })
        .collect();
    Ok(AuditLog { name, entries })
}

#[get("/api/v1/audit")]
pub async fn read_audit(
    subject: SubjectClaims,
    Query(query): Query<AuditQuery>,
    Inject(db): Inject<Db>,
) -> Response {
    if !subject.0.has_role(Role::Admin.as_str()) {
        return Response::new(StatusCode::FORBIDDEN);
    }
    match log(&db, query.name).await {
        Ok(log) => Response::json(StatusCode::OK, &log)
            .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR)),
        Err(response) => response,
    }
}

pub fn register_routes() {
    let _ = read_audit as fn(_, _, _) -> _;
}
