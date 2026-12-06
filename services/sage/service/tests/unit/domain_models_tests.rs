//! `domain/models.rs`'s `Model` impls - `table_name`/`columns`/`primary_key_name`.

use crate::env_support::env_lock;
use quench_db::prelude::Model;
use sage_service::domain::models::{Conversation, File, FileChunk, Message, Project, UserSettings};

#[quench_test::test]
fn table_names_default_to_the_sage_schema() {
    let _guard = env_lock()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    quench_core::env::remove("DB_SCHEMA");

    assert_eq!(Project::table_name(), "sage.projects");
    assert_eq!(Conversation::table_name(), "sage.conversations");
    assert_eq!(File::table_name(), "sage.files");
    assert_eq!(FileChunk::table_name(), "sage.file_chunks");
    assert_eq!(Message::table_name(), "sage.messages");
}

#[quench_test::test]
fn table_names_honor_a_db_schema_override() {
    let _guard = env_lock()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    quench_core::env::set("DB_SCHEMA", "custom_schema");

    assert_eq!(Project::table_name(), "custom_schema.projects");
    assert_eq!(Conversation::table_name(), "custom_schema.conversations");

    quench_core::env::remove("DB_SCHEMA");
}

#[quench_test::test]
fn primary_key_is_id_for_every_model() {
    assert_eq!(Project::primary_key_name(), "id");
    assert_eq!(Conversation::primary_key_name(), "id");
    assert_eq!(File::primary_key_name(), "id");
    assert_eq!(FileChunk::primary_key_name(), "id");
    assert_eq!(Message::primary_key_name(), "id");
}

#[quench_test::test]
fn columns_list_every_field_in_declaration_order() {
    assert_eq!(
        Project::columns(),
        vec![
            "id",
            "name",
            "owner",
            "created_at",
            "updated_at",
            "instructions"
        ]
    );
    assert_eq!(
        UserSettings::columns(),
        vec!["username", "instructions", "updated_at", "memory_enabled"]
    );
    assert_eq!(
        sage_service::domain::models::Share::columns(),
        vec![
            "token",
            "conversation_id",
            "owner",
            "title",
            "snapshot",
            "created_at"
        ]
    );
    assert_eq!(
        sage_service::domain::models::Memory::columns(),
        vec!["id", "owner", "text", "created_at"]
    );
    assert_eq!(
        Conversation::columns(),
        vec![
            "id",
            "title",
            "active_message_id",
            "owner",
            "project_id",
            "updated_at"
        ]
    );
    assert_eq!(
        File::columns(),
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
            "updated_at"
        ]
    );
    assert_eq!(
        FileChunk::columns(),
        vec![
            "id",
            "file_id",
            "chunk_index",
            "content",
            "embedding_model",
            "metadata",
            "created_at"
        ]
    );
    assert_eq!(
        Message::columns(),
        vec![
            "id",
            "conversation_id",
            "parent_id",
            "role",
            "content",
            "created_at"
        ]
    );
}
