//! Publishing, yanking and owning crates: what an upload must be, which names collide, and who may change what.
#![allow(
    clippy::significant_drop_tightening,
    reason = "the storage root guard is held for the whole test on purpose"
)]

use crate::support;
use quench_auth::domain::jwt::{Claims, JwtConfig};
use quench_core::bytes::Bytes;
use quench_db::InMemoryDb;
use quench_db::prelude::Db;
use quench_http::endpoint::Endpoint;
use quench_http::http::{HeaderMap, Method, StatusCode, Uri};
use quench_http::request::Request;
use quench_serde::{Value, json};
use std::sync::Arc;
use support::WithCratesStorageRoot as WithStorageRoot;
use warehouse_service::domain::crate_index::list_versions;

type App = (Arc<dyn Endpoint>, Arc<quench_http::di::Container>);

async fn app() -> App {
    warehouse_service::routers::crates::register_routes();
    warehouse_service::routers::ui::register_routes();
    let mut config = JwtConfig::for_tests();
    config.auth_enabled = true;
    let container = support::container_builder()
        .provide(config)
        .provide(Db::InMemory(InMemoryDb::new()))
        .build()
        .await
        .unwrap();
    support::app(container)
}

/// The claims the auth middleware would have accepted for `user`.
fn claims(user: &str, scope: &str) -> Claims {
    Claims::for_audiences(
        user.to_string(),
        vec!["warehouse".to_string()],
        scope.to_string(),
        None,
        3600,
    )
}

fn writer(user: &str) -> Claims {
    claims(user, "warehouse:write")
}

async fn send(
    app: &App,
    method: Method,
    path: &str,
    body: Vec<u8>,
    who: Claims,
) -> (StatusCode, Value) {
    let mut headers = HeaderMap::new();
    headers.insert("authorization", "Bearer token".parse().unwrap());
    headers.insert("content-type", "application/json".parse().unwrap());
    let mut req = Request::new(
        method,
        path.parse::<Uri>().unwrap(),
        headers,
        quench_http::body::InboundBody::from_bytes(Bytes::from(body)),
        app.1.clone(),
    );
    req.extensions_mut().insert(who);
    let resp = app.0.call(req).await;
    let status = resp.status();
    let text = support::body_text(resp).await;
    (status, json::from_str(&text).unwrap_or(Value::Null))
}

/// A `.crate` with the given files under `<name>-<vers>/`, or at the paths given when they start with `/`.
fn archive(name: &str, vers: &str, files: &[(&str, &str)]) -> Vec<u8> {
    let mut tar = quench_archive::tar::Builder::default();
    for (path, content) in files {
        let path = path.strip_prefix('/').map_or_else(
            || format!("{name}-{vers}/{path}"),
            std::string::ToString::to_string,
        );
        tar.append_file(&path, content.as_bytes()).unwrap();
    }
    quench_archive::gzip::compress(&tar.finish())
}

fn manifest(name: &str, vers: &str) -> String {
    format!("[package]\nname = \"{name}\"\nversion = \"{vers}\"\n\n[dependencies]\n")
}

fn crate_of(name: &str, vers: &str) -> Vec<u8> {
    archive(name, vers, &[("Cargo.toml", &manifest(name, vers))])
}

fn upload(metadata: &Value, data: &[u8]) -> Vec<u8> {
    let metadata = json::to_string(metadata);
    let mut body = Vec::new();
    body.extend_from_slice(&u32::try_from(metadata.len()).unwrap().to_le_bytes());
    body.extend_from_slice(metadata.as_bytes());
    body.extend_from_slice(&u32::try_from(data.len()).unwrap().to_le_bytes());
    body.extend_from_slice(data);
    body
}

fn metadata(name: &str, vers: &str) -> Value {
    json!({"name": name, "vers": vers, "deps": [], "features": {}})
}

async fn publish_as(app: &App, name: &str, vers: &str, who: Claims) -> (StatusCode, Value) {
    let body = upload(&metadata(name, vers), &crate_of(name, vers));
    send(app, Method::PUT, "/api/v1/crates/new", body, who).await
}

async fn owners(app: &App, name: &str) -> Vec<String> {
    let path = format!("/api/v1/crates/{name}/owners");
    let (status, body) = send(app, Method::GET, &path, Vec::new(), writer("anyone")).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    body["users"]
        .as_array()
        .unwrap()
        .iter()
        .map(|user| user["login"].as_str().unwrap().to_string())
        .collect()
}

async fn edit_owners(app: &App, method: Method, name: &str, user: &str, who: Claims) -> StatusCode {
    let path = format!("/api/v1/crates/{name}/owners");
    let body = json::to_vec(&json!({ "users": [user] }));
    send(app, method, &path, body, who).await.0
}

async fn yank(app: &App, name: &str, vers: &str, who: Claims) -> StatusCode {
    let path = format!("/api/v1/crates/{name}/{vers}/yank");
    send(app, Method::DELETE, &path, Vec::new(), who).await.0
}

// ── What an upload must be ───────────────────────────────────────────────────

#[quench_test::test]
async fn a_well_formed_crate_is_stored_and_indexed() {
    let storage = WithStorageRoot::new();
    let app = app().await;
    let (status, body) = publish_as(&app, "my-crate", "1.0.0", writer("ann")).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let versions = list_versions("my-crate");
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].cksum.len(), 64);
    assert_eq!(
        std::fs::read(
            storage
                .dir
                .path()
                .join("my-crate/1.0.0/my-crate-1.0.0.crate")
        )
        .unwrap(),
        crate_of("my-crate", "1.0.0")
    );
}

#[quench_test::test]
async fn an_upload_that_is_not_the_crate_it_claims_to_be_is_refused() {
    let storage = WithStorageRoot::new();
    let app = app().await;
    let good = manifest("foo", "1.0.0");
    let bad = [
        ("not an archive", b"mock crate content".to_vec()),
        (
            "no manifest",
            archive("foo", "1.0.0", &[("src/lib.rs", "")]),
        ),
        (
            "another crate's manifest",
            archive("foo", "1.0.0", &[("Cargo.toml", &manifest("bar", "1.0.0"))]),
        ),
        (
            "another version's manifest",
            archive("foo", "1.0.0", &[("Cargo.toml", &manifest("foo", "2.0.0"))]),
        ),
        (
            "a file outside the crate's directory",
            archive("foo", "1.0.0", &[("Cargo.toml", &good), ("/elsewhere", "")]),
        ),
    ];
    for (what, data) in bad {
        let body = upload(&metadata("foo", "1.0.0"), &data);
        let (status, _) = send(&app, Method::PUT, "/api/v1/crates/new", body, writer("ann")).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{what}");
    }
    assert!(!storage.dir.path().join("foo").exists(), "nothing was kept");
    assert!(list_versions("foo").is_empty());
}

#[quench_test::test]
async fn sizes_and_lists_are_bounded() {
    let _storage = WithStorageRoot::new();
    let app = app().await;

    // The declared length alone is enough to refuse: the tarball is never read.
    let mut body = upload(&metadata("big", "1.0.0"), &[]);
    let at = body.len() - 4;
    body[at..].copy_from_slice(&u32::MAX.to_le_bytes());
    let (status, _) = send(&app, Method::PUT, "/api/v1/crates/new", body, writer("ann")).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);

    let body = u32::MAX.to_le_bytes().to_vec();
    let (status, _) = send(&app, Method::PUT, "/api/v1/crates/new", body, writer("ann")).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);

    let features: std::collections::HashMap<String, Vec<String>> =
        (0..301).map(|i| (format!("f{i}"), Vec::new())).collect();
    let mut meta = metadata("wide", "1.0.0");
    meta["features"] = quench_serde::to_value(&features);
    let body = upload(&meta, &crate_of("wide", "1.0.0"));
    let (status, _) = send(&app, Method::PUT, "/api/v1/crates/new", body, writer("ann")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

// ── Names ────────────────────────────────────────────────────────────────────

#[quench_test::test]
async fn a_name_differing_only_in_case_or_dashes_cannot_shadow_a_crate() {
    let _storage = WithStorageRoot::new();
    let app = app().await;
    assert_eq!(
        publish_as(&app, "my-crate", "1.0.0", writer("ann")).await.0,
        StatusCode::OK
    );

    for name in ["my_crate", "My-Crate", "MY_CRATE"] {
        let (status, body) = publish_as(&app, name, "2.0.0", writer("ann")).await;
        assert_eq!(status, StatusCode::CONFLICT, "{name}");
        assert!(
            body["errors"][0]["detail"]
                .as_str()
                .unwrap()
                .contains("my-crate")
        );
    }
    let (status, _) = publish_as(&app, "index", "1.0.0", writer("ann")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    // Owners are found under either spelling.
    assert_eq!(owners(&app, "my_crate").await, ["ann"]);
}

// ── Owners ───────────────────────────────────────────────────────────────────

#[quench_test::test]
async fn the_publisher_of_a_new_crate_owns_it() {
    let _storage = WithStorageRoot::new();
    let app = app().await;
    publish_as(&app, "mine", "1.0.0", writer("ann")).await;
    assert_eq!(owners(&app, "mine").await, ["ann"]);

    let (status, _) = publish_as(&app, "mine", "1.1.0", writer("bob")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        yank(&app, "mine", "1.0.0", writer("bob")).await,
        StatusCode::FORBIDDEN
    );
    let unyank = "/api/v1/crates/mine/1.0.0/unyank";
    let (status, _) = send(&app, Method::PUT, unyank, Vec::new(), writer("bob")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        edit_owners(&app, Method::PUT, "mine", "bob", writer("bob")).await,
        StatusCode::FORBIDDEN
    );
    // Owning is not enough without the write grant.
    assert_eq!(
        yank(&app, "mine", "1.0.0", claims("ann", "warehouse:read")).await,
        StatusCode::FORBIDDEN
    );

    assert_eq!(
        yank(&app, "mine", "1.0.0", writer("ann")).await,
        StatusCode::OK
    );
    assert_eq!(
        edit_owners(&app, Method::PUT, "mine", "bob", writer("ann")).await,
        StatusCode::OK
    );
    assert_eq!(
        publish_as(&app, "mine", "1.1.0", writer("bob")).await.0,
        StatusCode::OK
    );
    assert_eq!(
        owners(&app, "mine").await,
        ["ann", "bob"],
        "publishing again changes no owners"
    );
}

#[quench_test::test]
async fn an_admin_overrides_ownership_and_alone_may_leave_a_crate_without_owners() {
    let _storage = WithStorageRoot::new();
    let app = app().await;
    publish_as(&app, "mine", "1.0.0", writer("ann")).await;
    let admin = || claims("root", "admin");

    assert_eq!(
        publish_as(&app, "mine", "1.1.0", admin()).await.0,
        StatusCode::OK
    );
    assert_eq!(yank(&app, "mine", "1.0.0", admin()).await, StatusCode::OK);
    assert_eq!(
        edit_owners(&app, Method::DELETE, "mine", "ann", writer("ann")).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        edit_owners(&app, Method::DELETE, "mine", "ann", admin()).await,
        StatusCode::OK
    );
    assert!(owners(&app, "mine").await.is_empty());
}

#[quench_test::test]
async fn a_crate_from_before_owners_stays_open_to_writers_but_cannot_be_claimed() {
    let storage = WithStorageRoot::new();
    let app = app().await;
    publish_as(&app, "old", "1.0.0", writer("ann")).await;
    std::fs::remove_file(storage.dir.path().join("old/owners.json")).unwrap();

    assert_eq!(
        publish_as(&app, "old", "1.1.0", writer("bob")).await.0,
        StatusCode::OK
    );
    assert_eq!(
        yank(&app, "old", "1.0.0", writer("cat")).await,
        StatusCode::OK
    );
    assert!(owners(&app, "old").await.is_empty());
    assert_eq!(
        edit_owners(&app, Method::PUT, "old", "bob", writer("bob")).await,
        StatusCode::FORBIDDEN
    );
}

#[quench_test::test]
async fn an_unreadable_owners_file_is_not_taken_for_no_owners() {
    let storage = WithStorageRoot::new();
    let app = app().await;
    publish_as(&app, "mine", "1.0.0", writer("ann")).await;
    std::fs::write(storage.dir.path().join("mine/owners.json"), b"{").unwrap();

    let (status, _) = publish_as(&app, "mine", "1.1.0", writer("bob")).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        yank(&app, "mine", "1.0.0", writer("bob")).await,
        StatusCode::INTERNAL_SERVER_ERROR
    );
}

#[quench_test::test]
async fn the_management_ui_holds_to_the_same_rules() {
    let _storage = WithStorageRoot::new();
    let app = app().await;
    publish_as(&app, "mine", "1.0.0", writer("ann")).await;
    let target = json::to_vec(&json!({"name": "mine", "version": "1.0.0"}));

    for path in ["/ui/api/crates/yank", "/ui/api/crates/unyank"] {
        for who in [claims("ann", "warehouse:read"), writer("bob")] {
            let (status, body) = send(&app, Method::POST, path, target.clone(), who).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
            assert_eq!(body["error"], "api_error_forbidden");
        }
    }
    let image = json::to_vec(&json!({"repository": "app", "digest": "sha256:0"}));
    let (status, _) = send(
        &app,
        Method::POST,
        "/ui/api/docker/delete-image",
        image,
        claims("ann", "warehouse:read"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!list_versions("mine")[0].yanked);

    let (status, _) = send(
        &app,
        Method::POST,
        "/ui/api/crates/yank",
        target,
        writer("ann"),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(list_versions("mine")[0].yanked);
}

// ── At the same time ─────────────────────────────────────────────────────────

#[quench_test::test]
async fn a_yank_does_not_lose_a_publish_running_beside_it() {
    let _storage = WithStorageRoot::new();
    let app = app().await;
    publish_as(&app, "busy", "1.0.0", writer("ann")).await;

    for minor in 1..20 {
        let vers = format!("1.{minor}.0");
        let (published, yanked) = tokio::join!(
            publish_as(&app, "busy", &vers, writer("ann")),
            yank(&app, "busy", "1.0.0", writer("ann")),
        );
        assert_eq!((published.0, yanked), (StatusCode::OK, StatusCode::OK));
    }
    assert_eq!(list_versions("busy").len(), 20);
    assert!(list_versions("busy")[0].yanked);
}

// ── Metadata ─────────────────────────────────────────────────────────────────

async fn metadata_of(app: &App, name: &str) -> (StatusCode, Value) {
    let path = format!("/api/v1/crates/{name}");
    send(app, Method::GET, &path, Vec::new(), writer("anyone")).await
}

#[quench_test::test]
async fn metadata_lists_the_versions_newest_first_and_skips_yanked_ones_for_the_max() {
    let _storage = WithStorageRoot::new();
    let app = app().await;
    for vers in ["1.2.0", "1.10.0", "2.0.0"] {
        publish_as(&app, "my-crate", vers, writer("ann")).await;
    }
    yank(&app, "my-crate", "2.0.0", writer("ann")).await;

    // Found under either spelling, and named as it was published.
    let (status, body) = metadata_of(&app, "My_Crate").await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(body["crate"]["name"].as_str(), Some("my-crate"));
    assert_eq!(body["crate"]["max_version"].as_str(), Some("1.10.0"));
    let versions = body["versions"].as_array().unwrap();
    let nums: Vec<&str> = versions.iter().filter_map(|v| v["num"].as_str()).collect();
    assert_eq!(nums, ["2.0.0", "1.10.0", "1.2.0"]);
    assert_eq!(versions[0]["yanked"].as_bool(), Some(true));
    assert_eq!(
        versions[0]["checksum"].as_str(),
        Some(list_versions("my-crate")[2].cksum.as_str())
    );
    assert_eq!(
        versions[0]["crate_size"].as_u64(),
        Some(crate_of("my-crate", "2.0.0").len() as u64)
    );
}

#[quench_test::test]
async fn metadata_of_a_crate_that_was_never_published_is_not_found() {
    let _storage = WithStorageRoot::new();
    let app = app().await;
    for name in ["nothing-here", "..", "index"] {
        assert_eq!(
            metadata_of(&app, name).await.0,
            StatusCode::NOT_FOUND,
            "{name}"
        );
    }
}
