//! File storages: the list, creating, editing and removing a dynamic one, the files of one, and removing a file.

use super::{Session, error, internal, no_content, ok};
use crate::domain::storage::{self, DynamicStorage, NewStorage as DbNewStorage, StorageUpdate};
use crate::domain::storage_file;
use crate::routers::files::authz::{can_on_static_claims, can_on_storage_claims};
use crate::routers::files::{confined, dynamic, relative};
use quench_db::prelude::Db;
use quench_http::prelude::{Inject, Json, Path, Query, Response, get, http::StatusCode, post};
use quench_serde::Deserialize;
use std::path::Path as FsPath;
use warehouse_core::tree::normalize_path;
use warehouse_core::{
    Browse, BrowseFile, FileRef, NewStorage, StaticStorage, StorageChanges, Storages,
};

/// Safety bound on how many entries of one directory a listing holds, not a page size.
const DIRECTORY_CAP: usize = 50_000;

fn wire(storage: DynamicStorage) -> warehouse_core::DynamicStorage {
    warehouse_core::DynamicStorage {
        name: storage.name,
        owner: storage.owner,
        max_file_bytes: storage.max_file_bytes,
        quota_bytes: storage.quota_bytes,
        used_bytes: storage.used_bytes,
        sync_enabled: storage.sync_enabled,
        created: storage.created_at.format("%Y-%m-%d %H:%M UTC"),
    }
}

/// The configured (static) storages and the database ones.
#[get("/ui/api/files/storages")]
pub async fn storages(session: Session, Inject(db): Inject<Db>) -> Response {
    if let Err(response) = session.require() {
        return response;
    }
    let mut fixed = Vec::new();
    for s in crate::routers::files::storages() {
        let (quota_bytes, used_bytes) = crate::routers::files::static_usage(s).await;
        fixed.push(StaticStorage {
            name: s.name.clone(),
            root: s.root.display().to_string(),
            quota_bytes,
            used_bytes,
        });
    }
    let dynamic = if crate::routers::files_enabled() {
        storage::list(&db).await.unwrap_or_default()
    } else {
        Vec::new()
    };
    ok(&Storages {
        fixed,
        dynamic: dynamic.into_iter().map(wire).collect(),
    })
}

/// Parses a size the form already turned into bytes: negative is not a size.
const fn non_negative(value: Option<i64>) -> Result<Option<i64>, ()> {
    match value {
        Some(v) if v < 0 => Err(()),
        other => Ok(other),
    }
}

#[post("/ui/api/files/storages")]
pub async fn create(
    session: Session,
    Inject(db): Inject<Db>,
    Json(body): Json<NewStorage>,
) -> Response {
    if let Err(response) = session.manager() {
        return response;
    }
    if !crate::routers::files_enabled() {
        return error(StatusCode::NOT_FOUND, "api_error_files_disabled");
    }

    let name = body.name.trim().to_string();
    let owner = body.owner.trim().to_string();
    if !crate::routers::files::valid_storage_name(&name) {
        return error(StatusCode::BAD_REQUEST, "api_error_invalid_storage_name");
    }
    if owner.is_empty() {
        return error(StatusCode::BAD_REQUEST, "api_error_storage_owner_required");
    }
    if crate::routers::files::storage(&name).is_some() {
        return error(StatusCode::CONFLICT, "api_error_storage_name_static_clash");
    }
    let Ok(quota) = non_negative(body.quota_bytes) else {
        return error(StatusCode::BAD_REQUEST, "api_error_invalid_quota");
    };
    let Ok(max_file_bytes) = non_negative(body.max_file_bytes) else {
        return error(StatusCode::BAD_REQUEST, "api_error_invalid_max_file");
    };

    let new = DbNewStorage {
        name,
        owner,
        max_file_bytes,
        quota_bytes: quota.unwrap_or_else(dynamic::default_quota_bytes),
        sync_enabled: body.sync_enabled,
    };
    match storage::create(&db, &new).await {
        Ok(created) => ok(&wire(created)),
        Err(problem) if problem.is_unique_violation() => {
            error(StatusCode::CONFLICT, "api_error_storage_exists")
        }
        Err(problem) if problem.is_foreign_key_violation() => {
            error(StatusCode::BAD_REQUEST, "api_error_storage_owner_unknown")
        }
        Err(problem) => {
            quench_log::error!("UI create dynamic storage failed: {problem}");
            internal()
        }
    }
}

#[post("/ui/api/files/storages/{name}/edit")]
pub async fn edit(
    session: Session,
    Path(name): Path<String>,
    Inject(db): Inject<Db>,
    Json(body): Json<StorageChanges>,
) -> Response {
    if let Err(response) = session.manager() {
        return response;
    }
    if !crate::routers::files_enabled() {
        return error(StatusCode::NOT_FOUND, "api_error_files_disabled");
    }
    let Ok(quota_bytes) = non_negative(body.quota_bytes) else {
        return error(StatusCode::BAD_REQUEST, "api_error_invalid_quota");
    };
    let Ok(max_file) = non_negative(body.max_file_bytes) else {
        return error(StatusCode::BAD_REQUEST, "api_error_invalid_max_file");
    };
    let max_file_bytes = if body.clear_max_file {
        Some(None)
    } else {
        max_file.map(Some)
    };

    let changes = StorageUpdate {
        max_file_bytes,
        quota_bytes,
        sync_enabled: Some(body.sync_enabled),
    };
    match storage::update(&db, &name, &changes).await {
        Ok(Some(updated)) => ok(&wire(updated)),
        Ok(None) => error(StatusCode::NOT_FOUND, "api_error_storage_not_found"),
        Err(problem) => {
            quench_log::error!("UI edit dynamic storage failed: {problem}");
            internal()
        }
    }
}

/// Removes a database storage with every file in it.
#[post("/ui/api/files/storages/{name}/delete")]
pub async fn delete(
    session: Session,
    Path(name): Path<String>,
    Inject(db): Inject<Db>,
) -> Response {
    if let Err(response) = session.manager() {
        return response;
    }
    if !crate::routers::files_enabled() {
        return error(StatusCode::NOT_FOUND, "api_error_files_disabled");
    }
    let Ok(Some(found)) = storage::read(&db, &name).await else {
        return error(StatusCode::NOT_FOUND, "api_error_storage_not_found");
    };

    // Mirrors `routers::files::ops::storages::remove`.
    if let Some(root) = dynamic::root()
        && let Ok(files) = storage_file::list_files(&db, &found.name, "").await
    {
        for file in files {
            let _ = storage_file::delete_file(&db, &found.name, &file.path, |sha256| {
                dynamic::blob_path(&root, sha256)
            })
            .await;
        }
    }
    match storage::delete(&db, &found.name).await {
        Ok(_) => no_content(),
        Err(problem) => {
            quench_log::error!("UI delete dynamic storage failed: {problem}");
            internal()
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct BrowseQuery {
    pub storage: String,
    /// The directory or file being looked at; empty is the top.
    #[serde(default)]
    pub path: String,
}

/// The entries directly in one directory; paths are from the storage's top.
#[derive(Default)]
struct Directory {
    files: Vec<BrowseFile>,
    dirs: Vec<String>,
    truncated: bool,
}

/// The top of a storage and every directory down to a path, gathered into one answer.
#[derive(Default)]
struct Tree {
    files: Vec<BrowseFile>,
    dirs: Vec<String>,
    listed: Vec<String>,
    truncated: bool,
}

impl Tree {
    fn add(&mut self, dir: String, found: Directory) {
        self.files.extend(found.files);
        self.dirs.extend(found.dirs);
        self.truncated = found.truncated;
        self.listed.push(dir);
    }
}

/// The top (`""`), then each directory on the way to `path`, `path` included.
fn way_to(path: &str) -> Vec<String> {
    let path = normalize_path(path);
    let mut way = vec![String::new()];
    way.extend(
        path.match_indices('/')
            .map(|(at, _)| path[..at].to_string()),
    );
    if !path.is_empty() {
        way.push(path);
    }
    way
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// The files and directories of a storage at its top and down to `path`, with each file's size, and whether the caller
/// may read it.
///
/// A fixed storage is open to the blanket `warehouse:read` (or `write`) or a `warehouse:storage:<name>:read` grant; a
/// database storage to its owner, a wildcard role or a `warehouse:storage:<name>:read` grant.
#[get("/ui/api/files/browse")]
pub async fn browse(
    session: Session,
    Query(query): Query<BrowseQuery>,
    Inject(db): Inject<Db>,
) -> Response {
    let claims = match session.require() {
        Ok(claims) => claims,
        Err(response) => return response,
    };
    let name = query.storage;
    let way = way_to(&query.path);

    let dynamic_storages = if crate::routers::files_enabled() {
        storage::list(&db).await.unwrap_or_default()
    } else {
        Vec::new()
    };
    let answer = |access: &str, tree: Tree, can_share: bool| Browse {
        storage: name.clone(),
        access: access.to_string(),
        files: tree.files,
        dirs: tree.dirs,
        listed: tree.listed,
        truncated: tree.truncated,
        can_share,
    };

    if let Some(found) = dynamic_storages.iter().find(|s| s.name == name) {
        if !can_on_storage_claims(&claims, found, "read") {
            return ok(&answer(Browse::DENIED, Tree::default(), false));
        }
        let tree = dynamic_tree(&db, &name, way).await;
        let can_share = can_on_storage_claims(&claims, found, "write");
        return ok(&answer(Browse::READABLE, tree, can_share));
    }
    if let Some(found) = crate::routers::files::storage(&name) {
        if !can_on_static_claims(&claims, &found.name, "read") {
            return ok(&answer(Browse::DENIED, Tree::default(), false));
        }
        let tree = static_tree(&found.root, way).await;
        let can_share = can_on_static_claims(&claims, &found.name, "write");
        return ok(&answer(Browse::READABLE, tree, can_share));
    }
    ok(&answer(Browse::MISSING, Tree::default(), false))
}

/// Stops at the first step of `way` that is not a directory: one with no files below it.
async fn dynamic_tree(db: &Db, name: &str, way: Vec<String>) -> Tree {
    let mut tree = Tree::default();
    for dir in way {
        let limit = i64::try_from(DIRECTORY_CAP + 1).unwrap_or(i64::MAX);
        let mut children = storage_file::children(db, name, &dir, limit)
            .await
            .unwrap_or_default();
        if children.is_empty() && !dir.is_empty() {
            break;
        }
        let mut found = Directory {
            truncated: children.len() > DIRECTORY_CAP,
            ..Directory::default()
        };
        children.truncate(DIRECTORY_CAP);
        for child in children {
            let path = join(&dir, &child.name);
            if child.is_dir {
                found.dirs.push(path);
            } else {
                found.files.push(BrowseFile {
                    path,
                    size: Some(child.size),
                });
            }
        }
        tree.add(dir, found);
    }
    tree
}

/// Stops at the first step of `way` that is not a directory inside the storage.
async fn static_tree(root: &FsPath, way: Vec<String>) -> Tree {
    let mut tree = Tree::default();
    for dir in way {
        let Some(found) = static_directory(root, &dir).await else {
            break;
        };
        tree.add(dir, found);
    }
    tree
}

/// One directory of a static storage; links and `.part` staging files are skipped. Directories are kept first when
/// there is more than the cap.
async fn static_directory(root: &FsPath, dir: &str) -> Option<Directory> {
    let target = if dir.is_empty() {
        root.to_path_buf()
    } else {
        root.join(relative(dir).ok()?)
    };
    if !confined(root, &target).await {
        return None;
    }
    let mut reader = tokio::fs::read_dir(&target).await.ok()?;
    let mut found = Directory::default();
    while let Ok(Some(entry)) = reader.next_entry().await {
        let file_name = entry.file_name().to_string_lossy().to_string();
        if file_name.starts_with('.')
            && FsPath::new(&file_name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("part"))
        {
            continue;
        }
        let Ok(metadata) = entry.metadata().await else {
            continue;
        };
        let path = join(dir, &file_name);
        if metadata.is_dir() {
            found.dirs.push(path);
        } else if metadata.is_file() {
            found.files.push(BrowseFile {
                path,
                size: Some(metadata.len().cast_signed()),
            });
        }
    }
    found.dirs.sort();
    found.files.sort_by(|a, b| a.path.cmp(&b.path));
    found.truncated = found.dirs.len() + found.files.len() > DIRECTORY_CAP;
    found.dirs.truncate(DIRECTORY_CAP);
    found.files.truncate(DIRECTORY_CAP - found.dirs.len());
    Some(found)
}

/// Removes one file of a storage (a database storage keeps its blob counts and quota right; a static one is unlinked).
#[post("/ui/api/files/delete-file")]
pub async fn delete_file(
    session: Session,
    Inject(db): Inject<Db>,
    Json(body): Json<FileRef>,
) -> Response {
    if let Err(response) = session.manager() {
        return response;
    }
    if !crate::routers::files_enabled() {
        return error(StatusCode::NOT_FOUND, "api_error_files_disabled");
    }
    let (storage_name, path) = (body.storage, body.path);
    if crate::routers::files::relative(&path).is_err() {
        return error(StatusCode::BAD_REQUEST, "api_error_invalid_path");
    }

    // Dynamic storage: the domain layer owns the blob ref-count and quota.
    if storage::read(&db, &storage_name)
        .await
        .ok()
        .flatten()
        .is_some()
    {
        let Some(root) = dynamic::root() else {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "api_error_no_dynamic_root",
            );
        };
        return match storage_file::delete_file(&db, &storage_name, &path, |sha256| {
            dynamic::blob_path(&root, sha256)
        })
        .await
        {
            Ok(true) => no_content(),
            Ok(false) => error(StatusCode::NOT_FOUND, "api_error_file_not_found"),
            Err(problem) => {
                quench_log::error!("UI delete dynamic file failed: {problem}");
                internal()
            }
        };
    }

    // Static storage: a plain unlink, confined to the storage root.
    let Some(found) = crate::routers::files::storage(&storage_name) else {
        return error(StatusCode::NOT_FOUND, "api_error_storage_not_found");
    };
    let Ok(target) = crate::routers::files::resolve(found, &path) else {
        return error(StatusCode::BAD_REQUEST, "api_error_invalid_path");
    };
    if !crate::routers::files::confined(&found.root, &target).await {
        return error(StatusCode::FORBIDDEN, "api_error_path_escapes_storage");
    }
    match tokio::fs::remove_file(&target).await {
        Ok(()) => no_content(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            error(StatusCode::NOT_FOUND, "api_error_file_not_found")
        }
        Err(err) => {
            quench_log::error!("UI delete static file failed: {err}");
            internal()
        }
    }
}

pub fn register_routes() {
    let _ = storages as fn(_, _) -> _;
    let _ = create as fn(_, _, _) -> _;
    let _ = edit as fn(_, _, _, _) -> _;
    let _ = delete as fn(_, _, _) -> _;
    let _ = browse as fn(_, _, _) -> _;
    let _ = delete_file as fn(_, _, _) -> _;
}
