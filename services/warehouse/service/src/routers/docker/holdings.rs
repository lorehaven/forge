//! Which repository holds which content.
//!
//! Blobs and manifests are stored once, whichever repository they came through, so the repository in a path says nothing
//! about a digest. Someone trusted with every repository does not need it to; someone with a grant on one repository does.
//! A repository holds what was uploaded, mounted or pushed through it (`<repo>/_links/<hex>`), and everything its tags
//! reach, which covers what was pushed before links were recorded.

use crate::routers::admin::docker::gc::mark_manifest_references;
use crate::routers::docker::{digest_hex, manifest_path, repository_path};
use crate::routers::docker_storage_root;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};

fn link_path(repository: &str, digest: &str) -> Option<PathBuf> {
    Some(
        repository_path(repository)?
            .join("_links")
            .join(digest_hex(digest)?),
    )
}

/// Notes that `repository` holds `digest`. A failure is logged and no more: only a per-repository grant depends on it, and
/// that errs towards refusing.
pub async fn record(repository: &str, digest: &str) {
    let Some(path) = link_path(repository, digest) else {
        return;
    };
    if let Some(parent) = path.parent()
        && let Err(e) = tokio::fs::create_dir_all(parent).await
    {
        quench_log::warn!("Docker: cannot note that {repository} holds {digest}: {e}");
        return;
    }
    if let Err(e) = tokio::fs::write(&path, b"").await {
        quench_log::warn!("Docker: cannot note that {repository} holds {digest}: {e}");
    }
}

pub async fn forget(repository: &str, digest: &str) {
    if let Some(path) = link_path(repository, digest) {
        let _ = tokio::fs::remove_file(path).await;
    }
}

/// Whether `repository` holds `digest`.
pub async fn holds(repository: &str, digest: &str) -> bool {
    let Some(link) = link_path(repository, digest) else {
        return false;
    };
    if tokio::fs::metadata(link).await.is_ok() {
        return true;
    }
    tagged_reach(repository, digest).await
}

/// Whether a tag of `repository` leads to `digest`.
async fn tagged_reach(repository: &str, digest: &str) -> bool {
    let Some(tags) = repository_path(repository).map(|path| path.join("tags")) else {
        return false;
    };
    let Ok(mut entries) = tokio::fs::read_dir(tags).await else {
        return false;
    };
    let mut to_visit = VecDeque::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        if let Ok(target) = tokio::fs::read_to_string(entry.path()).await {
            to_visit.push_back(target.trim().to_string());
        }
    }

    let mut visited = HashSet::new();
    let mut blobs = HashSet::new();
    while let Some(manifest) = to_visit.pop_front() {
        if manifest == digest {
            return true;
        }
        if !visited.insert(manifest.clone()) {
            continue;
        }
        let Some(path) = manifest_path(&manifest) else {
            continue;
        };
        if let Ok(data) = tokio::fs::read(path).await {
            mark_manifest_references(&data, &mut blobs, &mut to_visit);
            if blobs.contains(digest) {
                return true;
            }
        }
    }
    false
}

/// Whether a repository other than `repository` holds `digest`.
pub async fn held_elsewhere(repository: &str, digest: &str) -> bool {
    let root = PathBuf::from(docker_storage_root());
    let mut names = Vec::new();
    collect(&root, "", &mut names);
    for name in names.iter().filter(|name| *name != repository) {
        if holds(name, digest).await {
            return true;
        }
    }
    false
}

/// Every directory with tags or links, tagged or not.
fn collect(dir: &Path, prefix: &str, names: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let stored_content = prefix.is_empty() && matches!(name.as_str(), "blobs" | "manifests");
        if !path.is_dir() || stored_content || matches!(name.as_str(), "_links" | "_uploads") {
            continue;
        }
        let name = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        if path.join("tags").is_dir() || path.join("_links").is_dir() {
            names.push(name.clone());
        }
        collect(&path, &name, names);
    }
}
