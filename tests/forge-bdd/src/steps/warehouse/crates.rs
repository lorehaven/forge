use crate::world::ForgeWorld;
use quench_core::time::Time;
use quench_test_bdd::{given, when};

/// A `.crate` the registry accepts: a gzipped tar holding the manifest of that name and version.
#[must_use]
pub fn crate_file(name: &str, version: &str) -> Vec<u8> {
    let manifest = format!("[package]\nname = \"{name}\"\nversion = \"{version}\"\n");
    let mut tar = quench_archive::tar::Builder::default();
    tar.append_file(&format!("{name}-{version}/Cargo.toml"), manifest.as_bytes())
        .expect("a short path fits a tar header");
    quench_archive::gzip::compress(&tar.finish())
}

#[given(expr = "a crate {string} version {string} is published")]
#[when(expr = "a crate {string} version {string} is published")]
async fn publish_crate(world: &mut ForgeWorld, name: String, version: String) {
    let unique_name = if name.contains("test-crate")
        || name.contains("test-owners")
        || name.contains("test-index")
    {
        let suffix = Time::now().timestamp_millis();
        let n = format!("{name}-{suffix}");
        // crate names must be <= 64 chars
        if n.len() > 64 {
            format!("{}-{}", &name[..name.len().min(50)], suffix)
        } else {
            n
        }
    } else {
        name.clone()
    };

    world.current_crate_name = Some(unique_name.clone());
    world.current_crate_version = Some(version.clone());

    let url = format!("{}/api/v1/crates/new", world.warehouse_url);
    let mut rb = world.client.put(&url);
    if let Some(token) = &world.token {
        rb = rb.bearer_auth(token);
    }

    let metadata = quench_serde::json!({
        "name": unique_name,
        "vers": version,
        "deps": [],
        "features": {},
        "authors": ["test"],
        "description": "test crate"
    });

    let metadata_str = quench_serde::json::to_string(&metadata);
    let metadata_len = u32::try_from(metadata_str.len()).expect("payload length fits in u32");

    let crate_data = crate_file(&unique_name, &version);
    let crate_len = u32::try_from(crate_data.len()).expect("payload length fits in u32");

    let mut body = Vec::new();
    body.extend_from_slice(&metadata_len.to_le_bytes());
    body.extend_from_slice(metadata_str.as_bytes());
    body.extend_from_slice(&crate_len.to_le_bytes());
    body.extend_from_slice(&crate_data);

    let res = rb
        .body(body)
        .send()
        .await
        .expect("Failed to send publish request");
    world.last_response_headers = res.headers().clone();
    world.record_response(res).await;
}

fn resolve_crate_path(world: &ForgeWorld, path: String) -> String {
    let mut resolved_path = path;
    if let Some(name) = &world.current_crate_name {
        resolved_path = resolved_path.replace("test-crate-random-unique-xyz-789", name);
        resolved_path = resolved_path.replace("test-owners-crate", name);
        resolved_path = resolved_path.replace("test-index-crate", name);
        resolved_path = resolved_path.replace("test-crate-index-123", name);
    }

    if resolved_path.starts_with("/api/v1/crates") || resolved_path.starts_with("/index") {
        format!("{}{}", world.warehouse_url, resolved_path)
    } else {
        format!("{}{}", world.warehouse_base_url, resolved_path)
    }
}

#[when(expr = "DELETE request is sent to {string} with token for crates")]
async fn send_delete_request_with_token(world: &mut ForgeWorld, path: String) {
    let url = resolve_crate_path(world, path);

    let mut rb = world.client.delete(&url);
    if let Some(token) = &world.token {
        rb = rb.bearer_auth(token);
    }
    let res = rb.send().await.expect("Failed to send DELETE request");
    world.last_response_headers = res.headers().clone();
    world.record_response(res).await;
}

#[when(expr = "PUT request is sent to {string} with token for crates")]
async fn send_put_request_with_token(world: &mut ForgeWorld, path: String) {
    let url = resolve_crate_path(world, path);

    let mut rb = world.client.put(&url);
    if let Some(token) = &world.token {
        rb = rb.bearer_auth(token);
    }
    let res = rb.send().await.expect("Failed to send PUT request");
    world.last_response_headers = res.headers().clone();
    world.record_response(res).await;
}

#[when(expr = "PUT request is sent to {string} with token and body:")]
async fn send_put_request_with_token_and_body(
    world: &mut ForgeWorld,
    path: String,
    step: &quench_test_bdd::Step,
) {
    let body = step.docstring().expect("Step must have a docstring");
    let url = resolve_crate_path(world, path);

    let mut rb = world.client.put(&url);
    if let Some(token) = &world.token {
        rb = rb.bearer_auth(token);
    }
    let res = rb
        .header("Content-Type", "application/json")
        .body(body.clone())
        .send()
        .await
        .expect("Failed to send PUT request");
    world.last_response_headers = res.headers().clone();
    world.record_response(res).await;
}

#[when(expr = "DELETE request is sent to {string} with token and body:")]
async fn send_delete_request_with_token_and_body(
    world: &mut ForgeWorld,
    path: String,
    step: &quench_test_bdd::Step,
) {
    let body = step.docstring().expect("Step must have a docstring");
    let url = resolve_crate_path(world, path);

    let mut rb = world.client.delete(&url);
    if let Some(token) = &world.token {
        rb = rb.bearer_auth(token);
    }
    let res = rb
        .header("Content-Type", "application/json")
        .body(body.clone())
        .send()
        .await
        .expect("Failed to send DELETE request");
    world.last_response_headers = res.headers().clone();
    world.record_response(res).await;
}

#[when(expr = "a crate {string} version {string} is published without token")]
async fn publish_crate_no_token(world: &mut ForgeWorld, name: String, version: String) {
    let url = format!("{}/api/v1/crates/new", world.warehouse_url);
    let rb = world.client.put(&url); // No token

    let metadata = quench_serde::json!({
        "name": name,
        "vers": version,
        "deps": [],
        "features": {},
        "authors": ["test"],
        "description": "test crate"
    });

    let metadata_str = quench_serde::json::to_string(&metadata);
    let metadata_len = u32::try_from(metadata_str.len()).expect("payload length fits in u32");

    let crate_data = b"mock crate content";
    let crate_len = u32::try_from(crate_data.len()).expect("payload length fits in u32");

    let mut body = Vec::new();
    body.extend_from_slice(&metadata_len.to_le_bytes());
    body.extend_from_slice(metadata_str.as_bytes());
    body.extend_from_slice(&crate_len.to_le_bytes());
    body.extend_from_slice(crate_data);

    let res = rb
        .body(body)
        .send()
        .await
        .expect("Failed to send publish request");
    world.last_response_headers = res.headers().clone();
    world.record_response(res).await;
}

#[when("a crate is published with invalid metadata:")]
async fn publish_crate_invalid_metadata(world: &mut ForgeWorld, step: &quench_test_bdd::Step) {
    let metadata_str = step.docstring().expect("Step must have a docstring");
    let url = format!("{}/api/v1/crates/new", world.warehouse_url);
    let mut rb = world.client.put(&url);
    if let Some(token) = &world.token {
        rb = rb.bearer_auth(token);
    }

    let metadata_len = u32::try_from(metadata_str.len()).expect("payload length fits in u32");

    let crate_data = b"mock crate content";
    let crate_len = u32::try_from(crate_data.len()).expect("payload length fits in u32");

    let mut body = Vec::new();
    body.extend_from_slice(&metadata_len.to_le_bytes());
    body.extend_from_slice(metadata_str.as_bytes());
    body.extend_from_slice(&crate_len.to_le_bytes());
    body.extend_from_slice(crate_data);

    let res = rb
        .body(body)
        .send()
        .await
        .expect("Failed to send publish request");
    world.last_response_headers = res.headers().clone();
    world.record_response(res).await;
}
