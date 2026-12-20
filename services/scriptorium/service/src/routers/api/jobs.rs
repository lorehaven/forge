//! The background job: the metadata sync (photos of authors and covers of books, from Open Library and Wikipedia).

use crate::domain::jobs::Jobs;
use crate::domain::metadata::{self, Sources};
use crate::routers::api::{OptionalClaims, can, json_error, json_ok};
use quench_auth::domain::jwt::JwtConfig;
use quench_db::prelude::Db;
use quench_http::prelude::{Inject, Json, Query, Response, get, http::StatusCode, post};
use scriptorium_core::{StartJob, Started};

/// The jobs that can be started.
pub const NAMES: [&str; 1] = ["metadata"];

/// Starts the sync, unless one runs: `409` then.
#[post("/api/v1/jobs")]
pub async fn start(
    Json(body): Json<StartJob>,
    Inject(jobs): Inject<Jobs>,
    Inject(db): Inject<Db>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Response {
    if !can(claims.as_ref(), &config, "write") {
        return json_error(StatusCode::FORBIDDEN, "no write access here");
    }
    if !NAMES.contains(&body.name.as_str()) {
        return json_error(StatusCode::BAD_REQUEST, "no such job");
    }
    let retry = body.retry;
    let started = jobs.start(&body.name, move |log| async move {
        metadata::run(&db, &Sources::from_env(), retry, &log).await
    });
    if started {
        json_ok(&Started { started: true })
    } else {
        Response::json(StatusCode::CONFLICT, &Started { started: false })
            .unwrap_or_else(|_| Response::new(StatusCode::CONFLICT))
    }
}

#[derive(Debug, Default, quench_serde::Deserialize)]
pub struct From {
    #[serde(default)]
    pub from: Option<u64>,
}

/// The job and its log from an offset.
#[get("/api/v1/job")]
pub async fn read(
    Query(query): Query<From>,
    Inject(jobs): Inject<Jobs>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Response {
    if !can(claims.as_ref(), &config, "read") {
        return json_error(StatusCode::FORBIDDEN, "no read access here");
    }
    json_ok(&jobs.read(query.from.unwrap_or(0)))
}

pub fn register_routes() {
    let _ = start as fn(_, _, _, _, _) -> _;
    let _ = read as fn(_, _, _, _) -> _;
}
