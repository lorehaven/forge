//! Shared pool/schema/error plumbing: raw SQL, not `Crud`.

use quench_db::prelude::Db;
use quench_pg::Pool;

#[derive(Debug, quench_core::Error)]
pub enum ScriptoriumError {
    #[error(
        "scriptorium needs Postgres; this service is running against an \
         in-memory database, where every reading position would be lost on restart"
    )]
    NotPostgres,

    #[error("the books folder cannot be read: {0}")]
    Folder(String),

    #[error(transparent)]
    Sql(#[from] quench_pg::Error),
}

impl ScriptoriumError {
    /// A value the database cannot store because of what it is (SQLSTATE class 22, or 54000): the caller's fault.
    #[must_use]
    pub fn is_unstorable_value(&self) -> bool {
        matches!(self, Self::Sql(error) if error.code().is_some_and(|c| c.starts_with("22") || c == "54000"))
    }

    /// Postgres's foreign-key violation, e.g. a reader not in the realm.
    #[must_use]
    pub fn is_foreign_key_violation(&self) -> bool {
        matches!(self, Self::Sql(error) if error.code() == Some("23503"))
    }
}

/// The pool, or a clear refusal - an in-memory `Db` would silently lose data.
pub const fn pool(db: &Db) -> Result<&Pool, ScriptoriumError> {
    match db {
        Db::Postgres(postgres) => Ok(postgres.pool()),
        Db::InMemory(_) => Err(ScriptoriumError::NotPostgres),
    }
}

#[must_use]
pub fn schema() -> String {
    quench_core::env::get_or("DB_SCHEMA", "scriptorium")
}

/// Where the covers taken out of EPUBs are kept (the books folder is never written to).
#[must_use]
pub fn covers_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(quench_core::env::get_or("COVERS_DIR", "covers"))
}

/// Where the books are.
#[must_use]
pub fn books_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(quench_core::env::get_or("BOOKS_DIR", "/mnt/media/books"))
}
