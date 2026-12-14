use crate::routers::crates::access::Caller;
use quench_http::prelude::{Path, Response, put};

#[put("/api/v1/crates/{name}/{version}/unyank")]
#[quench_log::instrument]
pub async fn handle(Path((name, version)): Path<(String, String)>, caller: Caller) -> Response {
    super::yank::change(&name, &version, &caller, false).await
}

pub fn register_routes() {
    let _ = handle as fn(_, _) -> _;
}
