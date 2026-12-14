use crate::domain::docker_error;
use crate::routers::admin::docker::gc::mark_manifest_references;
use crate::routers::docker::access::Token;
use crate::routers::docker::{
    blob_path, holdings, manifest_path, repository_path, validate_digest, validate_tag_reference,
};
use crate::utils::sha256::sha256_hex;
use quench_core::async_trait;
use quench_http::prelude::{
    Bytes, FromRequest, HttpError, Path, Request, Response, http::StatusCode, put,
};
use quench_serde::Value;
use quench_starter::http::domain::error;
use std::collections::{HashSet, VecDeque};

pub const DOCKER_MANIFEST_V2: &str = "application/vnd.docker.distribution.manifest.v2+json";
pub const DOCKER_MANIFEST_LIST_V2: &str =
    "application/vnd.docker.distribution.manifest.list.v2+json";
pub const OCI_IMAGE_MANIFEST_V1: &str = "application/vnd.oci.image.manifest.v1+json";
pub const OCI_IMAGE_INDEX_V1: &str = "application/vnd.oci.image.index.v1+json";

/// The `Content-Type` header, read via a local extractor (quench-http has none built in).
#[derive(Debug)]
pub struct ContentTypeHeader(Option<String>);

#[async_trait]
impl FromRequest for ContentTypeHeader {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        Ok(Self(req.header("content-type").map(str::to_string)))
    }
}

#[put("/v2/{name:.+}/manifests/{reference}")]
pub async fn handle(
    Path((name, reference)): Path<(String, String)>,
    ContentTypeHeader(content_type_raw): ContentTypeHeader,
    token: Token,
    Bytes(body): Bytes,
) -> Response {
    let content_type = content_type_raw.as_deref().and_then(normalize_media_type);

    if let Some(ct) = content_type
        && !is_supported_manifest_media_type(ct)
    {
        return error::response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            error::UNSUPPORTED,
            "manifest media type unsupported",
        );
    }

    // Before anything looks the content up, so that a refusal says nothing about what the registry has.
    // Naming content is how a manifest makes a repository hold it, so it may only name what the repository holds.
    if token.held_only(&name, "push") && !names_only_held(&name, &body).await {
        return error::response(
            StatusCode::BAD_REQUEST,
            docker_error::MANIFEST_BLOB_UNKNOWN,
            "manifest references content this repository does not have",
        );
    }

    let body = match normalize_manifest_body(&body).await {
        Ok(body) => body,
        Err(message) => {
            return error::response(StatusCode::BAD_REQUEST, error::UNSUPPORTED, message);
        }
    };

    // Compute manifest digest
    let digest = format!("sha256:{}", sha256_hex(&body));

    let Some(repo_path) = repository_path(&name) else {
        return error::response(
            StatusCode::BAD_REQUEST,
            docker_error::NAME_UNKNOWN,
            "invalid repository name",
        );
    };

    if tokio::fs::create_dir_all(&repo_path).await.is_err() {
        return error::response(
            StatusCode::INTERNAL_SERVER_ERROR,
            error::UNSUPPORTED,
            "internal server error",
        );
    }

    // Save manifest by digest
    let Some(manifest_path) = manifest_path(&digest) else {
        return error::response(
            StatusCode::INTERNAL_SERVER_ERROR,
            error::UNSUPPORTED,
            "internal server error",
        );
    };
    if let Some(parent) = manifest_path.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }

    if tokio::fs::write(&manifest_path, &body).await.is_err() {
        return error::response(
            StatusCode::INTERNAL_SERVER_ERROR,
            error::UNSUPPORTED,
            "internal server error",
        );
    }

    holdings::record(&name, &digest).await;

    // Save tag reference only when reference is a tag (not a digest).
    if !validate_digest(&reference) {
        if !validate_tag_reference(&reference) {
            return error::response(
                StatusCode::BAD_REQUEST,
                error::UNSUPPORTED,
                "invalid manifest reference",
            );
        }
        let tag_path = repo_path.join("tags").join(&reference);

        if let Some(parent) = tag_path.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }

        let _ = tokio::fs::write(&tag_path, digest.as_bytes()).await;
    }

    Response::new(StatusCode::CREATED)
        .header("location", format!("/v2/{name}/manifests/{reference}"))
        .header("docker-content-digest", digest)
}

async fn names_only_held(repository: &str, manifest: &[u8]) -> bool {
    let mut blobs = HashSet::new();
    let mut manifests = VecDeque::new();
    mark_manifest_references(manifest, &mut blobs, &mut manifests);
    for digest in blobs.iter().chain(&manifests) {
        if !holdings::holds(repository, digest).await {
            return false;
        }
    }
    true
}

/// Validates a manifest and fills in any descriptor `size` that is missing or zero.
///
/// The body is returned byte-for-byte unless a size had to be filled in: a manifest's digest is
/// the hash of its exact bytes, and clients (`docker push`, containerd) check the digest the
/// registry reports against the one they computed, so re-serializing an already complete
/// manifest breaks the push with "failed commit on ref ... got digest ..., expected ...".
pub async fn normalize_manifest_body(body: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut value: Value =
        quench_serde::json::from_slice(body).map_err(|_| "invalid manifest payload")?;

    if value.get("schemaVersion").and_then(Value::as_u64) != Some(2) {
        return Err("unsupported manifest schema");
    }

    let mut changed = false;

    if let Some(manifests) = value.get_mut("manifests").and_then(Value::as_array_mut) {
        for descriptor in manifests {
            changed |= populate_descriptor_size(descriptor, DescriptorKind::Manifest).await?;
        }
    }

    if let Some(config) = value.get_mut("config") {
        changed |= populate_descriptor_size(config, DescriptorKind::Blob).await?;
    }

    if let Some(layers) = value.get_mut("layers").and_then(Value::as_array_mut) {
        for layer in layers {
            changed |= populate_descriptor_size(layer, DescriptorKind::Blob).await?;
        }
    }

    if changed {
        Ok(quench_serde::json::to_vec(&value))
    } else {
        Ok(body.to_vec())
    }
}

#[derive(Debug)]
pub enum DescriptorKind {
    Blob,
    Manifest,
}

/// Fills in the descriptor's `size` from the stored blob or manifest when it is missing or zero.
/// Returns whether the descriptor was changed.
pub async fn populate_descriptor_size(
    descriptor: &mut Value,
    kind: DescriptorKind,
) -> Result<bool, &'static str> {
    let Some(object) = descriptor.as_object_mut() else {
        return Err("invalid manifest descriptor");
    };

    if object.get("size").and_then(Value::as_u64).unwrap_or(0) > 0 {
        return Ok(false);
    }

    let digest = object
        .get("digest")
        .and_then(Value::as_str)
        .ok_or("manifest descriptor is missing digest")?;

    if !validate_digest(digest) {
        return Err("manifest descriptor has invalid digest");
    }

    let path = match kind {
        DescriptorKind::Blob => blob_path(digest),
        DescriptorKind::Manifest => manifest_path(digest),
    }
    .ok_or("manifest descriptor has invalid digest")?;

    let metadata = tokio::fs::metadata(path)
        .await
        .map_err(|_| "manifest references missing content")?;

    object.insert("size".to_string(), Value::UInt(metadata.len()));
    Ok(true)
}

#[must_use]
pub fn normalize_media_type(raw: &str) -> Option<&str> {
    let value = raw.split(';').next()?.trim();
    if value.is_empty() { None } else { Some(value) }
}

#[must_use]
pub fn is_supported_manifest_media_type(media_type: &str) -> bool {
    matches!(
        media_type,
        DOCKER_MANIFEST_V2 | DOCKER_MANIFEST_LIST_V2 | OCI_IMAGE_MANIFEST_V1 | OCI_IMAGE_INDEX_V1
    )
}

pub fn register_routes() {
    let _ = handle as fn(_, _, _, _) -> _;
}
