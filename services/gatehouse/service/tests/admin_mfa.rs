//! `GATEHOUSE_REQUIRE_ADMIN_MFA` end to end. Its own test binary: the setting is an environment variable, which would
//! change what every other test that signs an administrator in sees.

// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::wildcard_imports)]

use gatehouse_service::RateLimiter;
use gatehouse_service::api::auth::{user_audiences, user_scope};
use gatehouse_service::realm;
use gatehouse_service::test_support::TEST_KEY_MATERIAL;
use quench_auth::domain::auth::{Permissions, Role, User, UserDb};
use quench_auth::domain::jwt::JwtConfig;
use quench_auth::domain::session::SessionDb;
use quench_core::bytes::Bytes;
use quench_crypto::totp::Totp;
use quench_db::prelude::Db;
use quench_http::di::ContainerBuilder;
use quench_http::endpoint::Endpoint;
use quench_http::http::{HeaderMap, Method, StatusCode, Uri};
use quench_http::request::Request;
use std::sync::Arc;

fn require_admin_mfa() {
    quench_core::env::set("GATEHOUSE_REQUIRE_ADMIN_MFA", "true");
    quench_core::env::set("GATEHOUSE_KEY_ENCRYPTION_KEY", TEST_KEY_MATERIAL);
}

fn config() -> JwtConfig {
    let mut config = JwtConfig::for_tests_with_signing();
    config.service_name = "gatehouse".to_string();
    config.audiences = vec!["gatehouse".to_string(), "warehouse".to_string()];
    config
}

fn account(roles: Vec<Role>, mfa: bool) -> User {
    let mut user = User::new(
        "ola".to_string(),
        "password".to_string(),
        roles,
        Permissions::new(),
        None,
    )
    .expect("user");
    user.mfa_enabled = mfa;
    user
}

#[quench_test::test]
fn an_administrator_without_a_second_factor_is_an_ordinary_user_to_tokens() {
    require_admin_mfa();
    let without = account(vec![Role::Admin], false);
    assert_eq!(user_scope(&without), "user");
    assert_eq!(user_audiences(&config(), &without), ["gatehouse"]);

    let with = account(vec![Role::Admin], true);
    assert_eq!(user_scope(&with), "admin");
    assert_eq!(user_audiences(&config(), &with), config().audiences);

    // A machine account cannot type a code, and is not asked to.
    assert_eq!(user_scope(&account(vec![Role::Service], false)), "service");
}

/// The answer to one sign-in: the status, and the scope of the token or the word for the refusal.
async fn sign_in(
    app: &Arc<dyn Endpoint>,
    container: &Arc<quench_http::di::Container>,
    config: &JwtConfig,
    code: Option<&str>,
) -> (StatusCode, String) {
    // An empty code is the same as none.
    let body = quench_serde::json!({ "username": "root", "password": "correct-horse-battery", "code": code.unwrap_or_default() });
    let mut headers = HeaderMap::new();
    headers.insert("content-type", "application/json".parse().unwrap());
    let request = Request::new(
        Method::POST,
        "/api/v1/auth/login".parse::<Uri>().unwrap(),
        headers,
        quench_http::body::InboundBody::from_bytes(Bytes::from(body.to_string())),
        container.clone(),
    );
    let response = app.call(request).await;
    let status = response.status();
    let bytes = response
        .into_inner()
        .body
        .collect_limited(usize::MAX)
        .await
        .expect("body");
    let answer: quench_serde::Value = quench_serde::json::from_slice(&bytes).expect("json");
    let said = match answer["access_token"].as_str() {
        Some(token) => config.decode_claims(token).await.expect("claims").scope,
        None => answer["error"].as_str().unwrap_or_default().to_string(),
    };
    (status, said)
}

#[quench_test::test]
async fn an_administrator_signs_in_enrols_and_then_needs_the_code() {
    require_admin_mfa();
    let db = Db::connect("").await.expect("in-memory db");
    let catalog = {
        let path = std::env::temp_dir().join(format!(
            "mfa-test-{}.toml",
            quench_core::uuid::Uuid::new_v4()
        ));
        std::fs::write(&path, "[services.gatehouse]\nactions = [\"read-users\"]\n").unwrap();
        let catalog =
            gatehouse_service::catalog::PermissionCatalog::load_from(&path.to_string_lossy())
                .unwrap();
        let _ = std::fs::remove_file(&path);
        catalog
    };
    realm::create(
        &db,
        &catalog,
        true,
        "root",
        "correct-horse-battery",
        vec![Role::Admin],
        Permissions::new(),
        None,
    )
    .await
    .expect("admin");

    let config = config();
    gatehouse_service::api::auth::register_routes();
    let container = Arc::new(
        ContainerBuilder::new()
            .provide(config.clone())
            .provide(db.clone())
            .provide(RateLimiter::in_memory())
            .provide_arc(SessionDb::init(quench_cache::CacheStore::in_memory()))
            .provide_arc(UserDb::init(db.clone()).await)
            .build()
            .await
            .unwrap(),
    );
    let app = quench_starter::http::discover_and_mount("/");

    // Not locked out before enrolling, but not an administrator either.
    assert_eq!(
        sign_in(&app, &container, &config, None).await,
        (StatusCode::OK, "user".to_string())
    );

    let (secret, _) = realm::begin_mfa_enrollment("root").expect("secret");
    let code = || Totp::from_base32(&secret).unwrap().code_now();
    realm::enable_mfa(&db, "root", &secret, &code())
        .await
        .expect("enrol");

    let refused = |word: &str| (StatusCode::UNAUTHORIZED, word.to_string());
    assert_eq!(
        sign_in(&app, &container, &config, None).await,
        refused("mfa_required")
    );
    assert_eq!(
        sign_in(&app, &container, &config, Some("not-a-code")).await,
        refused("invalid_code")
    );
    assert_eq!(
        sign_in(&app, &container, &config, Some(&code())).await,
        (StatusCode::OK, "admin".to_string())
    );
}

quench_test::main!();
