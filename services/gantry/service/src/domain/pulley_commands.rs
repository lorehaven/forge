//! What people ask pulley devices to do, waiting for the device to collect it.
//!
//! Nothing reaches a device: it collects its oldest `queued` command when it next calls (`sent`), runs it and says how it
//! goes (`running`, then `succeeded` or `failed`), sending output as it comes. A command it was handed and no longer says it
//! is running was cut off (`lost`). One cancelled before the device took it never runs.
//!
//! A device says at once that it took a command. One handed out that it never said it took is waiting again after a while
//! ([`CommandStore::requeue`]): the answer went to a wait whose device was gone (an agent killed while waiting leaves its
//! wait open here until it times out).

use crate::domain::{GantryError, pool, schema};
use pulley_wire::{Command, CommandUpdate, MAX_OUTPUT_BYTES};
use quench_core::async_trait;
use quench_core::time::Time;
use quench_core::uuid::Uuid;
use quench_db::prelude::Db;
use std::sync::Mutex;

/// A command, as stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandRow {
    pub id: String,
    pub device: String,
    /// What the device is given.
    pub command: Command,
    /// `queued`, `sent`, `running`, `succeeded`, `failed`, `lost` or `cancelled`.
    pub state: String,
    pub output: String,
    pub error: Option<String>,
    pub requested_by: String,
    pub created_at: Time,
    pub sent_at: Option<Time>,
    pub finished_at: Option<Time>,
}

impl CommandRow {
    /// Whether it may still change: waiting, handed out, or running.
    #[must_use]
    pub fn is_active(&self) -> bool {
        matches!(self.state.as_str(), "queued" | "sent" | "running")
    }
}

/// Whether a device may move a command to `state`.
#[must_use]
pub fn is_reported_state(state: &str) -> bool {
    matches!(state, "running" | "succeeded" | "failed")
}

/// `text` cut to its last [`MAX_OUTPUT_BYTES`] bytes, at a character boundary.
#[must_use]
pub fn keep_tail(text: &str) -> &str {
    tail(text, MAX_OUTPUT_BYTES)
}

/// The last `max` bytes of `text`, or fewer to start at a character boundary.
#[must_use]
pub fn tail(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut start = text.len() - max;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

#[async_trait]
pub trait CommandStore: Send + Sync {
    /// Queues `command` for `device`, giving it a new id; answers the stored row.
    async fn queue(
        &self,
        device: &str,
        command: Command,
        by: &str,
    ) -> Result<CommandRow, GantryError>;
    /// Hands out the device's oldest queued command, marking it sent.
    async fn claim(&self, device: &str) -> Result<Option<CommandRow>, GantryError>;
    /// What the device says of one of its commands: output to add, and maybe a new state. `false` when it is not the
    /// device's, or no longer active.
    async fn progress(
        &self,
        device: &str,
        id: &str,
        update: &CommandUpdate,
    ) -> Result<bool, GantryError>;
    /// The device's latest commands, newest first.
    async fn recent(&self, device: &str, limit: i64) -> Result<Vec<CommandRow>, GantryError>;
    async fn get(&self, id: &str) -> Result<Option<CommandRow>, GantryError>;
    /// Cancels a command the device has not collected yet. `false` when it is not waiting any more.
    async fn cancel(&self, id: &str) -> Result<bool, GantryError>;
    /// Marks lost what the device said it was running, handed out before `before`, and no longer says it is.
    async fn lose(
        &self,
        device: &str,
        running: &[String],
        before: Time,
    ) -> Result<u64, GantryError>;
    /// Queues again what the device was handed before `before` and never said it took (and is not running).
    async fn requeue(
        &self,
        device: &str,
        running: &[String],
        before: Time,
    ) -> Result<u64, GantryError>;
    /// Drops a removed device's commands (Postgres does this itself).
    async fn forget(&self, device: &str) -> Result<(), GantryError>;
}

/// The commands in Postgres.
#[derive(Debug)]
pub struct PgCommands {
    db: Db,
}

impl PgCommands {
    #[must_use]
    pub const fn new(db: Db) -> Self {
        Self { db }
    }
}

const COLUMNS: &str =
    "id, device, body, state, output, error, requested_by, created_at, sent_at, finished_at";

fn from_row(row: &quench_pg::Row) -> Result<CommandRow, GantryError> {
    let body: quench_serde::Value = row.get("body")?;
    Ok(CommandRow {
        id: row.get("id")?,
        device: row.get("device")?,
        command: quench_serde::from_value(&body)?,
        state: row.get("state")?,
        output: row.get("output")?,
        error: row.get("error")?,
        requested_by: row.get("requested_by")?,
        created_at: row.get("created_at")?,
        sent_at: row.get("sent_at")?,
        finished_at: row.get("finished_at")?,
    })
}

#[async_trait]
impl CommandStore for PgCommands {
    async fn queue(
        &self,
        device: &str,
        mut command: Command,
        by: &str,
    ) -> Result<CommandRow, GantryError> {
        let pool = pool(&self.db)?;
        let schema = schema();
        command.id = Uuid::new_v4().to_string();
        let sql = format!(
            "INSERT INTO {schema}.pulley_commands (id, device, kind, job, name, body, requested_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING {COLUMNS}"
        );
        let row = pool
            .query_one(
                &sql,
                &[
                    &command.id,
                    &device,
                    &command.kind,
                    &command.job,
                    &command.name,
                    &quench_serde::to_value(&command),
                    &by,
                ],
            )
            .await?;
        from_row(&row)
    }

    async fn claim(&self, device: &str) -> Result<Option<CommandRow>, GantryError> {
        let pool = pool(&self.db)?;
        let schema = schema();
        // One statement, so two waits of the same device cannot both take the same command.
        let sql = format!(
            "UPDATE {schema}.pulley_commands SET state = 'sent', sent_at = NOW() WHERE id = (\
               SELECT id FROM {schema}.pulley_commands WHERE device = $1 AND state = 'queued' \
               ORDER BY created_at LIMIT 1 FOR UPDATE SKIP LOCKED\
             ) RETURNING {COLUMNS}"
        );
        let row = pool.query_opt(&sql, &[&device]).await?;
        row.as_ref().map(from_row).transpose()
    }

    async fn progress(
        &self,
        device: &str,
        id: &str,
        update: &CommandUpdate,
    ) -> Result<bool, GantryError> {
        let pool = pool(&self.db)?;
        let schema = schema();
        let state = update.state.as_deref().filter(|s| is_reported_state(s));
        let limit = i64::try_from(MAX_OUTPUT_BYTES).unwrap_or(i64::MAX);
        // `right` counts characters: at most this many, which is close enough to the byte limit for a log.
        let sql = format!(
            "UPDATE {schema}.pulley_commands SET \
               output = right(output || $3, $6::int), \
               state = COALESCE($4, state), \
               sent_at = COALESCE(sent_at, NOW()), \
               error = COALESCE($5, error), \
               finished_at = CASE WHEN $4 IN ('succeeded', 'failed') THEN NOW() ELSE finished_at END \
             WHERE id = $1 AND device = $2 AND state IN ('queued', 'sent', 'running')"
        );
        let changed = pool
            .execute(
                &sql,
                &[&id, &device, &update.output, &state, &update.error, &limit],
            )
            .await?;
        Ok(changed == 1)
    }

    async fn recent(&self, device: &str, limit: i64) -> Result<Vec<CommandRow>, GantryError> {
        let pool = pool(&self.db)?;
        let schema = schema();
        let sql = format!(
            "SELECT {COLUMNS} FROM {schema}.pulley_commands WHERE device = $1 ORDER BY created_at DESC LIMIT $2"
        );
        let rows = pool.query(&sql, &[&device, &limit]).await?;
        rows.iter().map(from_row).collect()
    }

    async fn get(&self, id: &str) -> Result<Option<CommandRow>, GantryError> {
        let pool = pool(&self.db)?;
        let schema = schema();
        let sql = format!("SELECT {COLUMNS} FROM {schema}.pulley_commands WHERE id = $1");
        let row = pool.query_opt(&sql, &[&id]).await?;
        row.as_ref().map(from_row).transpose()
    }

    async fn cancel(&self, id: &str) -> Result<bool, GantryError> {
        let pool = pool(&self.db)?;
        let schema = schema();
        let sql = format!(
            "UPDATE {schema}.pulley_commands SET state = 'cancelled', finished_at = NOW() \
             WHERE id = $1 AND state = 'queued'"
        );
        Ok(pool.execute(&sql, &[&id]).await? == 1)
    }

    async fn lose(
        &self,
        device: &str,
        running: &[String],
        before: Time,
    ) -> Result<u64, GantryError> {
        let pool = pool(&self.db)?;
        let schema = schema();
        // No arrays in quench-pg: the ids go as a JSON array.
        let running = quench_serde::json::to_string(&running);
        let sql = format!(
            "UPDATE {schema}.pulley_commands SET state = 'lost', finished_at = NOW(), \
               error = 'the device stopped running it (pulley restarted, or the device went down)' \
             WHERE device = $1 AND state = 'running' AND sent_at < $2 AND NOT jsonb_exists($3::text::jsonb, id)"
        );
        Ok(pool.execute(&sql, &[&device, &before, &running]).await?)
    }

    async fn requeue(
        &self,
        device: &str,
        running: &[String],
        before: Time,
    ) -> Result<u64, GantryError> {
        let pool = pool(&self.db)?;
        let schema = schema();
        let running = quench_serde::json::to_string(&running);
        let sql = format!(
            "UPDATE {schema}.pulley_commands SET state = 'queued', sent_at = NULL \
             WHERE device = $1 AND state = 'sent' AND sent_at < $2 AND NOT jsonb_exists($3::text::jsonb, id)"
        );
        Ok(pool.execute(&sql, &[&device, &before, &running]).await?)
    }

    async fn forget(&self, _device: &str) -> Result<(), GantryError> {
        Ok(())
    }
}

/// The commands in memory, for tests.
#[derive(Debug, Default)]
pub struct MemoryCommands {
    rows: Mutex<Vec<CommandRow>>,
}

impl MemoryCommands {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn rows(&self) -> std::sync::MutexGuard<'_, Vec<CommandRow>> {
        self.rows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Sets when a command was handed out, as a test needs it.
    pub fn set_sent_at(&self, id: &str, at: Time) {
        if let Some(row) = self.rows().iter_mut().find(|row| row.id == id) {
            row.sent_at = Some(at);
        }
    }
}

#[async_trait]
impl CommandStore for MemoryCommands {
    async fn queue(
        &self,
        device: &str,
        mut command: Command,
        by: &str,
    ) -> Result<CommandRow, GantryError> {
        command.id = Uuid::new_v4().to_string();
        let row = CommandRow {
            id: command.id.clone(),
            device: device.to_string(),
            command,
            state: "queued".to_string(),
            output: String::new(),
            error: None,
            requested_by: by.to_string(),
            created_at: Time::now(),
            sent_at: None,
            finished_at: None,
        };
        self.rows().push(row.clone());
        Ok(row)
    }

    async fn claim(&self, device: &str) -> Result<Option<CommandRow>, GantryError> {
        Ok(self
            .rows()
            .iter_mut()
            .find(|row| row.device == device && row.state == "queued")
            .map(|row| {
                row.state = "sent".to_string();
                row.sent_at = Some(Time::now());
                row.clone()
            }))
    }

    async fn progress(
        &self,
        device: &str,
        id: &str,
        update: &CommandUpdate,
    ) -> Result<bool, GantryError> {
        let mut rows = self.rows();
        let Some(row) = rows.iter_mut().find(|row| {
            row.id == id && row.device == device && matches!(row.state.as_str(), "sent" | "running")
        }) else {
            return Ok(false);
        };
        row.output.push_str(&update.output);
        row.output = keep_tail(&row.output).to_string();
        row.sent_at.get_or_insert_with(Time::now);
        if let Some(state) = update.state.as_deref().filter(|s| is_reported_state(s)) {
            row.state = state.to_string();
            if state != "running" {
                row.finished_at = Some(Time::now());
            }
        }
        if update.error.is_some() {
            row.error.clone_from(&update.error);
        }
        drop(rows);
        Ok(true)
    }

    async fn recent(&self, device: &str, limit: i64) -> Result<Vec<CommandRow>, GantryError> {
        let take = usize::try_from(limit).unwrap_or(0);
        Ok(self
            .rows()
            .iter()
            .rev()
            .filter(|row| row.device == device)
            .take(take)
            .cloned()
            .collect())
    }

    async fn get(&self, id: &str) -> Result<Option<CommandRow>, GantryError> {
        Ok(self.rows().iter().find(|row| row.id == id).cloned())
    }

    async fn cancel(&self, id: &str) -> Result<bool, GantryError> {
        Ok(self
            .rows()
            .iter_mut()
            .find(|row| row.id == id && row.state == "queued")
            .is_some_and(|row| {
                row.state = "cancelled".to_string();
                row.finished_at = Some(Time::now());
                true
            }))
    }

    async fn lose(
        &self,
        device: &str,
        running: &[String],
        before: Time,
    ) -> Result<u64, GantryError> {
        let mut lost = 0;
        for row in self.rows().iter_mut().filter(|row| {
            row.device == device
                && row.state == "running"
                && row.sent_at.is_some_and(|at| at < before)
                && !running.contains(&row.id)
        }) {
            row.state = "lost".to_string();
            row.finished_at = Some(Time::now());
            row.error = Some(
                "the device stopped running it (pulley restarted, or the device went down)"
                    .to_string(),
            );
            lost += 1;
        }
        Ok(lost)
    }

    async fn requeue(
        &self,
        device: &str,
        running: &[String],
        before: Time,
    ) -> Result<u64, GantryError> {
        let mut again = 0;
        for row in self.rows().iter_mut().filter(|row| {
            row.device == device
                && row.state == "sent"
                && row.sent_at.is_some_and(|at| at < before)
                && !running.contains(&row.id)
        }) {
            row.state = "queued".to_string();
            row.sent_at = None;
            again += 1;
        }
        Ok(again)
    }

    async fn forget(&self, device: &str) -> Result<(), GantryError> {
        self.rows().retain(|row| row.device != device);
        Ok(())
    }
}
