use crate::routers::crates::access::Caller;
use crate::routers::crates::owners::{Owner, load_owners, save_owners};
use crate::routers::crates::store::{existing_name, lock_crate, write_atomic};
use crate::routers::crates::{
    crate_file_path, index_file_path, package, validate_crate_name, validate_version,
};
use crate::routers::docker::RawBody;
use crate::routers::docker::token::AuthorizationHeader;
use quench_core::stream::StreamExt;
use quench_http::prelude::{Response, http::StatusCode, put};
use quench_serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt::Write;

/// The default size limit of a `.crate`, overridden by `CRATES_MAX_BYTES`.
pub const DEFAULT_MAX_CRATE_BYTES: usize = 20 * 1024 * 1024;
/// The publish metadata carries the readme, so it is allowed some room.
const MAX_METADATA_BYTES: usize = 4 * 1024 * 1024;
const MAX_DEPS: usize = 500;
const MAX_FEATURES: usize = 300;

fn max_crate_bytes() -> usize {
    quench_core::env::get_or("CRATES_MAX_BYTES", "")
        .parse()
        .unwrap_or(DEFAULT_MAX_CRATE_BYTES)
}

#[derive(Debug, Deserialize)]
struct PublishMetadata {
    name: String,
    vers: String,
    deps: Vec<PublishDep>,
    features: HashMap<String, Vec<String>>,
    #[serde(default)]
    features2: Option<HashMap<String, Vec<String>>>,
    #[serde(default)]
    links: Option<String>,
    #[serde(default)]
    rust_version: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct PublishDep {
    name: String,
    version_req: String,
    features: Vec<String>,
    optional: bool,
    default_features: bool,
    target: Option<String>,
    kind: String,
    #[serde(default)]
    registry: Option<String>,
    #[serde(default)]
    explicit_name_in_toml: Option<String>,
}

#[derive(Debug, Serialize)]
struct IndexRecord {
    name: String,
    vers: String,
    deps: Vec<IndexDep>,
    cksum: String,
    features: HashMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    features2: Option<HashMap<String, Vec<String>>>,
    yanked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    links: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rust_version: Option<String>,
    v: u8,
}

#[derive(Debug, Serialize)]
struct IndexDep {
    name: String,
    req: String,
    features: Vec<String>,
    optional: bool,
    default_features: bool,
    target: Option<String>,
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    registry: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    package: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PublishWarnings {
    invalid_categories: Vec<String>,
    invalid_badges: Vec<String>,
    other: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct PublishResponse {
    warnings: PublishWarnings,
}

/// Reads from `body` into `buffer` until it holds `needed` bytes; `short` says what ran out.
async fn fill<B, E>(
    body: &mut (impl quench_core::stream::Stream<Item = Result<B, E>> + Unpin),
    buffer: &mut Vec<u8>,
    needed: usize,
    short: &str,
) -> Result<(), Response>
where
    B: AsRef<[u8]>,
    E: std::fmt::Display,
{
    while buffer.len() < needed {
        match body.next().await {
            Some(Ok(chunk)) => buffer.extend_from_slice(chunk.as_ref()),
            Some(Err(e)) => return Err(error_response(StatusCode::BAD_REQUEST, &e.to_string())),
            None => return Err(error_response(StatusCode::BAD_REQUEST, short)),
        }
    }
    Ok(())
}

impl IndexRecord {
    /// The sparse-index line for a version just published.
    fn new(meta: PublishMetadata, cksum: String) -> Self {
        let deps = meta
            .deps
            .into_iter()
            .map(|d| {
                let package = d.explicit_name_in_toml.filter(|p| p != &d.name);
                IndexDep {
                    name: d.name,
                    req: d.version_req,
                    features: d.features,
                    optional: d.optional,
                    default_features: d.default_features,
                    target: d.target,
                    kind: d.kind,
                    registry: d.registry,
                    package,
                }
            })
            .collect();

        Self {
            name: meta.name,
            vers: meta.vers,
            deps,
            cksum,
            features: meta.features,
            features2: meta.features2,
            yanked: false,
            links: meta.links,
            rust_version: meta.rust_version,
            v: 1,
        }
    }
}

/// Why the dependencies and features are too much to put in the index, if they are.
fn oversized(meta: &PublishMetadata) -> Option<&'static str> {
    let mut features = meta.features.iter().chain(meta.features2.iter().flatten());
    if meta.deps.len() > MAX_DEPS {
        Some("too many dependencies")
    } else if meta.features.len() + meta.features2.as_ref().map_or(0, HashMap::len) > MAX_FEATURES
        || features.any(|(_, enables)| enables.len() > MAX_FEATURES)
    {
        Some("too many features")
    } else if meta
        .deps
        .iter()
        .any(|dep| dep.features.len() > MAX_FEATURES)
    {
        Some("too many features on a dependency")
    } else {
        None
    }
}

fn sha256_of(data: &[u8]) -> String {
    let mut hasher = quench_crypto::hash::Hasher::new(quench_crypto::hash::Algorithm::Sha256);
    hasher.update(data);
    let digest = hasher.finish();
    let mut cksum = String::with_capacity(digest.len() * 2);
    for byte in digest {
        write!(&mut cksum, "{byte:02x}").unwrap();
    }
    cksum
}

/// The index file with one more line.
async fn appended(index_path: &std::path::Path, line: &str) -> std::io::Result<Vec<u8>> {
    let mut content = match tokio::fs::read(index_path).await {
        Ok(content) => content,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    if content.last().is_some_and(|&b| b != b'\n') {
        content.push(b'\n');
    }
    content.extend_from_slice(line.as_bytes());
    Ok(content)
}

fn storage_error(what: &str, e: &std::io::Error) -> Response {
    quench_log::error!("Crate publish: {what}: {e}");
    error_response(StatusCode::INTERNAL_SERVER_ERROR, what)
}

/// Puts a checked upload into the registry. The crate's lock is held throughout, so the name, version and ownership
/// checks still hold when the files are written.
async fn store(meta: PublishMetadata, data: &[u8], caller: Caller) -> Result<(), Response> {
    let name = meta.name.clone();
    let (Some(crate_path), Some(index_path)) =
        (crate_file_path(&name, &meta.vers), index_file_path(&name))
    else {
        return Err(error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid crate name or version",
        ));
    };

    let _guard = lock_crate(&name).await;

    let existing = existing_name(&name);
    if let Some(other) = existing.as_deref().filter(|other| *other != name) {
        return Err(error_response(
            StatusCode::CONFLICT,
            &format!("the name is taken: a crate called {other} already exists"),
        ));
    }
    let owners = load_owners(&name)
        .await
        .map_err(|e| storage_error("failed to read the crate's owners", &e))?;
    if existing.is_some() && !caller.may_change_versions(&owners) {
        return Err(error_response(
            StatusCode::FORBIDDEN,
            "only an owner of this crate or an admin may publish it",
        ));
    }
    if tokio::fs::metadata(&crate_path).await.is_ok() {
        return Err(error_response(
            StatusCode::CONFLICT,
            "this version has already been published",
        ));
    }

    // The publisher of a new crate is its first owner.
    if existing.is_none()
        && let Caller::Known(claims) = &caller
    {
        let owner = Owner {
            id: 1,
            login: claims.sub.clone(),
            name: None,
        };
        save_owners(&name, &[owner])
            .await
            .map_err(|e| storage_error("failed to record the crate's owner", &e))?;
    }

    let record = IndexRecord::new(meta, sha256_of(data));
    let line = format!("{}\n", quench_serde::json::to_string(&record));

    write_atomic(&crate_path, data)
        .await
        .map_err(|e| storage_error("failed to write the crate file", &e))?;

    let indexed = match appended(&index_path, &line).await {
        Ok(content) => write_atomic(&index_path, &content).await,
        Err(e) => Err(e),
    };
    if let Err(e) = indexed {
        // Without its index line the version does not exist: take the file back so it can be published again.
        let _ = tokio::fs::remove_file(&crate_path).await;
        return Err(storage_error("failed to write the index entry", &e));
    }
    Ok(())
}

#[put("/api/v1/crates/new")]
#[quench_log::instrument(skip(body))]
pub async fn handle(
    AuthorizationHeader(authorization): AuthorizationHeader,
    caller: Caller,
    RawBody(body): RawBody,
) -> Response {
    let mut body = body.into_body();

    if authorization.is_none() {
        while body.next().await.is_some() {}
        return error_response(StatusCode::UNAUTHORIZED, "missing authorization token");
    }

    let mut buffer = Vec::new();
    if let Err(response) = fill(&mut body, &mut buffer, 4, "payload too short").await {
        return response;
    }

    let json_len = u32::from_le_bytes(buffer[..4].try_into().unwrap()) as usize;
    if json_len > MAX_METADATA_BYTES {
        return error_response(StatusCode::PAYLOAD_TOO_LARGE, "the metadata is too large");
    }
    if let Err(response) = fill(
        &mut body,
        &mut buffer,
        4 + json_len + 4,
        "payload truncated (metadata)",
    )
    .await
    {
        return response;
    }

    let json_bytes = &buffer[4..4 + json_len];
    let meta: PublishMetadata = match quench_serde::json::from_slice(json_bytes) {
        Ok(m) => m,
        Err(e) => {
            return error_response(
                StatusCode::BAD_REQUEST,
                &format!("invalid metadata JSON: {e}"),
            );
        }
    };

    let crate_len_offset = 4 + json_len;
    let crate_len = u32::from_le_bytes(
        buffer[crate_len_offset..crate_len_offset + 4]
            .try_into()
            .unwrap(),
    ) as usize;

    // `index` is the registry's own directory beside the crates.
    if !validate_crate_name(&meta.name) || meta.name.eq_ignore_ascii_case("index") {
        return error_response(StatusCode::UNPROCESSABLE_ENTITY, "invalid crate name");
    }
    if !validate_version(&meta.vers) {
        return error_response(StatusCode::UNPROCESSABLE_ENTITY, "invalid version string");
    }
    if let Some(problem) = oversized(&meta) {
        return error_response(StatusCode::UNPROCESSABLE_ENTITY, problem);
    }
    if crate_len > max_crate_bytes() {
        return error_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            &format!("the crate file is larger than {} bytes", max_crate_bytes()),
        );
    }

    let start = crate_len_offset + 4;
    if let Err(response) = fill(
        &mut body,
        &mut buffer,
        start + crate_len,
        "payload truncated (crate tarball)",
    )
    .await
    {
        return response;
    }
    let data = &buffer[start..start + crate_len];
    if let Err(problem) = package::verify(data, &meta.name, &meta.vers) {
        return error_response(StatusCode::UNPROCESSABLE_ENTITY, &problem);
    }

    if let Err(response) = store(meta, data, caller).await {
        return response;
    }

    Response::json(
        StatusCode::OK,
        &PublishResponse {
            warnings: PublishWarnings {
                invalid_categories: vec![],
                invalid_badges: vec![],
                other: vec![],
            },
        },
    )
    .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

fn error_response(status: StatusCode, detail: &str) -> Response {
    quench_log::warn!("Crate publish error ({}): {}", status, detail);
    Response::json(
        status,
        &quench_serde::json!({ "errors": [{ "detail": detail }] }),
    )
    .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

pub fn register_routes() {
    let _ = handle as fn(_, _, _) -> _;
}
