use crate::routers::crates::access::Caller;
use crate::routers::crates::owners::load_owners;
use crate::routers::crates::store::{lock_crate, write_atomic};
use crate::routers::crates::{
    crate_file_path, index_file_path, validate_crate_name, validate_version,
};
use quench_http::prelude::{Path, Response, delete, http::StatusCode};
use quench_serde::Serialize;

#[derive(Debug, Serialize)]
pub struct OkResponse {
    ok: bool,
}

#[delete("/api/v1/crates/{name}/{version}/yank")]
#[quench_log::instrument]
pub async fn handle(Path((name, version)): Path<(String, String)>, caller: Caller) -> Response {
    change(&name, &version, &caller, true).await
}

/// The cargo API's answer to a yank or an unyank.
pub async fn change(name: &str, version: &str, caller: &Caller, yanked: bool) -> Response {
    if !validate_crate_name(name) || !validate_version(version) {
        return not_found();
    }

    let Some(crate_path) = crate_file_path(name, version) else {
        return not_found();
    };
    if tokio::fs::metadata(&crate_path).await.is_err() {
        return not_found();
    }

    match load_owners(name).await {
        Ok(owners) if caller.may_change_versions(&owners) => {}
        Ok(_) => {
            return failure(
                StatusCode::FORBIDDEN,
                "only an owner of this crate or an admin may yank or unyank it",
            );
        }
        Err(e) => {
            quench_log::error!("Failed to read the owners of {name}: {e}");
            return failure(
                StatusCode::INTERNAL_SERVER_ERROR,
                "failed to read the crate's owners",
            );
        }
    }

    match set_yanked(name, version, yanked).await {
        Ok(true) => Response::json(StatusCode::OK, &OkResponse { ok: true })
            .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR)),
        Ok(false) => not_found(),
        Err(msg) => failure(StatusCode::INTERNAL_SERVER_ERROR, &msg),
    }
}

fn failure(status: StatusCode, detail: &str) -> Response {
    Response::json(
        status,
        &quench_serde::json!({ "errors": [{ "detail": detail }] }),
    )
    .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

/// Sets `yanked` for `version`'s index entry; also used by unyank.
#[quench_log::instrument]
pub async fn set_yanked(name: &str, version: &str, yanked_value: bool) -> Result<bool, String> {
    let Some(index_path) = index_file_path(name) else {
        return Err("failed to resolve index path".into());
    };

    let _guard = lock_crate(name).await;

    let Ok(content) = tokio::fs::read_to_string(&index_path).await else {
        return Ok(false); // no index file - version not found
    };

    let mut found = false;
    let mut new_lines: Vec<String> = Vec::new();

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            new_lines.push(String::new());
            continue;
        }

        match quench_serde::json::from_str::<quench_serde::Value>(trimmed) {
            Ok(mut record) => {
                if record.get("vers").and_then(|v| v.as_str()) == Some(version) {
                    found = true;
                    record["yanked"] = quench_serde::Value::Bool(yanked_value);
                }
                new_lines.push(quench_serde::json::to_string(&record));
            }
            Err(_) => new_lines.push(trimmed.to_string()), // preserve malformed lines as-is
        }
    }

    if !found {
        return Ok(false);
    }

    let new_content = new_lines.join("\n") + "\n";
    write_atomic(&index_path, new_content.as_bytes())
        .await
        .map_err(|e| format!("failed to write index file: {e}"))?;

    Ok(true)
}

fn not_found() -> Response {
    Response::json(
        StatusCode::NOT_FOUND,
        &quench_serde::json!({ "errors": [{ "detail": "crate or version not found" }] }),
    )
    .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

pub fn register_routes() {
    let _ = handle as fn(_, _) -> _;
}
