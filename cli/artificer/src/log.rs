//! Append-only JSONL record of a run: every prompt, reply, edit and gate result, so a run can be replayed and scored.
//! Events can also be streamed to a channel (the TUI watches a run that way).

use quench_serde::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc::UnboundedSender;

pub type EventSender = UnboundedSender<Value>;

static QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A front end that owns the terminal (the chat, the dashboard) turns plain progress lines off: they would be written
/// through its screen.
pub fn set_quiet(quiet: bool) {
    QUIET.store(quiet, std::sync::atomic::Ordering::SeqCst);
}

/// A progress line for the person at the terminal, unless a full-screen front end is running.
pub fn progress(line: &str) {
    if !QUIET.load(std::sync::atomic::Ordering::SeqCst) {
        eprintln!("{line}");
    }
}

#[derive(Debug)]
pub struct Log {
    path: PathBuf,
    events: Option<EventSender>,
}

impl Log {
    #[must_use]
    pub fn new(path: PathBuf, events: Option<EventSender>) -> Self {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        Self { path, events }
    }

    #[allow(clippy::needless_pass_by_value)] // callers build the value in the call: `json!({ .. })`
    pub fn event(&self, kind: &str, data: Value) {
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let line = json!({ "at": at, "kind": kind, "data": data });
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            let _ = writeln!(file, "{line}");
        }
        if let Some(tx) = &self.events {
            let _ = tx.send(line);
        }
    }
}
