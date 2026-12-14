//! The audit log: what gets recorded, how a change of access reads, and who may read it.

use gatehouse_core::AuditLog;
use gatehouse_service::PublicBase;
use gatehouse_service::audit::{self, changes};
use gatehouse_service::catalog::PermissionCatalog;
use gatehouse_service::email::{LoggingSender, Sender};
use gatehouse_service::test_support::auth_disabled_guard;
use gatehouse_service::tokens::VerificationTokens;
use quench_auth::domain::auth::{Permissions, Role, User, UserDb};
use quench_auth::domain::jwt::{Claims, JwtConfig};
use quench_auth::domain::session::SessionDb;
use quench_core::bytes::Bytes;
use quench_db::prelude::Db;
use quench_http::di::ContainerBuilder;
use quench_http::endpoint::Endpoint;
use quench_http::http::{HeaderMap, Method, StatusCode, Uri};
use quench_http::request::Request;
use std::sync::Arc;

fn user(role: Role, grants: &[&str]) -> User {
    let mut permissions = Permissions::new();
    for grant in grants {
        let (service, action) = grant.split_once(':').expect("service:action");
        permissions
            .entry(service.to_string())
            .or_default()
            .insert(action.to_string());
    }
    User::new(
        "ola".to_string(),
        "hash".to_string(),
        vec![role],
        permissions,
        None,
    )
    .expect("user")
}

#[quench_test::test]
fn a_change_says_what_was_granted_and_what_was_revoked() {
    let before = user(Role::User, &["sage:read", "warehouse:read"]);
    let after = user(Role::Admin, &["sage:read", "warehouse:write"]);
    assert_eq!(
        changes(Some(&before), &after),
        "roles: user -> admin; granted warehouse:write; revoked warehouse:read"
    );
    assert_eq!(
        changes(None, &before),
        "roles: user; granted sage:read, warehouse:read"
    );
    assert_eq!(changes(Some(&before), &before), "");
}

#[quench_test::test]
async fn entries_come_back_newest_first_and_narrow_to_a_name() {
    let db = Db::connect("").await.expect("in-memory db");
    audit::record(&db, "root", "user-create", "ola", "").await;
    audit::record(&db, "ola", "user-unlock", "ben", "").await;
    audit::record(&db, "root", "signing-keys-rotate", "", "").await;

    let all = audit::recent(&db, None).await.unwrap();
    assert_eq!(all.len(), 3);
    assert!(all.windows(2).all(|pair| pair[0].at >= pair[1].at));
    let ola = audit::recent(&db, Some("ola")).await.unwrap();
    assert_eq!(ola.len(), 2, "what ola did and what was done to ola");
    assert!(audit::recent(&db, Some("nobody")).await.unwrap().is_empty());
}

/// The smallest catalog that loads: these changes grant nothing.
fn catalog() -> PermissionCatalog {
    let path = std::env::temp_dir().join(format!(
        "audit-test-{}.toml",
        quench_core::uuid::Uuid::new_v4()
    ));
    std::fs::write(&path, "[services.gatehouse]\nactions = [\"read-users\"]\n").unwrap();
    let catalog = PermissionCatalog::load_from(&path.to_string_lossy()).unwrap();
    let _ = std::fs::remove_file(&path);
    catalog
}

async fn app(db: Db, config: JwtConfig) -> (Arc<dyn Endpoint>, Arc<quench_http::di::Container>) {
    gatehouse_service::api::users::register_routes();
    gatehouse_service::api::audit::register_routes();
    let mailer: Arc<dyn Sender> = Arc::new(LoggingSender);
    let container = ContainerBuilder::new()
        .provide(config)
        .provide(db.clone())
        .provide(catalog())
        .provide(mailer)
        .provide(PublicBase::resolve("https://mail.example.test", ""))
        .provide_arc(Arc::new(VerificationTokens::in_memory()))
        .provide_arc(SessionDb::init(quench_cache::CacheStore::in_memory()))
        .provide_arc(UserDb::init(db).await)
        .build()
        .await
        .unwrap();
    (
        quench_starter::http::discover_and_mount("/"),
        Arc::new(container),
    )
}

fn request(
    method: Method,
    path: &str,
    body: &str,
    token: Option<&str>,
    container: &Arc<quench_http::di::Container>,
) -> Request {
    let mut headers = HeaderMap::new();
    headers.insert("content-type", "application/json".parse().unwrap());
    if let Some(token) = token {
        headers.insert("authorization", format!("Bearer {token}").parse().unwrap());
    }
    Request::new(
        method,
        path.parse::<Uri>().unwrap(),
        headers,
        quench_http::body::InboundBody::from_bytes(Bytes::from(body.to_string())),
        container.clone(),
    )
}

#[quench_test::test]
async fn what_an_administrator_does_through_the_api_is_recorded() {
    let _guard = auth_disabled_guard().await;
    let db = Db::connect("").await.expect("in-memory db");
    // Another administrator, so the one made below may be deleted again.
    let (app, container) = app(db.clone(), JwtConfig::for_tests()).await;
    let response = app
        .call(request(
            Method::POST,
            "/api/v1/users",
            r#"{"username":"root","password":"correct-horse-battery","roles":["admin"]}"#,
            None,
            &container,
        ))
        .await;
    assert!(response.status().is_success(), "{}", response.status());
    for (method, path, body) in [
        (
            Method::POST,
            "/api/v1/users",
            r#"{"username":"ola","password":"correct-horse-battery"}"#,
        ),
        (
            Method::PATCH,
            "/api/v1/users/ola",
            r#"{"password":"staple-correct-horse","roles":["admin"]}"#,
        ),
        (Method::DELETE, "/api/v1/users/ola", ""),
    ] {
        let response = app
            .call(request(method, path, body, None, &container))
            .await;
        assert!(
            response.status().is_success(),
            "{path}: {}",
            response.status()
        );
    }

    let response = app
        .call(request(
            Method::GET,
            "/api/v1/audit?name=ola",
            "",
            None,
            &container,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response
        .into_inner()
        .body
        .collect_limited(usize::MAX)
        .await
        .expect("body");
    let log: AuditLog = quench_serde::json::from_slice(&bytes).unwrap();
    let actions: Vec<&str> = log
        .entries
        .iter()
        .map(|entry| entry.action.as_str())
        .collect();
    assert_eq!(actions, ["user-delete", "user-update", "user-create"]);
    assert_eq!(log.entries[1].detail, "password set; roles: user -> admin");
    assert!(log.entries.iter().all(|entry| entry.actor == "anonymous"));
    assert!(
        !format!("{log:?}").contains("staple"),
        "no password in the log"
    );
}

#[quench_test::test]
async fn only_a_literal_administrator_reads_the_log() {
    let _env = gatehouse_service::test_support::service_auth_env_lock()
        .lock()
        .await;
    let db = Db::connect("").await.expect("in-memory db");
    let mut config = JwtConfig::for_tests_with_signing();
    config.auth_enabled = true;
    let (app, container) = app(db, config.clone()).await;
    for (role, expected) in [("user", StatusCode::FORBIDDEN), ("admin", StatusCode::OK)] {
        let claims = Claims::for_audiences(
            "ola".to_string(),
            vec![config.service_name.clone()],
            role.to_string(),
            None,
            60,
        );
        let token = config.encode_claims(&claims).await.expect("token");
        let response = app
            .call(request(
                Method::GET,
                "/api/v1/audit",
                "",
                Some(&token),
                &container,
            ))
            .await;
        assert_eq!(response.status(), expected, "{role}");
    }
}
