use crate::routers::crates::access::Caller;
use crate::routers::crates::crates_storage_root;
use crate::routers::crates::store::{existing_name, lock_crate, write_atomic};
use quench_http::prelude::{Json, Path, Response, delete, get, http::StatusCode, put};
use quench_serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// On-disk path for a crate's owners file: `<root>/<n>/owners.json`.
fn owners_path(name: &str) -> PathBuf {
    PathBuf::from(crates_storage_root())
        .join(name)
        .join("owners.json")
}

/// The crate's owners; none when none were ever recorded.
///
/// # Errors
/// When the file is there but cannot be read: that must not pass for "no owners".
pub async fn load_owners(name: &str) -> std::io::Result<Vec<Owner>> {
    match tokio::fs::read(owners_path(name)).await {
        Ok(data) => quench_serde::json::from_slice(&data)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// # Errors
/// When the file cannot be written.
pub async fn save_owners(name: &str, owners: &[Owner]) -> std::io::Result<()> {
    let data = quench_serde::json::to_string_pretty(owners).into_bytes();
    write_atomic(&owners_path(name), &data).await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Owner {
    /// Monotonically assigned on add; informational only for Cargo.
    pub id: u64,
    pub login: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct OwnersRequest {
    pub users: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct OwnersResponse {
    pub users: Vec<Owner>,
}

#[derive(Debug, Serialize)]
pub struct OkResponse {
    pub ok: bool,
}

#[get("/api/v1/crates/{name}/owners")]
pub async fn list(Path(name): Path<String>) -> Response {
    let Some(name) = existing_name(&name) else {
        return not_found();
    };
    match load_owners(&name).await {
        Ok(owners) => Response::json(StatusCode::OK, &OwnersResponse { users: owners })
            .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR)),
        Err(e) => failure(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("failed to read owners: {e}"),
        ),
    }
}

#[put("/api/v1/crates/{name}/owners")]
pub async fn add(
    Path(name): Path<String>,
    caller: Caller,
    Json(body): Json<OwnersRequest>,
) -> Response {
    change(&name, &caller, &body, |owners| {
        let mut next_id = owners.iter().map(|o| o.id).max().unwrap_or(0) + 1;
        for login in &body.users {
            let login = login.trim().to_string();
            if login.is_empty() || owners.iter().any(|o| o.login.eq_ignore_ascii_case(&login)) {
                continue;
            }
            owners.push(Owner {
                id: next_id,
                login,
                name: None,
            });
            next_id += 1;
        }
    })
    .await
}

#[delete("/api/v1/crates/{name}/owners")]
pub async fn remove(
    Path(name): Path<String>,
    caller: Caller,
    Json(body): Json<OwnersRequest>,
) -> Response {
    change(&name, &caller, &body, |owners| {
        let remove_set: std::collections::HashSet<String> = body
            .users
            .iter()
            .map(|u| u.trim().to_ascii_lowercase())
            .collect();
        owners.retain(|o| !remove_set.contains(&o.login.to_ascii_lowercase()));
    })
    .await
}

/// Edits the owners of a published crate for a caller who may.
async fn change(
    name: &str,
    caller: &Caller,
    body: &OwnersRequest,
    edit: impl FnOnce(&mut Vec<Owner>) + Send,
) -> Response {
    let Some(name) = existing_name(name) else {
        return not_found();
    };
    if body.users.is_empty() {
        return failure(StatusCode::BAD_REQUEST, "users list must not be empty");
    }

    let _guard = lock_crate(&name).await;
    let mut owners = match load_owners(&name).await {
        Ok(owners) => owners,
        Err(e) => {
            return failure(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("failed to read owners: {e}"),
            );
        }
    };
    if !caller.may_change_owners(&owners) {
        return failure(
            StatusCode::FORBIDDEN,
            "only an owner of this crate or an admin may change its owners",
        );
    }

    let had_owners = !owners.is_empty();
    edit(&mut owners);
    // A crate without owners is open to every writer, so only an admin may leave it like that.
    if had_owners && owners.is_empty() && !caller.is_admin() {
        return failure(StatusCode::FORBIDDEN, "a crate keeps at least one owner");
    }

    if let Err(e) = save_owners(&name, &owners).await {
        return failure(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("failed to save owners: {e}"),
        );
    }

    Response::json(StatusCode::OK, &OkResponse { ok: true })
        .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

fn failure(status: StatusCode, detail: &str) -> Response {
    Response::json(
        status,
        &quench_serde::json!({ "errors": [{ "detail": detail }] }),
    )
    .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

fn not_found() -> Response {
    failure(StatusCode::NOT_FOUND, "crate not found")
}

pub fn register_routes() {
    let _ = list as fn(_) -> _;
    let _ = add as fn(_, _, _) -> _;
    let _ = remove as fn(_, _, _) -> _;
}
