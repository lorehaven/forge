//! What the registry knows about one crate: its versions, newest first, from the sparse index and the stored archives.

use crate::domain::crate_index::{IndexRecord, list_versions};
use crate::routers::crates::crate_file_path;
use crate::routers::crates::search::{compare_versions, manifest_info_of};
use crate::routers::crates::store::existing_name;
use crate::routers::crates_storage_root;
use quench_http::prelude::{Path, Response, get, http::StatusCode};
use quench_serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Serialize)]
struct CrateSummary {
    name: String,
    /// The highest version that is not yanked; the highest of all when every one is.
    max_version: String,
    /// The binaries and categories that version's manifest declares.
    bins: Vec<String>,
    categories: Vec<String>,
}

#[derive(Debug, Serialize)]
struct CrateVersion {
    num: String,
    yanked: bool,
    /// SHA-256 of the `.crate`, as in the index.
    checksum: String,
    /// Bytes of the `.crate`; absent when the index names a version with no archive.
    crate_size: Option<u64>,
    features: HashMap<String, Vec<String>>,
    rust_version: Option<String>,
}

#[derive(Debug, Serialize)]
struct MetadataResponse {
    #[serde(rename = "crate")]
    summary: CrateSummary,
    versions: Vec<CrateVersion>,
}

async fn version_of(name: &str, record: IndexRecord) -> CrateVersion {
    let crate_size = match crate_file_path(name, &record.vers) {
        Some(path) => tokio::fs::metadata(path).await.ok().map(|m| m.len()),
        None => None,
    };
    let mut features = record.features;
    features.extend(record.features2.unwrap_or_default());
    CrateVersion {
        num: record.vers,
        yanked: record.yanked,
        checksum: record.cksum,
        crate_size,
        features,
        rust_version: record.rust_version,
    }
}

#[get("/api/v1/crates/{name}")]
#[quench_log::instrument]
pub async fn handle(Path(name): Path<String>) -> Response {
    let Some(name) = existing_name(&name) else {
        return not_found();
    };
    let mut records = list_versions(&name);
    records.sort_by(|a, b| compare_versions(&b.vers, &a.vers));
    let Some(newest) = records
        .iter()
        .find(|record| !record.yanked)
        .or_else(|| records.first())
    else {
        return not_found();
    };
    let max_version = newest.vers.clone();
    let crate_dir = PathBuf::from(crates_storage_root()).join(&name);
    let info = manifest_info_of(&crate_dir, &name, &max_version).await;

    let mut versions = Vec::with_capacity(records.len());
    for record in records {
        versions.push(version_of(&name, record).await);
    }

    Response::json(
        StatusCode::OK,
        &MetadataResponse {
            summary: CrateSummary {
                name,
                max_version,
                bins: info.bins,
                categories: info.categories,
            },
            versions,
        },
    )
    .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

fn not_found() -> Response {
    Response::json(
        StatusCode::NOT_FOUND,
        &quench_serde::json!({ "errors": [{ "detail": "crate not found" }] }),
    )
    .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

pub fn register_routes() {
    let _ = handle as fn(_) -> _;
}
