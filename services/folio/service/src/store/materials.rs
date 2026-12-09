//! Materials: what the models are asked to make of a set, the queue they wait in, and what they made.

use folio_core::content::{Flashcard, Question};
use folio_core::wire::{MaterialBody, MaterialInfo, kind_label};
use quench_serde::json;

use super::{Result, StoreError, execute, new_id, now, query, query_opt, text, uint};

const COLUMNS: &str = "id, kind, title, status, error, items, dropped, progress, step, updated_at";

fn info_of(row: &quench_pg::Row) -> MaterialInfo {
    MaterialInfo {
        id: text(row, "id"),
        kind: text(row, "kind"),
        title: text(row, "title"),
        status: text(row, "status"),
        error: text(row, "error"),
        items: uint(row, "items"),
        updated: text(row, "updated_at"),
        dropped: uint(row, "dropped"),
        progress: uint(row, "progress"),
        step: text(row, "step"),
    }
}

/// The materials of a set, oldest first.
///
/// # Errors
/// On a database failure.
pub async fn list(set_id: &str) -> Result<Vec<MaterialInfo>> {
    let rows = query(
        &format!("SELECT {COLUMNS} FROM {{s}}.materials WHERE set_id = $1 ORDER BY created_at, id"),
        &[&set_id],
    )
    .await?;
    Ok(rows.iter().map(info_of).collect())
}

/// One material with its body.
///
/// # Errors
/// On a database failure.
pub async fn get(set_id: &str, id: &str) -> Result<Option<MaterialBody>> {
    let row = query_opt(
        &format!("SELECT {COLUMNS}, body FROM {{s}}.materials WHERE set_id = $1 AND id = $2"),
        &[&set_id, &id],
    )
    .await?;
    Ok(row.map(|r| MaterialBody {
        info: info_of(&r),
        body: text(&r, "body"),
    }))
}

/// How many of the kinds a set may have at once: one summary, one set of notes and one map; any number of the rest.
const SINGLE: [&str; 3] = ["summary", "notes", "mindmap"];

/// Queues a new material.
///
/// # Errors
/// When the kind is not one, or a single-kind material is there already, or on a database failure.
pub async fn create(
    set_id: &str,
    kind: &str,
    asked: u32,
    source_ids: &[String],
) -> Result<MaterialInfo> {
    if !folio_core::wire::MATERIAL_KINDS
        .iter()
        .any(|(k, _)| *k == kind)
    {
        return Err(StoreError::invalid(
            "kind",
            "That is not a kind of material.",
        ));
    }
    if SINGLE.contains(&kind) {
        let there = query_opt(
            "SELECT 1 AS one FROM {s}.materials WHERE set_id = $1 AND kind = $2",
            &[&set_id, &kind],
        )
        .await?;
        if there.is_some() {
            return Err(StoreError::invalid(
                "kind",
                "This set has one already: regenerate it instead.",
            ));
        }
    }
    if source_ids.is_empty() {
        let ready = query_opt(
            "SELECT 1 AS one FROM {s}.sources WHERE set_id = $1 AND status = 'ready' LIMIT 1",
            &[&set_id],
        )
        .await?;
        if ready.is_none() {
            return Err(StoreError::invalid(
                "",
                "Add a document and wait for it to be read first.",
            ));
        }
    }
    let (id, at) = (new_id(), now());
    let title = kind_label(kind).to_string();
    let sources = json::to_string(&source_ids.to_vec());
    let asked = i32::try_from(asked).unwrap_or(0);
    execute(
        "INSERT INTO {s}.materials (id, set_id, kind, title, status, asked, source_ids, created_at, updated_at)
         VALUES ($1, $2, $3, $4, 'queued', $5, $6, $7, $7)",
        &[&id, &set_id, &kind, &title, &asked, &sources, &at],
    )
    .await?;
    Ok(get(set_id, &id).await?.map(|m| m.info).unwrap_or_default())
}

/// The kinds a document makes, in the order they are made.
const ALL: [&str; 6] = [
    "summary",
    "notes",
    "flashcards",
    "quiz",
    "glossary",
    "mindmap",
];

/// Queues every kind of material for a set: what the set has already is made again, so it covers all its documents; what
/// it has not is made. The worker waits until the documents are read.
///
/// # Errors
/// When the set has no document that is, or will be, readable, or on a database failure.
pub async fn generate_all(set_id: &str) -> Result<Vec<MaterialInfo>> {
    let usable = query_opt(
        "SELECT 1 AS one FROM {s}.sources WHERE set_id = $1 AND status <> 'failed' LIMIT 1",
        &[&set_id],
    )
    .await?;
    if usable.is_none() {
        return Err(StoreError::invalid("", "Add a document first."));
    }
    let at = now();
    for kind in ALL {
        let updated = execute(
            "UPDATE {s}.materials SET status = 'queued', error = '', progress = 0, step = '', updated_at = $3
             WHERE set_id = $1 AND kind = $2 AND status IN ('ready', 'failed')",
            &[&set_id, &kind, &at],
        )
        .await?;
        let there = query_opt(
            "SELECT 1 AS one FROM {s}.materials WHERE set_id = $1 AND kind = $2 LIMIT 1",
            &[&set_id, &kind],
        )
        .await?;
        if updated == 0 && there.is_none() {
            let (id, title) = (new_id(), kind_label(kind).to_string());
            execute(
                "INSERT INTO {s}.materials (id, set_id, kind, title, status, asked, source_ids, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, 'queued', 0, '[]', $5, $5)",
                &[&id, &set_id, &kind, &title, &at],
            )
            .await?;
        }
    }
    list(set_id).await
}

/// Records how far a material is, in percent, and what it is doing.
///
/// # Errors
/// On a database failure.
pub async fn progress(id: &str, percent: u32, step: &str) -> Result<()> {
    let percent = i32::try_from(percent.min(99)).unwrap_or(0);
    execute(
        "UPDATE {s}.materials SET progress = $2, step = $3 WHERE id = $1",
        &[&id, &percent, &step],
    )
    .await?;
    Ok(())
}

/// Removes a material with its cards and questions.
///
/// # Errors
/// On a database failure.
pub async fn delete(set_id: &str, id: &str) -> Result<bool> {
    Ok(execute(
        "DELETE FROM {s}.materials WHERE set_id = $1 AND id = $2",
        &[&set_id, &id],
    )
    .await?
        > 0)
}

/// Queues a material again, to be made anew.
///
/// # Errors
/// On a database failure.
pub async fn regenerate(set_id: &str, id: &str) -> Result<bool> {
    let at = now();
    Ok(execute(
        "UPDATE {s}.materials SET status = 'queued', error = '', progress = 0, step = '', updated_at = $3
         WHERE set_id = $1 AND id = $2 AND status IN ('ready', 'failed')",
        &[&set_id, &id, &at],
    )
    .await?
        > 0)
}

/// A material taken from the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub id: String,
    pub set_id: String,
    pub kind: String,
    pub asked: u32,
    pub source_ids: Vec<String>,
}

/// Takes the oldest queued material, marking it as running.
///
/// # Errors
/// On a database failure.
pub async fn claim() -> Result<Option<Job>> {
    let at = now();
    let Some(row) = query_opt(
        "UPDATE {s}.materials SET status = 'running', updated_at = $1
         WHERE id = (SELECT m.id FROM {s}.materials m WHERE m.status = 'queued'
                     AND NOT EXISTS (SELECT 1 FROM {s}.sources x WHERE x.set_id = m.set_id AND x.status IN ('queued', 'reading'))
                     ORDER BY m.created_at LIMIT 1 FOR UPDATE SKIP LOCKED)
         RETURNING id, set_id, kind, asked, source_ids",
        &[&at],
    )
    .await?
    else {
        return Ok(None);
    };
    let source_ids: Vec<String> = json::from_str(&text(&row, "source_ids")).unwrap_or_default();
    Ok(Some(Job {
        id: text(&row, "id"),
        set_id: text(&row, "set_id"),
        kind: text(&row, "kind"),
        asked: uint(&row, "asked"),
        source_ids,
    }))
}

/// Materials that were running when the service stopped go back in the queue.
///
/// # Errors
/// On a database failure.
pub async fn reset_stale() -> Result<u64> {
    execute("UPDATE {s}.materials SET status = 'queued', progress = 0, step = '' WHERE status = 'running'", &[]).await
}

/// What a finished material is: its body (JSON, for the kinds that keep one here) and counts.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Made {
    pub body: String,
    pub items: usize,
    pub dropped: usize,
    pub model: String,
}

/// Marks a material ready with what was made.
///
/// # Errors
/// On a database failure.
pub async fn finish(id: &str, made: &Made) -> Result<()> {
    let (at, items, dropped) = (
        now(),
        i32::try_from(made.items).unwrap_or(i32::MAX),
        i32::try_from(made.dropped).unwrap_or(i32::MAX),
    );
    execute(
        "UPDATE {s}.materials SET status = 'ready', error = '', progress = 100, step = '', body = $2, items = $3, dropped = $4, model = $5, updated_at = $6
         WHERE id = $1",
        &[&id, &made.body, &items, &dropped, &made.model, &at],
    )
    .await?;
    Ok(())
}

/// The material could not be made.
///
/// # Errors
/// On a database failure.
pub async fn fail(id: &str, error: &str) -> Result<()> {
    let (at, error): (String, String) = (now(), error.chars().take(400).collect());
    execute(
        "UPDATE {s}.materials SET status = 'failed', error = $2, updated_at = $3 WHERE id = $1",
        &[&id, &error, &at],
    )
    .await?;
    Ok(())
}

/// Puts the cards of a flashcard material in the set. Cards that were studied are kept; the others are replaced.
///
/// # Errors
/// On a database failure.
pub async fn replace_cards(set_id: &str, material_id: &str, cards: &[Flashcard]) -> Result<()> {
    execute(
        "DELETE FROM {s}.cards WHERE material_id = $1 AND last_reviewed IS NULL",
        &[&material_id],
    )
    .await?;
    let at = now();
    for card in cards {
        let chunk: Option<i64> = (card.chunk > 0).then_some(card.chunk);
        execute(
            "INSERT INTO {s}.cards (set_id, material_id, chunk_id, front, back, locator, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
            &[&set_id, &material_id, &chunk, &card.front, &card.back, &card.locator, &at],
        )
        .await?;
    }
    Ok(())
}

/// Puts the questions of a quiz material in the set, replacing the ones it had.
///
/// # Errors
/// On a database failure.
pub async fn replace_questions(
    set_id: &str,
    material_id: &str,
    questions: &[Question],
) -> Result<()> {
    execute(
        "DELETE FROM {s}.questions WHERE material_id = $1",
        &[&material_id],
    )
    .await?;
    for (position, q) in questions.iter().enumerate() {
        let chunk: Option<i64> = (q.chunk > 0).then_some(q.chunk);
        let position = i32::try_from(position).unwrap_or(i32::MAX);
        let data = json::to_string(q);
        execute(
            "INSERT INTO {s}.questions (set_id, material_id, chunk_id, position, topic, data) VALUES ($1, $2, $3, $4, $5, $6)",
            &[&set_id, &material_id, &chunk, &position, &q.topic, &data],
        )
        .await?;
    }
    Ok(())
}
