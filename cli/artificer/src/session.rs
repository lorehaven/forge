//! What the chat keeps between runs of the program.
//!
//! * **Sessions**: one JSON-lines file per conversation in `<dir>/.artificer/sessions/`, so a conversation can be taken up
//!   again for the directory it was held in (`--continue`, `--resume ID`).
//! * **Notes**: facts the person (or the assistant, on request) wants remembered, as a Markdown list that can be edited by
//!   hand. Project notes live in `<dir>/.artificer/notes.md`, global ones in `~/.config/artificer/notes.md`. They are put
//!   in front of the model at the start of every conversation.
//!
//! (The lessons the pipeline learns from retried steps are a different store, see `memory.rs`.)

use quench_core::bail;
use quench_core::error::{Context, Result};
use quench_serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The hidden directory of a working directory: sessions, notes, run logs.
pub const DIR: &str = ".artificer";

/// One line of a session file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub at: u64,
    /// `user` and `assistant` (the conversation), `note` (what a run left, shown to the model as context) and `step`
    /// (what the assistant did to answer: kept for the record, not shown to the model again).
    pub role: String,
    pub text: String,
}

/// A session in the listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub id: String,
    /// The first thing the person said.
    pub first: String,
    /// Turns of the person.
    pub turns: usize,
}

#[derive(Debug, Clone)]
pub struct Session {
    pub id: String,
    path: PathBuf,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `YYYYMMDD-HHMMSS` (UTC) of a time in seconds.
#[must_use]
#[allow(clippy::cast_possible_wrap)]
pub fn stamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    // civil date from a day count (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

#[must_use]
pub fn sessions_dir(root: &Path) -> PathBuf {
    root.join(DIR).join("sessions")
}

/// Keep the hidden directory out of version control, whatever the person uses.
fn hide(root: &Path) -> Result<()> {
    let dir = root.join(DIR);
    std::fs::create_dir_all(&dir)?;
    let ignore = dir.join(".gitignore");
    if !ignore.exists() {
        std::fs::write(ignore, "*\n")?;
    }
    Ok(())
}

impl Session {
    /// A new, empty session for the directory `root`.
    pub fn create(root: &Path) -> Result<Self> {
        hide(root)?;
        let dir = sessions_dir(root);
        std::fs::create_dir_all(&dir)?;
        let base = stamp(now());
        let mut id = base.clone();
        let mut n = 2;
        while dir.join(format!("{id}.jsonl")).exists() {
            id = format!("{base}-{n}");
            n += 1;
        }
        let path = dir.join(format!("{id}.jsonl"));
        std::fs::File::create(&path).with_context(|| format!("creating {}", path.display()))?;
        Ok(Self { id, path })
    }

    /// An existing session: `id` is its name or the start of it, as long as that is unambiguous.
    pub fn open(root: &Path, id: &str) -> Result<Self> {
        let all = ids(root);
        let exact = all.iter().find(|i| i.as_str() == id);
        let found: Vec<&String> = exact.map_or_else(
            || all.iter().filter(|i| i.starts_with(id)).collect(),
            |e| vec![e],
        );
        match found.as_slice() {
            [one] => Ok(Self {
                id: (*one).clone(),
                path: sessions_dir(root).join(format!("{one}.jsonl")),
            }),
            [] => bail!("there is no session '{id}' in {}", root.display()),
            many => bail!(
                "'{id}' fits {} sessions ({}): give more of the name",
                many.len(),
                many.iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    /// The newest session of the directory in which something was said, if there is one.
    #[must_use]
    pub fn latest(root: &Path) -> Option<Self> {
        let id = list(root).into_iter().next()?.id;
        Some(Self {
            path: sessions_dir(root).join(format!("{id}.jsonl")),
            id,
        })
    }

    pub fn append(&self, role: &str, text: &str) {
        let item = Item {
            at: now(),
            role: role.to_string(),
            text: text.to_string(),
        };
        // a conversation must not end because its record cannot be written: the person is told once, by the caller
        let _ = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(&self.path)
            .and_then(|mut f| {
                let line = quench_serde::json::to_string(&item);
                writeln!(f, "{line}")
            });
    }

    /// Remove the file of a session in which nothing was said, so that quitting at once leaves nothing behind.
    pub fn discard_if_empty(&self) {
        if self.items().is_empty() {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    #[must_use]
    pub fn items(&self) -> Vec<Item> {
        std::fs::read_to_string(&self.path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| quench_serde::json::from_str(l).ok())
            .collect()
    }
}

/// Session names of a directory, oldest first (the names sort by time).
fn ids(root: &Path) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(sessions_dir(root))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".jsonl").map(str::to_string)
        })
        .collect();
    found.sort();
    found
}

/// The sessions that hold something, newest first.
#[must_use]
pub fn list(root: &Path) -> Vec<Info> {
    let mut all: Vec<Info> = ids(root)
        .into_iter()
        .filter_map(|id| {
            let session = Session {
                path: sessions_dir(root).join(format!("{id}.jsonl")),
                id: id.clone(),
            };
            let users: Vec<Item> = session
                .items()
                .into_iter()
                .filter(|i| i.role == "user")
                .collect();
            let first = users
                .first()?
                .text
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(70)
                .collect();
            Some(Info {
                id,
                first,
                turns: users.len(),
            })
        })
        .collect();
    all.reverse();
    all
}

/// Where a note is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Project,
    Global,
}

impl Scope {
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Global => "global",
        }
    }
}

/// The directory of the global notes: `$ARTIFICER_HOME`, else `$XDG_CONFIG_HOME/artificer`, else `~/.config/artificer`.
#[must_use]
pub fn global_dir() -> Option<PathBuf> {
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    var("ARTIFICER_HOME")
        .or_else(|| var("XDG_CONFIG_HOME").map(|d| d.join("artificer")))
        .or_else(|| var("HOME").map(|d| d.join(".config").join("artificer")))
}

/// Where the notes of a conversation live: the working directory's and the global one.
#[derive(Debug, Clone)]
pub struct Places {
    pub root: PathBuf,
    pub global: Option<PathBuf>,
}

impl Places {
    #[must_use]
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            global: global_dir(),
        }
    }

    /// The notes file of a scope.
    #[must_use]
    pub fn path(&self, scope: Scope) -> Option<PathBuf> {
        match scope {
            Scope::Project => Some(self.root.join(DIR).join("notes.md")),
            Scope::Global => self.global.as_ref().map(|d| d.join("notes.md")),
        }
    }

    /// The notes of a scope: the list items of its file, without their dash.
    #[must_use]
    pub fn notes(&self, scope: Scope) -> Vec<String> {
        let Some(path) = self.path(scope) else {
            return Vec::new();
        };
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.trim().strip_prefix("- ").map(|t| t.trim().to_string()))
            .filter(|t| !t.is_empty())
            .collect()
    }

    /// Add a note (one line; the same note is not added twice). Returns whether it was new.
    pub fn add(&self, scope: Scope, text: &str) -> Result<bool> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        quench_core::ensure!(!text.is_empty(), "an empty note");
        if self.notes(scope).contains(&text) {
            return Ok(false);
        }
        let path = self
            .path(scope)
            .context("no place for global notes: HOME is not set")?;
        if scope == Scope::Project {
            hide(&self.root)?;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)?;
        if !old.is_empty() && !old.ends_with('\n') {
            writeln!(f)?;
        }
        if old.is_empty() {
            writeln!(f, "# Notes\n")?;
        }
        writeln!(f, "- {text}")?;
        Ok(true)
    }

    /// Remove note number `number` (counted from 1, as listed). Returns it.
    pub fn remove(&self, scope: Scope, number: usize) -> Result<Option<String>> {
        let Some(path) = self.path(scope) else {
            return Ok(None);
        };
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let mut seen = 0;
        let mut removed = None;
        let mut kept = Vec::new();
        for line in text.lines() {
            if let Some(t) = line
                .trim()
                .strip_prefix("- ")
                .filter(|t| !t.trim().is_empty())
            {
                seen += 1;
                if seen == number {
                    removed = Some(t.trim().to_string());
                    continue;
                }
            }
            kept.push(line);
        }
        if removed.is_some() {
            std::fs::write(&path, format!("{}\n", kept.join("\n")))?;
        }
        Ok(removed)
    }

    /// The notes as text for a prompt (empty when there are none).
    #[must_use]
    pub fn for_prompt(&self) -> String {
        let mut out = String::new();
        for (scope, title) in [
            (Scope::Global, "Notes for every project"),
            (Scope::Project, "Notes for this directory"),
        ] {
            let list = self.notes(scope);
            if !list.is_empty() {
                let _ = write!(
                    out,
                    "{title}:\n{}\n",
                    list.iter()
                        .map(|n| format!("- {n}"))
                        .collect::<Vec<_>>()
                        .join("\n")
                );
            }
        }
        out
    }
}
