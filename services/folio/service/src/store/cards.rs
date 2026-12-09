//! Flashcards and their schedule.

use folio_core::days::{day_of, format_day, parse_day};
use folio_core::schedule::{self, Grade, State};
use folio_core::wire::{CardForm, CardView, Queue, Reviewed};

use super::{Result, StoreError, count, execute, new_id, now, query, query_opt, text, today, uint};

/// New cards shown in a day's session.
pub const NEW_PER_DAY: u32 = 20;
/// Cards in one batch of a session.
pub const BATCH: u32 = 40;

const SELECT: &str =
    "SELECT c.id, c.front, c.back, c.locator, c.ease, c.interval_days, c.reps, c.lapses, c.due,
       COALESCE(s.name, '') AS source
    FROM {s}.cards c
    LEFT JOIN {s}.chunks k ON k.id = c.chunk_id
    LEFT JOIN {s}.sources s ON s.id = k.source_id";

fn view(row: &quench_pg::Row, day: &str) -> CardView {
    let due = text(row, "due");
    CardView {
        id: row.get::<i64, _>("id").unwrap_or(0).to_string(),
        front: text(row, "front"),
        back: text(row, "back"),
        locator: text(row, "locator"),
        source: text(row, "source"),
        reps: uint(row, "reps"),
        lapses: uint(row, "lapses"),
        interval: uint(row, "interval_days"),
        ease: row.get::<f32, _>("ease").unwrap_or(schedule::START_EASE),
        is_due: due.is_empty() || due.as_str() <= day,
        due,
    }
}

/// Every card of a set, in the order they were made.
///
/// # Errors
/// On a database failure.
pub async fn list(set_id: &str) -> Result<Vec<CardView>> {
    let day = today();
    let rows = query(
        &format!("{SELECT} WHERE c.set_id = $1 ORDER BY c.id"),
        &[&set_id],
    )
    .await?;
    Ok(rows.iter().map(|r| view(r, &day)).collect())
}

/// The cards to study now: those whose review is due, oldest first, then new ones up to the day's limit.
///
/// # Errors
/// On a database failure.
pub async fn queue(set_id: &str) -> Result<Queue> {
    let day = today();
    let due_rows = query(
        &format!("{SELECT} WHERE c.set_id = $1 AND c.due IS NOT NULL AND c.due <= $2 ORDER BY c.due, c.id"),
        &[&set_id, &day],
    )
    .await?;
    let started: u32 = query_opt(
        "SELECT count(*) AS n FROM {s}.cards c WHERE c.set_id = $1 AND c.last_reviewed LIKE $2
           AND c.reps + c.lapses = 1",
        &[&set_id, &format!("{day}%")],
    )
    .await?
    .map_or(0, |r| count(&r, "n"));
    let room = NEW_PER_DAY.saturating_sub(started);
    let new_rows = query(
        &format!("{SELECT} WHERE c.set_id = $1 AND c.due IS NULL ORDER BY c.id"),
        &[&set_id],
    )
    .await?;
    let mut cards: Vec<CardView> = due_rows.iter().map(|r| view(r, &day)).collect();
    cards.extend(new_rows.iter().take(room as usize).map(|r| view(r, &day)));
    let total = u32::try_from(cards.len()).unwrap_or(u32::MAX);
    cards.truncate(BATCH as usize);
    Ok(Queue {
        more: total.saturating_sub(u32::try_from(cards.len()).unwrap_or(0)),
        cards,
    })
}

/// The set a card is in, if it is a card of `owner`.
///
/// # Errors
/// On a database failure.
pub async fn set_of(owner: &str, card_id: i64) -> Result<Option<String>> {
    Ok(query_opt(
        "SELECT c.set_id FROM {s}.cards c JOIN {s}.sets s ON s.id = c.set_id WHERE c.id = $1 AND s.owner = $2",
        &[&card_id, &owner],
    )
    .await?
    .map(|r| text(&r, "set_id")))
}

/// Records a review: the card's next due day follows from the grade.
///
/// # Errors
/// When the grade is not 0 to 3, or on a database failure.
pub async fn review(owner: &str, card_id: i64, grade: u8) -> Result<Option<Reviewed>> {
    let Some(grade) = Grade::of(grade) else {
        return Err(StoreError::invalid("grade", "A grade is 0 to 3."));
    };
    let Some(row) = query_opt(
        "SELECT c.set_id, c.ease, c.interval_days, c.reps, c.lapses FROM {s}.cards c
         JOIN {s}.sets s ON s.id = c.set_id WHERE c.id = $1 AND s.owner = $2",
        &[&card_id, &owner],
    )
    .await?
    else {
        return Ok(None);
    };
    let before = State {
        ease: row.get::<f32, _>("ease").unwrap_or(schedule::START_EASE),
        interval: uint(&row, "interval_days"),
        reps: uint(&row, "reps"),
        lapses: uint(&row, "lapses"),
    };
    let after = schedule::review(before, grade);
    let (day, at) = (today(), now());
    let due = format_day(
        parse_day(&day).unwrap_or_else(|| day_of(1970, 1, 1)) + i64::from(after.interval),
    );
    let (interval, reps, lapses) = (
        i32::try_from(after.interval).unwrap_or(0),
        i32::try_from(after.reps).unwrap_or(0),
        i32::try_from(after.lapses).unwrap_or(0),
    );
    execute(
        "UPDATE {s}.cards SET ease = $2, interval_days = $3, reps = $4, lapses = $5, due = $6, last_reviewed = $7 WHERE id = $1",
        &[&card_id, &after.ease, &interval, &reps, &lapses, &due, &at],
    )
    .await?;
    let set_id = text(&row, "set_id");
    let grade_n = i16::from(grade.number());
    execute(
        "INSERT INTO {s}.reviews (owner, set_id, card_id, grade, day, at) VALUES ($1, $2, $3, $4, $5, $6)",
        &[&owner, &set_id, &card_id, &grade_n, &day, &at],
    )
    .await?;
    Ok(Some(Reviewed {
        interval: after.interval,
        due,
    }))
}

fn clean(form: &CardForm) -> Result<(String, String)> {
    let (front, back) = (form.front.trim(), form.back.trim());
    if front.is_empty() {
        return Err(StoreError::invalid("front", "The front is empty."));
    }
    if back.is_empty() {
        return Err(StoreError::invalid("back", "The back is empty."));
    }
    if front.chars().count() > 500 || back.chars().count() > 1500 {
        return Err(StoreError::invalid("back", "The card is too long."));
    }
    Ok((front.to_string(), back.to_string()))
}

/// Adds a card by hand.
///
/// # Errors
/// When a side is empty or too long, or on a database failure.
pub async fn create(set_id: &str, form: &CardForm) -> Result<CardView> {
    let (front, back) = clean(form)?;
    let at = now();
    let row = query_opt(
        "INSERT INTO {s}.cards (set_id, front, back, created_at) VALUES ($1, $2, $3, $4) RETURNING id",
        &[&set_id, &front, &back, &at],
    )
    .await?;
    let id = row.and_then(|r| r.get::<i64, _>("id").ok()).unwrap_or(0);
    let day = today();
    let rows = query(&format!("{SELECT} WHERE c.id = $1"), &[&id]).await?;
    Ok(rows.first().map(|r| view(r, &day)).unwrap_or_default())
}

/// Changes the sides of a card; its schedule stays.
///
/// # Errors
/// When a side is empty or too long, or on a database failure.
pub async fn update(owner: &str, card_id: i64, form: &CardForm) -> Result<bool> {
    let (front, back) = clean(form)?;
    Ok(execute(
        "UPDATE {s}.cards SET front = $3, back = $4 WHERE id = $1
           AND set_id IN (SELECT id FROM {s}.sets WHERE owner = $2)",
        &[&card_id, &owner, &front, &back],
    )
    .await?
        > 0)
}

/// Removes a card.
///
/// # Errors
/// On a database failure.
pub async fn delete(owner: &str, card_id: i64) -> Result<bool> {
    Ok(execute(
        "DELETE FROM {s}.cards WHERE id = $1 AND set_id IN (SELECT id FROM {s}.sets WHERE owner = $2)",
        &[&card_id, &owner],
    )
    .await?
        > 0)
}

/// A fresh id for things made outside the store that need one.
#[must_use]
pub fn fresh_id() -> String {
    new_id()
}
