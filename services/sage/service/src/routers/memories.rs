//! What Sage remembers about a person across chats: read, add, forget (one, several, all) and switch learning on or off.

use crate::domain::models::{Memory, UserSettings};
use crate::routers::files::Username;
use quench_db::prelude::{Crud, Db};
use quench_http::prelude::{Inject, Json, Path, Response, delete, get, http::StatusCode, post};
use sage_core::{Ids, MemoryItem, MemorySwitch, MemoryView, NewMemory, Removed};

fn json<T: quench_serde::Serialize>(status: StatusCode, value: &T) -> Response {
    Response::json(status, value)
        .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

fn item(memory: Memory) -> MemoryItem {
    MemoryItem {
        id: memory.id,
        text: memory.text,
        created_at: memory.created_at,
    }
}

/// What is remembered, newest first, and whether learning is on.
#[get("/api/v1/memories")]
pub async fn get_memories(username: Username, Inject(db): Inject<Db>) -> Response {
    let username = match username.or_401() {
        Ok(username) => username,
        Err(response) => return response,
    };
    let mut items: Vec<MemoryItem> = crate::memory::items(&db, &username)
        .await
        .into_iter()
        .map(item)
        .collect();
    items.reverse();
    json(
        StatusCode::OK,
        &MemoryView {
            enabled: crate::memory::enabled(&db, &username).await,
            items,
        },
    )
}

/// Adds something the person wants Sage to remember. A fact that is known already is not added twice (the answer is then 200
/// with the one that was there; a new one is 201).
#[post("/api/v1/memories")]
pub async fn add_memory(
    username: Username,
    Json(body): Json<NewMemory>,
    Inject(db): Inject<Db>,
) -> Response {
    let username = match username.or_401() {
        Ok(username) => username,
        Err(response) => return response,
    };
    if crate::memory::clean_fact(&body.text).is_none() {
        return Response::text(StatusCode::BAD_REQUEST, "api_error_empty_memory");
    }
    crate::memory::remember(&db, &username, &body.text)
        .await
        .map_or_else(
            || Response::text(StatusCode::CONFLICT, "api_error_memory_known"),
            |memory| json(StatusCode::CREATED, &item(memory)),
        )
}

/// Forgets one thing.
#[delete("/api/v1/memories/{id}")]
pub async fn forget_memory(
    username: Username,
    Path(id): Path<String>,
    Inject(db): Inject<Db>,
) -> Response {
    let username = match username.or_401() {
        Ok(username) => username,
        Err(response) => return response,
    };
    let repo = db.repository::<Memory>();
    match repo.read(&id).await {
        Ok(Some(memory)) if memory.owner == username => match repo.delete(&id).await {
            Ok(()) => Response::new(StatusCode::NO_CONTENT),
            Err(err) => super::failure(err),
        },
        Ok(Some(_)) => Response::new(StatusCode::FORBIDDEN),
        Ok(None) => Response::new(StatusCode::NO_CONTENT),
        Err(err) => super::failure(err),
    }
}

/// Forgets several things at once (only the person's own are touched).
#[post("/api/v1/memories/delete")]
pub async fn forget_memories(
    username: Username,
    Json(body): Json<Ids>,
    Inject(db): Inject<Db>,
) -> Response {
    let username = match username.or_401() {
        Ok(username) => username,
        Err(response) => return response,
    };
    let repo = db.repository::<Memory>();
    let mut removed = 0;
    for memory in crate::memory::items(&db, &username).await {
        if body.ids.contains(&memory.id) && repo.delete(&memory.id).await.is_ok() {
            removed += 1;
        }
    }
    json(StatusCode::OK, &Removed { removed })
}

/// Switches learning (and using) memory on or off. What is stored stays, so switching it on again brings it back.
#[post("/api/v1/memories/switch")]
pub async fn switch_memory(
    username: Username,
    Json(body): Json<MemorySwitch>,
    Inject(db): Inject<Db>,
) -> Response {
    let username = match username.or_401() {
        Ok(username) => username,
        Err(response) => return response,
    };
    let repo = db.repository::<UserSettings>();
    let stored = match repo.read(&username).await {
        Ok(Some(mut settings)) => {
            settings.memory_enabled = body.enabled;
            repo.update(&settings).await.map(|_| ())
        }
        Ok(None) => repo
            .create(&UserSettings {
                username,
                instructions: String::new(),
                updated_at: quench_core::time::Time::now().to_rfc3339(),
                memory_enabled: body.enabled,
            })
            .await
            .map(|_| ()),
        Err(err) => Err(err),
    };
    match stored {
        Ok(()) => json(StatusCode::OK, &body),
        Err(err) => super::failure(err),
    }
}

pub fn register_routes() {
    let _ = get_memories as fn(_, _) -> _;
    let _ = add_memory as fn(_, _, _) -> _;
    let _ = forget_memory as fn(_, _, _) -> _;
    let _ = forget_memories as fn(_, _, _) -> _;
    let _ = switch_memory as fn(_, _, _) -> _;
}
