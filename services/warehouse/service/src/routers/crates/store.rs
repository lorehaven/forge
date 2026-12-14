//! What publish, yank, owner changes and GC share: which crate a name means, one lock per crate, and file writes that
//! never leave half a file behind.

use crate::domain::crate_index::list_crates;
use crate::routers::crates::{crates_storage_root, index_file_path, validate_crate_name};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use tokio::sync::OwnedMutexGuard;

static LOCKS: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// The form in which two names are the same crate, as on crates.io: case and `-` / `_` do not tell crates apart.
#[must_use]
pub fn canonical_name(name: &str) -> String {
    name.to_ascii_lowercase().replace('_', "-")
}

/// Holds the crate until the guard is dropped. Every spelling of a name shares one lock.
///
/// Warehouse runs as a single replica, so a lock in the process is enough.
pub async fn lock_crate(name: &str) -> OwnedMutexGuard<()> {
    let lock = LOCKS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(canonical_name(name))
        .or_default()
        .clone();
    lock.lock_owned().await
}

/// The published crate `name` means, in its stored spelling: the exact name if there is one, else one that differs only
/// in case or `-` / `_`.
#[must_use]
pub fn existing_name(name: &str) -> Option<String> {
    if !validate_crate_name(name) {
        return None;
    }
    let root = PathBuf::from(crates_storage_root());
    let mut names = list_crates();
    if let Ok(entries) = std::fs::read_dir(&root) {
        names.extend(
            entries
                .flatten()
                .filter(|entry| entry.path().is_dir())
                .filter_map(|entry| entry.file_name().into_string().ok())
                .filter(|dir| dir != "index" && validate_crate_name(dir)),
        );
    }
    let has_files = name != "index" && root.join(name).is_dir();
    if has_files || index_file_path(name).is_some_and(|path| path.is_file()) {
        return Some(name.to_string());
    }
    let wanted = canonical_name(name);
    names.into_iter().find(|n| canonical_name(n) == wanted)
}

/// Writes `data` beside `path` and renames it into place, so a reader sees the old file or the new one.
///
/// # Errors
/// When the directory cannot be made or the file cannot be written or renamed.
pub async fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let Some(parent) = path.parent() else {
        return Err(std::io::Error::other("path has no parent directory"));
    };
    tokio::fs::create_dir_all(parent).await?;
    // The `.` keeps a left-over temporary file from being listed as a crate: a crate name has none.
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    tokio::fs::write(&temporary, data).await?;
    tokio::fs::rename(&temporary, path).await
}
