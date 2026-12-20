//! A person's state for a book: unread, reading or read, how far, and where they stopped.

use crate::domain::db::{ScriptoriumError, pool, schema};
use quench_db::prelude::Db;
use scriptorium_core::{Progress, SetProgress, Status};

/// What was refused about a report.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Status,
    Percent,
}

impl Refused {
    #[must_use]
    pub const fn text(&self) -> &'static str {
        match self {
            Self::Status => "status is one of unread, reading, read",
            Self::Percent => "percent is a number from 0 to 100",
        }
    }
}

/// The state that follows from what was before and what the reader reports. Naming a status wins; otherwise the
/// percentage says it (0 keeps it, below 100 is reading, 100 is read).
pub fn merge(
    before: Option<(&str, i32, Option<&str>)>,
    set: &SetProgress,
) -> Result<(Status, i32, Option<String>), Refused> {
    let (old_status, old_percent, old_locator) = before.unwrap_or(("unread", 0, None));
    if let Some(percent) = set.percent
        && !(0..=100).contains(&percent)
    {
        return Err(Refused::Percent);
    }
    let named = match &set.status {
        Some(text) => Some(Status::parse(text).ok_or(Refused::Status)?),
        None => None,
    };
    let percent = set.percent.unwrap_or(old_percent);
    let status = named.unwrap_or_else(|| match (set.percent, Status::parse(old_status)) {
        (Some(p), _) if p >= 100 => Status::Read,
        (Some(p), _) if p > 0 => Status::Reading,
        (_, old) => old.unwrap_or(Status::Unread),
    });
    let (percent, locator) = match status {
        Status::Unread => (0, None),
        Status::Read => (
            100,
            set.locator
                .clone()
                .or_else(|| old_locator.map(str::to_string)),
        ),
        Status::Reading => (
            percent,
            set.locator
                .clone()
                .or_else(|| old_locator.map(str::to_string)),
        ),
    };
    Ok((status, percent, locator))
}

/// What a person has recorded for a book: its state, how far, and where they stopped.
pub async fn read(
    db: &Db,
    user: &str,
    book_id: &str,
) -> Result<Option<(String, i32, Option<String>)>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let row = pool
        .query_opt(
            &format!("SELECT status, percent, locator FROM {schema}.progress WHERE username = $1 AND book_id = $2"),
            &[&user, &book_id],
        )
        .await?;
    row.map(|row| Ok((row.get("status")?, row.get("percent")?, row.get("locator")?)))
        .transpose()
}

/// Records what a reader reports, or `None` when there is no such book.
pub async fn set(
    db: &Db,
    user: &str,
    book_id: &str,
    report: &SetProgress,
) -> Result<Option<Result<Progress, Refused>>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    if pool
        .query_opt(
            &format!("SELECT 1 AS one FROM {schema}.books WHERE id = $1"),
            &[&book_id],
        )
        .await?
        .is_none()
    {
        return Ok(None);
    }
    let before = pool
        .query_opt(
            &format!("SELECT status, percent, locator FROM {schema}.progress WHERE username = $1 AND book_id = $2"),
            &[&user, &book_id],
        )
        .await?;
    let before = match &before {
        Some(row) => Some((
            row.get::<String, _>("status")?,
            row.get::<i32, _>("percent")?,
            row.get::<Option<String>, _>("locator")?,
        )),
        None => None,
    };
    let merged = merge(
        before
            .as_ref()
            .map(|(s, p, l)| (s.as_str(), *p, l.as_deref())),
        report,
    );
    let (status, percent, locator) = match merged {
        Ok(state) => state,
        Err(refused) => return Ok(Some(Err(refused))),
    };
    let row = pool
        .query_one(
            &format!(
                "INSERT INTO {schema}.progress (username, book_id, status, percent, locator) \
                 VALUES ($1, $2, $3, $4, $5) \
                 ON CONFLICT (username, book_id) DO UPDATE SET \
                   status = EXCLUDED.status, percent = EXCLUDED.percent, locator = EXCLUDED.locator, updated_at = NOW() \
                 RETURNING status, percent, locator, updated_at::text AS updated_at"
            ),
            &[&user, &book_id, &status.as_str(), &percent, &locator],
        )
        .await?;
    Ok(Some(Ok(Progress {
        book_id: book_id.to_string(),
        status: row.get("status")?,
        percent: row.get("percent")?,
        locator: row.get("locator")?,
        updated_at: row.get("updated_at")?,
    })))
}
