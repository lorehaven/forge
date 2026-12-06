use quench_db::prelude::Model;
use quench_serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub owner: String,
    pub created_at: String, // ISO 8601 string
    pub updated_at: String, // ISO 8601 string
    /// What the owner wants Sage to follow in this project's chats.
    #[serde(default)]
    pub instructions: String,
}

impl Model for Project {
    fn table_name() -> String {
        let schema = quench_core::env::get_or("DB_SCHEMA", "sage");
        format!("{schema}.projects")
    }

    fn columns() -> Vec<&'static str> {
        vec![
            "id",
            "name",
            "owner",
            "created_at",
            "updated_at",
            "instructions",
        ]
    }

    fn primary_key_name() -> String {
        "id".to_string()
    }
}

/// A person's settings: what Sage should know and follow in every chat of theirs.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct UserSettings {
    pub username: String,
    pub instructions: String,
    pub updated_at: String, // ISO 8601 string
    /// Whether Sage keeps and uses what it learns across chats.
    #[serde(default = "on")]
    pub memory_enabled: bool,
}

const fn on() -> bool {
    true
}

impl Model for UserSettings {
    fn table_name() -> String {
        let schema = quench_core::env::get_or("DB_SCHEMA", "sage");
        format!("{schema}.user_settings")
    }

    fn columns() -> Vec<&'static str> {
        vec!["username", "instructions", "updated_at", "memory_enabled"]
    }

    fn primary_key_name() -> String {
        "username".to_string()
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub active_message_id: Option<String>,
    pub owner: String,
    pub project_id: Option<String>,
    pub updated_at: String, // ISO 8601 string
}

impl Model for Conversation {
    fn table_name() -> String {
        let schema = quench_core::env::get_or("DB_SCHEMA", "sage");
        format!("{schema}.conversations")
    }

    fn columns() -> Vec<&'static str> {
        vec![
            "id",
            "title",
            "active_message_id",
            "owner",
            "project_id",
            "updated_at",
        ]
    }

    fn primary_key_name() -> String {
        "id".to_string()
    }
}

/// File statuses: "uploaded" (stored, not yet processed), "processing", "ready" (chunks + embeddings available), "failed".
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct File {
    pub id: String,
    pub owner: String,
    pub file_name: String,
    pub mime_type: String,
    pub file_size: i64,
    pub conversation_id: Option<String>,
    pub project_id: Option<String>,
    /// The user message this file was attached to; NULL while still staged in the composer.
    pub message_id: Option<String>,
    pub status: String,
    pub error_message: Option<String>,
    pub created_at: String, // ISO 8601 string
    pub updated_at: String, // ISO 8601 string
}

impl Model for File {
    fn table_name() -> String {
        let schema = quench_core::env::get_or("DB_SCHEMA", "sage");
        format!("{schema}.files")
    }

    fn columns() -> Vec<&'static str> {
        vec![
            "id",
            "owner",
            "file_name",
            "mime_type",
            "file_size",
            "conversation_id",
            "project_id",
            "message_id",
            "status",
            "error_message",
            "created_at",
            "updated_at",
        ]
    }

    fn primary_key_name() -> String {
        "id".to_string()
    }
}

/// The `embedding` vector column is intentionally not part of this model; it's written and queried through raw SQL against pgvector.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct FileChunk {
    pub id: String,
    pub file_id: String,
    pub chunk_index: i32,
    pub content: String,
    pub embedding_model: Option<String>,
    pub metadata: Option<quench_serde::Value>,
    pub created_at: String, // ISO 8601 string
}

impl Model for FileChunk {
    fn table_name() -> String {
        let schema = quench_core::env::get_or("DB_SCHEMA", "sage");
        format!("{schema}.file_chunks")
    }

    fn columns() -> Vec<&'static str> {
        vec![
            "id",
            "file_id",
            "chunk_index",
            "content",
            "embedding_model",
            "metadata",
            "created_at",
        ]
    }

    fn primary_key_name() -> String {
        "id".to_string()
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Message {
    pub id: String,
    pub conversation_id: String,
    pub parent_id: Option<String>,
    pub role: String,
    pub content: String,
    pub created_at: String, // ISO 8601 string
}

impl Model for Message {
    fn table_name() -> String {
        let schema = quench_core::env::get_or("DB_SCHEMA", "sage");
        format!("{schema}.messages")
    }

    fn columns() -> Vec<&'static str> {
        vec![
            "id",
            "conversation_id",
            "parent_id",
            "role",
            "content",
            "created_at",
        ]
    }

    fn primary_key_name() -> String {
        "id".to_string()
    }
}

/// A link to a snapshot of a conversation.
///
/// The snapshot is the active branch as it was when the link was made (JSON), so what the link shows does not change with the
/// chat, and the chat's later messages are not published by an earlier link.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Share {
    pub token: String,
    pub conversation_id: String,
    pub owner: String,
    pub title: String,
    pub snapshot: String,
    pub created_at: String, // ISO 8601 string
}

impl Model for Share {
    fn table_name() -> String {
        let schema = quench_core::env::get_or("DB_SCHEMA", "sage");
        format!("{schema}.shares")
    }

    fn columns() -> Vec<&'static str> {
        vec![
            "token",
            "conversation_id",
            "owner",
            "title",
            "snapshot",
            "created_at",
        ]
    }

    fn primary_key_name() -> String {
        "token".to_string()
    }
}

/// One thing Sage remembers about a person.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Memory {
    pub id: String,
    pub owner: String,
    pub text: String,
    pub created_at: String, // ISO 8601 string
}

impl Model for Memory {
    fn table_name() -> String {
        let schema = quench_core::env::get_or("DB_SCHEMA", "sage");
        format!("{schema}.memories")
    }

    fn columns() -> Vec<&'static str> {
        vec!["id", "owner", "text", "created_at"]
    }

    fn primary_key_name() -> String {
        "id".to_string()
    }
}
