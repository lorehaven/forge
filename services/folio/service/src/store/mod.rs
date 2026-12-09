//! Everything folio keeps, in Postgres (schema `folio`, made by the Foundry module of the same name). Every read and write
//! of a person's data names the owner, so one person's calls cannot reach another's sets; the shared-set calls are the
//! exception and take a token instead. Server only.

use std::sync::OnceLock;

use quench_db::prelude::Db;
use quench_pg::{Pool, Row};

pub mod cards;
pub mod materials;
pub mod quiz;
pub mod retrieval;
pub mod sets;
pub mod shares;
pub mod sources;

#[derive(Debug, quench_core::Error)]
pub enum StoreError {
    #[error("folio needs Postgres: set DATABASE_URL")]
    NotPostgres,
    /// A form field that cannot be saved as it is.
    #[error("{field}: {message}")]
    Invalid { field: String, message: String },
    #[error(transparent)]
    Sql(#[from] quench_pg::Error),
}

impl StoreError {
    #[must_use]
    pub fn invalid(field: &str, message: &str) -> Self {
        Self::Invalid {
            field: field.to_string(),
            message: message.to_string(),
        }
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

struct Store {
    db: Db,
    schema: String,
}

static STORE: OnceLock<Store> = OnceLock::new();

/// The schema the migrations made (`DB_SCHEMA`, as in the other forge services).
fn schema_name() -> String {
    quench_core::env::get_or("DB_SCHEMA", "folio")
}

/// Hands the database to the store. Call once, at start-up.
///
/// # Errors
/// When the database is not Postgres, or the store is already set up.
pub fn init(db: Db) -> Result<()> {
    if !matches!(db, Db::Postgres(_)) {
        return Err(StoreError::NotPostgres);
    }
    let schema = schema_name();
    STORE
        .set(Store { db, schema })
        .map_err(|_| StoreError::invalid("", "the store is already set up"))
}

fn store() -> Result<&'static Store> {
    STORE.get().ok_or(StoreError::NotPostgres)
}

impl Store {
    const fn pool(&self) -> Result<&Pool> {
        match &self.db {
            Db::Postgres(pg) => Ok(pg.pool()),
            Db::InMemory(_) => Err(StoreError::NotPostgres),
        }
    }

    /// `text` with `{s}` replaced by the schema.
    fn sql(&self, text: &str) -> String {
        text.replace("{s}", &self.schema)
    }
}

/// Runs `text` (with `{s}` for the schema) and returns its rows.
pub(crate) async fn query(text: &str, params: &[&dyn quench_pg::ToSql]) -> Result<Vec<Row>> {
    let s = store()?;
    Ok(s.pool()?.query(&s.sql(text), params).await?)
}

pub(crate) async fn query_opt(text: &str, params: &[&dyn quench_pg::ToSql]) -> Result<Option<Row>> {
    let s = store()?;
    Ok(s.pool()?.query_opt(&s.sql(text), params).await?)
}

pub(crate) async fn execute(text: &str, params: &[&dyn quench_pg::ToSql]) -> Result<u64> {
    let s = store()?;
    Ok(s.pool()?.execute(&s.sql(text), params).await?)
}

/// A connection to run a transaction on, and the schema to write queries with.
pub(crate) async fn connection() -> Result<(quench_pg::PooledConnection, String)> {
    let s = store()?;
    Ok((s.pool()?.get().await?, s.schema.clone()))
}

/// Now, as ISO-8601 text in UTC.
#[must_use]
pub fn now() -> String {
    quench_core::time::Time::now().to_rfc3339()
}

/// Today, `YYYY-MM-DD`, in UTC.
#[must_use]
pub fn today() -> String {
    now().chars().take(10).collect()
}

/// A new id: 32 hex characters.
#[must_use]
pub fn new_id() -> String {
    quench_core::uuid::Uuid::new_v4().simple().to_string()
}

/// An unguessable token for a link.
#[must_use]
pub fn new_token() -> String {
    format!("{}{}", new_id(), new_id())
}

/// A count read from a `count(*)` column.
pub(crate) fn count(row: &Row, column: &str) -> u32 {
    row.get::<i64, _>(column)
        .ok()
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0)
}

/// An integer column as `u32`.
pub(crate) fn uint(row: &Row, column: &str) -> u32 {
    row.get::<i32, _>(column)
        .ok()
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0)
}

/// A text column, empty when it is NULL or missing.
pub(crate) fn text(row: &Row, column: &str) -> String {
    row.get::<Option<String>, _>(column)
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// A vector as the text Postgres reads into a `vector`: `[0.1,0.2]`.
#[must_use]
pub fn vector_text(v: &[f32]) -> String {
    let parts: Vec<String> = v.iter().map(ToString::to_string).collect();
    format!("[{}]", parts.join(","))
}
