//! Sharing a conversation by link.
//!
//! A link shows a snapshot of the chat's active branch as it was when the link was made: only the messages' roles and text (no
//! files, sources, instructions or memory). Anyone with the link can read it, nobody can change it, and the person can stop
//! sharing at any time (one link, or many at once); deleting the chat takes its links with it.

use crate::domain::models::{Conversation, Share};
use crate::routers::conversations::get_conversation_message_nodes;
use crate::routers::files::Username;
use crate::routers::turns::owned_conversation;
use quench_core::async_trait;
use quench_db::prelude::{Crud, Db};
use quench_http::prelude::{
    FromRequest, HttpError, Inject, Json, Path, Request, Response, delete, get, http::StatusCode,
    post,
};
use sage_core::{Ids, Removed, ShareInfo, SharedChat, SharedMessage};

fn json<T: quench_serde::Serialize>(status: StatusCode, value: &T) -> Response {
    Response::json(status, value)
        .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

fn info(share: &Share) -> ShareInfo {
    ShareInfo {
        token: share.token.clone(),
        conversation_id: share.conversation_id.clone(),
        title: share.title.clone(),
        created_at: share.created_at.clone(),
    }
}

/// A token nobody can guess: 122 random bits.
fn new_token() -> String {
    quench_core::uuid::Uuid::new_v4().simple().to_string()
}

/// Only what looks like a token is looked up.
fn is_token(text: &str) -> bool {
    (16..=64).contains(&text.len()) && text.chars().all(|c| c.is_ascii_alphanumeric())
}

/// The links of one person, newest first.
pub async fn shares_of(db: &Db, username: &str) -> Vec<Share> {
    let mut all: Vec<Share> = db
        .repository::<Share>()
        .list()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|s| s.owner == username)
        .collect();
    all.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    all
}

/// Takes the links of these chats away (a chat that is deleted must not stay readable).
pub async fn drop_for_conversations(db: &Db, conversation_ids: &[String]) {
    let repo = db.repository::<Share>();
    for share in repo.list().await.unwrap_or_default() {
        if conversation_ids.contains(&share.conversation_id) {
            let _ = repo.delete(&share.token).await;
        }
    }
}

/// Makes the link of a conversation, or brings the one it has up to date with the chat as it is now (the link stays the same).
#[post("/api/v1/conversations/{id}/share")]
pub async fn create_share(
    username: Username,
    Path(id): Path<String>,
    Inject(db): Inject<Db>,
) -> Response {
    let username = match username.or_401() {
        Ok(username) => username,
        Err(response) => return response,
    };
    let conversation: Conversation = match owned_conversation(&db, &id, &username).await {
        Ok(Some(conversation)) => conversation,
        Ok(None) => {
            return Response::text(StatusCode::NOT_FOUND, "api_error_conversation_not_found");
        }
        Err(response) => return response,
    };
    let nodes = match get_conversation_message_nodes(&db, conversation.active_message_id.as_deref())
        .await
    {
        Ok(nodes) => nodes,
        Err(err) => return super::failure(err),
    };
    let now = quench_core::time::Time::now().to_rfc3339();
    let messages: Vec<SharedMessage> = nodes
        .into_iter()
        .filter(|m| !m.content.trim().is_empty())
        .map(|m| SharedMessage {
            role: m.role,
            content: m.content,
        })
        .collect();
    if messages.is_empty() {
        return Response::text(StatusCode::BAD_REQUEST, "api_error_nothing_to_share");
    }
    let chat = SharedChat {
        title: conversation.title.clone(),
        shared_at: now.clone(),
        messages,
    };
    let snapshot = quench_serde::json::to_string(&chat);
    let repo = db.repository::<Share>();
    let existing = shares_of(&db, &username)
        .await
        .into_iter()
        .find(|s| s.conversation_id == id);
    let (share, stored) = if let Some(mut share) = existing {
        share.title = conversation.title;
        share.snapshot = snapshot;
        share.created_at = now;
        let stored = repo.update(&share).await.map(|_| ());
        (share, stored)
    } else {
        let share = Share {
            token: new_token(),
            conversation_id: id,
            owner: username,
            title: conversation.title,
            snapshot,
            created_at: now,
        };
        let stored = repo.create(&share).await.map(|_| ());
        (share, stored)
    };
    match stored {
        Ok(()) => json(StatusCode::OK, &info(&share)),
        Err(err) => super::failure(err),
    }
}

/// Stops sharing a conversation.
#[delete("/api/v1/conversations/{id}/share")]
pub async fn delete_share(
    username: Username,
    Path(id): Path<String>,
    Inject(db): Inject<Db>,
) -> Response {
    let username = match username.or_401() {
        Ok(username) => username,
        Err(response) => return response,
    };
    let repo = db.repository::<Share>();
    for share in shares_of(&db, &username)
        .await
        .into_iter()
        .filter(|s| s.conversation_id == id)
    {
        if let Err(err) = repo.delete(&share.token).await {
            return super::failure(err);
        }
    }
    Response::new(StatusCode::NO_CONTENT)
}

/// The person's links, newest first.
#[get("/api/v1/shares")]
pub async fn list_shares(username: Username, Inject(db): Inject<Db>) -> Response {
    let username = match username.or_401() {
        Ok(username) => username,
        Err(response) => return response,
    };
    let items: Vec<ShareInfo> = shares_of(&db, &username).await.iter().map(info).collect();
    json(StatusCode::OK, &items)
}

/// Stops several links at once, by token (only the person's own are touched).
#[post("/api/v1/shares/delete")]
pub async fn delete_shares(
    username: Username,
    Json(body): Json<Ids>,
    Inject(db): Inject<Db>,
) -> Response {
    let username = match username.or_401() {
        Ok(username) => username,
        Err(response) => return response,
    };
    let repo = db.repository::<Share>();
    let mut removed = 0;
    for share in shares_of(&db, &username).await {
        if body.ids.contains(&share.token) && repo.delete(&share.token).await.is_ok() {
            removed += 1;
        }
    }
    json(StatusCode::OK, &Removed { removed })
}

async fn snapshot(db: &Db, token: &str) -> Option<SharedChat> {
    if !is_token(token) {
        return None;
    }
    let share = db.repository::<Share>().read(token).await.ok().flatten()?;
    quench_serde::json::from_str(&share.snapshot).ok()
}

/// The snapshot a link points at. No sign-in: the token is the key.
#[get("/api/v1/shared/{token}")]
pub async fn shared_json(Path(token): Path<String>, Inject(db): Inject<Db>) -> Response {
    snapshot(&db, &token).await.map_or_else(
        || Response::new(StatusCode::NOT_FOUND),
        |chat| json(StatusCode::OK, &chat).header("cache-control", "no-store"),
    )
}

/// The language a visitor asked for, from `Accept-Language`.
#[derive(Debug)]
pub struct Lang(pub String);

#[async_trait]
impl FromRequest for Lang {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        Ok(Self(
            req.header("accept-language")
                .and_then(|h| h.split([',', ';', '-']).next())
                .unwrap_or("en")
                .trim()
                .to_lowercase(),
        ))
    }
}

/// The page's words: (the person, Sage, the footer, "shared on"), in the visitor's language.
fn labels(lang: &str) -> [&'static str; 4] {
    match lang {
        "pl" => [
            "Użytkownik",
            "Sage",
            "Udostępniona rozmowa. Nie można jej zmienić.",
            "Udostępniono",
        ],
        "de" => [
            "Nutzer",
            "Sage",
            "Ein geteiltes Gespräch. Es kann nicht verändert werden.",
            "Geteilt am",
        ],
        "es" => [
            "Usuario",
            "Sage",
            "Una conversación compartida. No se puede modificar.",
            "Compartido el",
        ],
        "fr" => [
            "Utilisateur",
            "Sage",
            "Une conversation partagée. Elle ne peut pas être modifiée.",
            "Partagé le",
        ],
        _ => [
            "User",
            "Sage",
            "A shared conversation. It cannot be changed.",
            "Shared on",
        ],
    }
}

const PAGE_POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// The page of a shared conversation: plain HTML without script, safe to open from anywhere.
#[get("/ui/shared/{token}")]
pub async fn shared_page(
    Path(token): Path<String>,
    Lang(lang): Lang,
    Inject(db): Inject<Db>,
) -> Response {
    let Some(chat) = snapshot(&db, &token).await else {
        return Response::html(
            StatusCode::NOT_FOUND,
            "<!doctype html><meta charset=\"utf-8\"><meta name=\"robots\" content=\"noindex\"><title>Sage</title>\
             <body style=\"font:16px system-ui;padding:2rem\"><p>This link does not work. It may have been removed.</p>",
        )
        .header("content-security-policy", PAGE_POLICY);
    };
    Response::html(StatusCode::OK, sage_core::html::page(&chat, labels(&lang)))
        .header("content-security-policy", PAGE_POLICY)
        .header("referrer-policy", "no-referrer")
        .header("x-robots-tag", "noindex, nofollow")
        .header("cache-control", "no-store")
}

pub fn register_routes() {
    let _ = create_share as fn(_, _, _) -> _;
    let _ = delete_share as fn(_, _, _) -> _;
    let _ = list_shares as fn(_, _) -> _;
    let _ = delete_shares as fn(_, _, _) -> _;
    let _ = shared_json as fn(_, _) -> _;
    let _ = shared_page as fn(_, _, _) -> _;
}
