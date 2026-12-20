//! Who is asking.

use crate::routers::api::{OptionalClaims, actor, json_ok};
use quench_http::prelude::{Response, get};
use quench_serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Me {
    pub username: String,
}

#[get("/api/v1/me")]
pub async fn me(OptionalClaims(claims): OptionalClaims) -> Response {
    json_ok(&Me {
        username: actor(claims.as_ref()),
    })
}

pub fn register_routes() {
    let _ = me as fn(_) -> _;
}
