//! Memory across runs: short lessons learned when a step needed retries (an error and what fixed it), and facts the user
//! adds by hand. Entries are recalled by word overlap with the task (for the planner) or with a failure (for the
//! worker's retries), so only relevant notes reach a prompt.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Entry {
    pub at: u64,
    /// `lesson` (learned from a run), `note` (added by hand).
    pub kind: String,
    pub text: String,
    /// Compiler error codes and other exact keys the entry applies to, like `E0499`.
    #[serde(default)]
    pub tags: Vec<String>,
}

pub struct Store {
    path: PathBuf,
}

const STOP: [&str; 24] = [
    "the", "and", "for", "with", "that", "this", "from", "into", "are", "was", "not", "use",
    "when", "then", "than", "have", "has", "must", "should", "will", "can", "its", "your", "you",
];

fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .map(str::to_lowercase)
        .filter(|w| w.len() >= 3 && !STOP.contains(&w.as_str()))
        .collect()
}

/// Compiler error codes (`E0499`) mentioned in `text`.
pub fn error_codes(text: &str) -> Vec<String> {
    let mut codes = BTreeSet::new();
    let bytes = text.as_bytes();
    for i in 0..bytes.len().saturating_sub(4) {
        if bytes[i] == b'E'
            && bytes[i + 1..i + 5].iter().all(u8::is_ascii_digit)
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            codes.insert(text[i..i + 5].to_string());
        }
    }
    codes.into_iter().collect()
}

impl Store {
    /// The store for one project under `dir` (usually `<run_dir>/memory`).
    pub fn open(dir: &Path, project: &str) -> Self {
        let key: String = project
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        Self {
            path: dir.join(format!("{key}.jsonl")),
        }
    }

    pub fn entries(&self) -> Vec<Entry> {
        std::fs::read_to_string(&self.path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    /// Add an entry unless the same text is already stored. Returns whether it was new.
    pub fn add(&self, kind: &str, text: &str, tags: Vec<String>) -> Result<bool> {
        let text = text.trim();
        if text.is_empty() || self.entries().iter().any(|e| e.text == text) {
            return Ok(false);
        }
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let entry = Entry {
            at,
            kind: kind.to_string(),
            text: text.to_string(),
            tags,
        };
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .with_context(|| format!("opening {}", self.path.display()))?;
        writeln!(file, "{}", serde_json::to_string(&entry)?)?;
        Ok(true)
    }

    /// Remove the entry at `index` (as numbered by `entries`).
    pub fn remove(&self, index: usize) -> Result<Option<Entry>> {
        let mut entries = self.entries();
        if index >= entries.len() {
            return Ok(None);
        }
        let gone = entries.remove(index);
        let text: String = entries
            .iter()
            .map(|e| format!("{}\n", serde_json::to_string(e).unwrap_or_default()))
            .collect();
        std::fs::write(&self.path, text)?;
        Ok(Some(gone))
    }

    /// Up to `k` entries relevant to `query`, best first. An entry's error-code tag found in the query counts triple.
    pub fn recall(&self, query: &str, k: usize) -> Vec<String> {
        let q = words(query);
        let codes = error_codes(query);
        let mut scored: Vec<(usize, u64, String)> = self
            .entries()
            .into_iter()
            .filter_map(|e| {
                let overlap = words(&e.text).intersection(&q).count();
                let tagged = e
                    .tags
                    .iter()
                    .filter(|t| codes.contains(t) || q.contains(&t.to_lowercase()))
                    .count();
                let score = overlap + 3 * tagged;
                (score > 0 && (tagged > 0 || overlap >= 2)).then_some((score, e.at, e.text))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
        scored.into_iter().take(k).map(|(_, _, t)| t).collect()
    }
}

/// What a run consults: notes about this project, and general lessons learned in any project (a borrow-checker fix
/// found in one crate applies to the next).
pub struct Memory {
    pub project: Store,
    pub global: Store,
}

impl Memory {
    pub fn open(dir: &Path, project: &str) -> Self {
        Self {
            project: Store::open(dir, project),
            global: Store::open(dir, "_global"),
        }
    }

    /// Project notes first, then global lessons, `k` in total.
    pub fn recall(&self, query: &str, k: usize) -> Vec<String> {
        let mut out = self.project.recall(query, k);
        for lesson in self.global.recall(query, k) {
            if out.len() >= k {
                break;
            }
            if !out.contains(&lesson) {
                out.push(lesson);
            }
        }
        out
    }

    /// Lessons are general by construction, so they go to the global store.
    pub fn learn(&self, text: &str, tags: Vec<String>) -> Result<bool> {
        self.global.add("lesson", text, tags)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_error_codes() {
        assert_eq!(
            error_codes("error[E0499]: cannot borrow\nerror[E0382] and E0499 again; XE0001"),
            vec!["E0382", "E0499"]
        );
    }

    #[test]
    fn recall_prefers_tagged_and_overlapping_entries_and_ignores_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), "proj");
        assert!(
            store
                .add(
                    "lesson",
                    "Swap two elements of one Vec with v.swap(i, j), not mem::swap on two borrows.",
                    vec!["E0499".into()]
                )
                .unwrap()
        );
        assert!(
            store
                .add(
                    "note",
                    "Prefer the standard library over extra crates for parsing numbers.",
                    vec![]
                )
                .unwrap()
        );
        assert!(
            store
                .add(
                    "lesson",
                    "Unrelated note about database migrations.",
                    vec![]
                )
                .unwrap()
        );
        assert!(
            !store
                .add(
                    "lesson",
                    "Unrelated note about database migrations.",
                    vec![]
                )
                .unwrap(),
            "duplicates are not stored twice"
        );

        let hits = store.recall(
            "error[E0499]: cannot borrow `m` as mutable more than once",
            3,
        );
        assert_eq!(hits.len(), 1);
        assert!(hits[0].contains("v.swap"));
        let hits = store.recall("write a parser for numbers using the standard library", 3);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].contains("standard library"));
        assert!(store.recall("completely different topic", 3).is_empty());
    }

    #[test]
    fn global_lessons_reach_other_projects() {
        let dir = tempfile::tempdir().unwrap();
        let a = Memory::open(dir.path(), "alpha");
        a.learn(
            "Use slice.swap(i, j) instead of mem::swap on two indexes of one slice.",
            vec!["E0499".into()],
        )
        .unwrap();
        a.project
            .add(
                "note",
                "alpha prefers anyhow for errors in the binary",
                vec![],
            )
            .unwrap();
        let b = Memory::open(dir.path(), "beta");
        let hits = b.recall("error[E0499]: cannot borrow as mutable more than once", 3);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].contains("slice.swap"));
        assert!(
            b.recall("anyhow errors binary", 3).is_empty(),
            "project notes stay in their project"
        );
        assert_eq!(a.recall("anyhow for errors in the binary", 3).len(), 1);
    }

    #[test]
    fn entries_can_be_removed_by_index() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), "p/q");
        store.add("note", "first note here", vec![]).unwrap();
        store.add("note", "second note here", vec![]).unwrap();
        assert_eq!(store.remove(0).unwrap().unwrap().text, "first note here");
        assert_eq!(store.entries().len(), 1);
        assert!(store.remove(5).unwrap().is_none());
    }
}
