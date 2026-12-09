//! Sources: the documents of a set, their raw bytes while they wait to be read, and the chunks they are read into.

use folio_core::wire::SourceInfo;
use quench_pg::PgArray;

use super::{Result, count, execute, new_id, now, query, query_opt, text, uint, vector_text};

fn info_of(row: &quench_pg::Row) -> SourceInfo {
    SourceInfo {
        id: text(row, "id"),
        name: text(row, "name"),
        kind: text(row, "kind"),
        mime: text(row, "mime"),
        size: uint(row, "size"),
        status: text(row, "status"),
        error: text(row, "error"),
        chars: uint(row, "chars"),
        added: text(row, "created_at"),
    }
}

const COLUMNS: &str = "id, name, kind, mime, size, chars, status, error, created_at";

/// The sources of a set, oldest first.
///
/// # Errors
/// On a database failure.
pub async fn list(set_id: &str) -> Result<Vec<SourceInfo>> {
    let rows = query(
        &format!("SELECT {COLUMNS} FROM {{s}}.sources WHERE set_id = $1 ORDER BY created_at, id"),
        &[&set_id],
    )
    .await?;
    Ok(rows.iter().map(info_of).collect())
}

/// One source of a set.
///
/// # Errors
/// On a database failure.
pub async fn get(set_id: &str, id: &str) -> Result<Option<SourceInfo>> {
    let row = query_opt(
        &format!("SELECT {COLUMNS} FROM {{s}}.sources WHERE set_id = $1 AND id = $2"),
        &[&set_id, &id],
    )
    .await?;
    Ok(row.as_ref().map(info_of))
}

/// What to add: a name, how it came, and its bytes (the file, or the text, or the address).
#[derive(Debug)]
pub struct New<'a> {
    pub name: &'a str,
    /// `file`, `url` or `text`.
    pub kind: &'a str,
    pub mime: &'a str,
    pub url: &'a str,
    pub data: Vec<u8>,
}

/// Adds a source, queued to be read.
///
/// # Errors
/// On a database failure.
pub async fn add(set_id: &str, new: New<'_>) -> Result<SourceInfo> {
    let (id, at) = (new_id(), now());
    let size = i32::try_from(new.data.len()).unwrap_or(i32::MAX);
    execute(
        "INSERT INTO {s}.sources (id, set_id, name, kind, mime, url, size, status, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'queued', $8)",
        &[
            &id, &set_id, &new.name, &new.kind, &new.mime, &new.url, &size, &at,
        ],
    )
    .await?;
    execute(
        "INSERT INTO {s}.uploads (source_id, data) VALUES ($1, $2)",
        &[&id, &new.data],
    )
    .await?;
    Ok(get(set_id, &id).await?.unwrap_or_default())
}

/// Removes a source with its chunks. Cards and questions made from it stay, without the link back.
///
/// # Errors
/// On a database failure.
pub async fn delete(set_id: &str, id: &str) -> Result<bool> {
    Ok(execute(
        "DELETE FROM {s}.sources WHERE set_id = $1 AND id = $2",
        &[&set_id, &id],
    )
    .await?
        > 0)
}

/// Puts a failed source back in the queue.
///
/// # Errors
/// On a database failure.
pub async fn retry(set_id: &str, id: &str) -> Result<bool> {
    Ok(execute(
        "UPDATE {s}.sources SET status = 'queued', error = ''
         WHERE set_id = $1 AND id = $2 AND status = 'failed'
           AND EXISTS (SELECT 1 FROM {s}.uploads u WHERE u.source_id = {s}.sources.id)",
        &[&set_id, &id],
    )
    .await?
        > 0)
}

/// A source taken from the queue to be read.
#[derive(Debug)]
pub struct Pending {
    pub id: String,
    pub set_id: String,
    pub name: String,
    pub kind: String,
    pub mime: String,
    pub url: String,
    pub data: Vec<u8>,
}

/// Takes the oldest queued source, marking it as being read. `None` when the queue is empty.
///
/// # Errors
/// On a database failure.
pub async fn claim() -> Result<Option<Pending>> {
    let Some(row) = query_opt(
        "UPDATE {s}.sources SET status = 'reading'
         WHERE id = (SELECT id FROM {s}.sources WHERE status = 'queued' ORDER BY created_at LIMIT 1 FOR UPDATE SKIP LOCKED)
         RETURNING id, set_id, name, kind, mime, url",
        &[],
    )
    .await?
    else {
        return Ok(None);
    };
    let id = text(&row, "id");
    let data = query_opt("SELECT data FROM {s}.uploads WHERE source_id = $1", &[&id])
        .await?
        .and_then(|r| r.get::<Vec<u8>, _>("data").ok())
        .unwrap_or_default();
    Ok(Some(Pending {
        set_id: text(&row, "set_id"),
        name: text(&row, "name"),
        kind: text(&row, "kind"),
        mime: text(&row, "mime"),
        url: text(&row, "url"),
        id,
        data,
    }))
}

/// A source that was being read when the service stopped goes back in the queue.
///
/// # Errors
/// On a database failure.
pub async fn reset_stale() -> Result<u64> {
    execute(
        "UPDATE {s}.sources SET status = 'queued' WHERE status = 'reading'",
        &[],
    )
    .await
}

/// The source is read: it is ready, and its bytes are no longer needed.
///
/// # Errors
/// On a database failure.
pub async fn finish(id: &str, chars: usize) -> Result<()> {
    let chars = i32::try_from(chars).unwrap_or(i32::MAX);
    execute(
        "UPDATE {s}.sources SET status = 'ready', error = '', chars = $2 WHERE id = $1",
        &[&id, &chars],
    )
    .await?;
    execute("DELETE FROM {s}.uploads WHERE source_id = $1", &[&id]).await?;
    Ok(())
}

/// The source could not be read.
///
/// # Errors
/// On a database failure.
pub async fn fail(id: &str, error: &str) -> Result<()> {
    let error: String = error.chars().take(400).collect();
    execute(
        "UPDATE {s}.sources SET status = 'failed', error = $2 WHERE id = $1",
        &[&id, &error],
    )
    .await?;
    Ok(())
}

/// A chunk as stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub id: i64,
    pub source_id: String,
    pub source: String,
    pub locator: String,
    pub content: String,
}

fn chunk_of(row: &quench_pg::Row) -> Chunk {
    Chunk {
        id: row.get::<i64, _>("id").unwrap_or(0),
        source_id: text(row, "source_id"),
        source: text(row, "source"),
        locator: text(row, "locator"),
        content: text(row, "content"),
    }
}

/// Writes the chunks of a source (`(locator, content)`), replacing any it had, and returns their ids in order.
///
/// # Errors
/// On a database failure.
pub async fn save_chunks(
    source_id: &str,
    set_id: &str,
    chunks: &[(String, String)],
) -> Result<Vec<i64>> {
    execute("DELETE FROM {s}.chunks WHERE source_id = $1", &[&source_id]).await?;
    let mut ids = Vec::with_capacity(chunks.len());
    for (seq, (locator, content)) in chunks.iter().enumerate() {
        let seq = i32::try_from(seq).unwrap_or(i32::MAX);
        let row = query_opt(
            "INSERT INTO {s}.chunks (source_id, set_id, seq, locator, content) VALUES ($1, $2, $3, $4, $5) RETURNING id",
            &[&source_id, &set_id, &seq, locator, content],
        )
        .await?;
        ids.push(row.and_then(|r| r.get::<i64, _>("id").ok()).unwrap_or(0));
    }
    Ok(ids)
}

/// Stores the vector of each chunk.
///
/// # Errors
/// On a database failure.
pub async fn save_embeddings(vectors: &[(i64, Vec<f32>)]) -> Result<()> {
    for (id, vector) in vectors {
        let text = vector_text(vector);
        execute(
            "UPDATE {s}.chunks SET embedding = $2::vector WHERE id = $1",
            &[id, &text],
        )
        .await?;
    }
    Ok(())
}

/// The chunks of the ready sources of a set (only `source_ids` when it names some), in reading order.
///
/// # Errors
/// On a database failure.
pub async fn chunks(set_id: &str, source_ids: &[String]) -> Result<Vec<Chunk>> {
    let rows = query(
        "SELECT c.id, c.source_id, s.name AS source, c.locator, c.content
         FROM {s}.chunks c JOIN {s}.sources s ON s.id = c.source_id
         WHERE c.set_id = $1 AND s.status = 'ready' AND (cardinality($2::text[]) = 0 OR c.source_id = ANY($2::text[]))
         ORDER BY s.created_at, s.id, c.seq",
        &[&set_id, &PgArray(source_ids.to_vec())],
    )
    .await?;
    Ok(rows.iter().map(chunk_of).collect())
}

/// Chunks by id, with the name of their source.
///
/// # Errors
/// On a database failure.
pub async fn chunks_by_id(ids: &[i64]) -> Result<Vec<Chunk>> {
    let rows = query(
        "SELECT c.id, c.source_id, s.name AS source, c.locator, c.content
         FROM {s}.chunks c JOIN {s}.sources s ON s.id = c.source_id WHERE c.id = ANY($1::bigint[])",
        &[&PgArray(ids.to_vec())],
    )
    .await?;
    Ok(rows.iter().map(chunk_of).collect())
}

/// How many chunks a set has, and how many of them have a vector.
///
/// # Errors
/// On a database failure.
pub async fn chunk_counts(set_id: &str) -> Result<(u32, u32)> {
    let row = query_opt(
        "SELECT count(*) AS total, count(embedding) AS embedded FROM {s}.chunks WHERE set_id = $1",
        &[&set_id],
    )
    .await?;
    Ok(row.map_or((0, 0), |r| (count(&r, "total"), count(&r, "embedded"))))
}

/// Gives a source another name (a fetched page is named by its title).
///
/// # Errors
/// On a database failure.
pub async fn rename(id: &str, name: &str) -> Result<()> {
    let name: String = name.trim().chars().take(200).collect();
    execute(
        "UPDATE {s}.sources SET name = $2 WHERE id = $1",
        &[&id, &name],
    )
    .await?;
    Ok(())
}
