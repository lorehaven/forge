use crate::support;

use quench_auth::domain::auth::{Permissions, Role, User, UserDb};
use quench_auth::domain::jwt::{Claims, JwtConfig};
use quench_core::base64::STANDARD;
use quench_db::prelude::{Crud, Db};
use quench_http::http::{Method, StatusCode};
use quench_test::mock::matchers::{method, path};
use quench_test::mock::{Mock, MockServer, ResponseTemplate};
use warehouse_service::docker_token::DockerTokenConfig;
use warehouse_service::routers::docker::token::{
    granted_scope, register_routes, validate_app_token, validate_basic_encoded,
};

async fn user_db_with(username: &str, password: &str) -> std::sync::Arc<UserDb> {
    let db = Db::connect("").await.expect("in-memory database");
    let repo = db.repository::<User>();
    let user = User::new(
        username.to_string(),
        password.to_string(),
        vec![Role::User],
        Permissions::new(),
        None,
    )
    .expect("build user");
    repo.create(&user).await.expect("seed user");
    UserDb::init(db).await
}

fn config(auth_enabled: bool) -> DockerTokenConfig {
    let _guard = support::secret_env_lock()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    quench_core::env::set("DOCKER_TOKEN_SECRET", "token-handler-test-secret");
    DockerTokenConfig::init(
        "warehouse".to_string(),
        "https://warehouse.test/token".to_string(),
        auth_enabled,
    )
}

fn basic_header(username: &str, password: &str) -> String {
    format!(
        "Basic {}",
        STANDARD.encode(format!("{username}:{password}"))
    )
}

async fn app(
    config: DockerTokenConfig,
    user_db: std::sync::Arc<UserDb>,
) -> (
    std::sync::Arc<dyn quench_http::endpoint::Endpoint>,
    std::sync::Arc<quench_http::di::Container>,
) {
    register_routes();
    let container = support::container_builder()
        .provide(config)
        .provide(quench_auth::domain::jwt::JwtConfig::for_tests())
        .provide_arc(user_db)
        .build()
        .await
        .unwrap();
    support::app(container)
}

#[derive(quench_serde::Deserialize)]
struct TokenResponseForTest {
    token: String,
    expires_in: usize,
}

#[quench_test::test]
async fn handle_issues_a_token_for_a_valid_basic_auth_credential() {
    let user_db = user_db_with("alice", "correct-horse").await;
    let (app, container) = app(config(true), user_db).await;

    let req = support::raw_req(
        Method::GET,
        "/token?service=warehouse",
        &[("authorization", &basic_header("alice", "correct-horse"))],
        b"",
        &container,
    );
    let resp = app.call(req).await;
    assert_eq!(resp.status(), StatusCode::OK);

    let body = support::json_body(resp).await;
    let body: TokenResponseForTest = quench_serde::from_value(&body).unwrap();
    assert_eq!(body.expires_in, 600);
    assert_ne!(body.token, "");
}

#[quench_test::test]
async fn handle_rejects_a_wrong_password_with_unauthorized() {
    let user_db = user_db_with("alice", "correct-horse").await;
    let (app, container) = app(config(true), user_db).await;

    let req = support::raw_req(
        Method::GET,
        "/token?service=warehouse",
        &[("authorization", &basic_header("alice", "wrong"))],
        b"",
        &container,
    );
    let resp = app.call(req).await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    let (headers, _) = support::parts(resp).await;
    assert!(headers.contains_key("www-authenticate"));
}

#[quench_test::test]
async fn handle_rejects_a_missing_authorization_header_when_auth_is_enabled() {
    let user_db = user_db_with("alice", "correct-horse").await;
    let (app, container) = app(config(true), user_db).await;

    let req = support::req(Method::GET, "/token?service=warehouse", &container);
    let resp = app.call(req).await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

#[quench_test::test]
async fn handle_allows_anonymous_when_auth_is_disabled() {
    let user_db = user_db_with("alice", "correct-horse").await;
    let (app, container) = app(config(false), user_db).await;

    let req = support::req(Method::GET, "/token?service=warehouse", &container);
    let resp = app.call(req).await;
    assert_eq!(resp.status(), StatusCode::OK);
}

#[quench_test::test]
async fn handle_rejects_a_service_name_mismatch() {
    let user_db = user_db_with("alice", "correct-horse").await;
    let (app, container) = app(config(false), user_db).await;

    let req = support::req(Method::GET, "/token?service=not-warehouse", &container);
    let resp = app.call(req).await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[quench_test::test]
async fn validate_basic_encoded_rejects_malformed_base64_and_missing_colon() {
    let user_db = user_db_with("alice", "correct-horse").await;
    assert!(
        validate_basic_encoded("not-base64!!!", &user_db)
            .await
            .is_none()
    );
    assert!(
        validate_basic_encoded(&STANDARD.encode("no-colon-here"), &user_db)
            .await
            .is_none()
    );
}

fn user_with(actions: &[&str]) -> User {
    let mut permissions = Permissions::new();
    if !actions.is_empty() {
        permissions.insert(
            "warehouse".to_string(),
            actions.iter().map(|a| (*a).to_string()).collect(),
        );
    }
    User::new(
        "alice".to_string(),
        "pw".to_string(),
        vec![Role::User],
        permissions,
        None,
    )
    .expect("build user")
}

const ASKED: &str = "repository:app/web:pull,push repository:*:delete";

#[quench_test::test]
fn granted_scope_gives_a_user_without_grants_nothing() {
    assert_eq!(granted_scope(Some(ASKED), Some(&user_with(&[]))), "");
}

#[quench_test::test]
fn granted_scope_gives_a_reader_pull_only() {
    assert_eq!(
        granted_scope(Some(ASKED), Some(&user_with(&["read"]))),
        "repository:app/web:pull"
    );
}

#[quench_test::test]
fn granted_scope_gives_a_writer_everything() {
    assert_eq!(
        granted_scope(Some(ASKED), Some(&user_with(&["write"]))),
        ASKED
    );
}

#[quench_test::test]
fn granted_scope_drops_entries_that_are_not_repositories_or_are_malformed() {
    let writer = user_with(&["write"]);
    assert_eq!(
        granted_scope(
            Some("registry:catalog:* repository:x repository:a:pull"),
            Some(&writer)
        ),
        "registry:catalog:* repository:a:pull"
    );
}

#[quench_test::test]
fn granted_scope_lists_the_catalog_for_whoever_may_pull() {
    let catalog = Some("registry:catalog:*");
    for actions in [&["read"][..], &["write"]] {
        let user = user_with(actions);
        assert_eq!(granted_scope(catalog, Some(&user)), "registry:catalog:*");
        assert_eq!(granted_scope(None, Some(&user)), "registry:catalog:*");
    }
    assert_eq!(granted_scope(catalog, Some(&user_with(&[]))), "");
}

#[quench_test::test]
fn granted_scope_without_a_user_or_scope_keeps_the_old_behaviour() {
    assert_eq!(granted_scope(Some(ASKED), None), ASKED);
    assert_eq!(granted_scope(None, Some(&user_with(&[]))), "docker");
}

#[quench_test::test]
async fn every_scope_parameter_counts_as_a_cross_repository_mount_sends_two() {
    let user_db = user_db_with("alice", "correct-horse").await;
    let config = config(false);
    let (app, container) = app(config.clone(), user_db).await;
    let req = support::raw_req(
        Method::GET,
        "/token?service=warehouse&scope=repository%3Aa%3Apull%2Cpush&scope=repository:b:pull",
        &[],
        b"",
        &container,
    );
    let resp = app.call(req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = support::json_body(resp).await;
    let body: TokenResponseForTest = quench_serde::from_value(&body).unwrap();
    assert_eq!(
        config.decode(&body.token).unwrap().scope,
        "repository:a:pull,push repository:b:pull"
    );
}

/// Docker cannot ask for a code, so a password is not enough for an account that has MFA.
#[quench_test::test]
async fn the_password_of_an_account_with_mfa_is_refused() {
    let db = Db::connect("").await.expect("in-memory database");
    let mut user = User::new(
        "alice".to_string(),
        "correct-horse".to_string(),
        vec![Role::Admin],
        Permissions::new(),
        None,
    )
    .expect("build user");
    user.mfa_enabled = true;
    db.repository::<User>()
        .create(&user)
        .await
        .expect("seed user");
    let users = UserDb::init(db).await;
    let header = basic_header("alice", "correct-horse");
    let encoded = header.strip_prefix("Basic ").expect("basic");
    assert!(validate_basic_encoded(encoded, &users).await.is_none());
}

/// A Gatehouse that exchanges one application token for an access token with `scope`, for alice.
async fn gatehouse(jwt: &JwtConfig, scope: &str) -> MockServer {
    let claims = Claims::for_audiences(
        "alice".to_string(),
        vec![jwt.service_name.clone()],
        scope.to_string(),
        None,
        600,
    );
    let access = jwt.encode_claims(&claims).await.expect("sign");
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/token"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            quench_serde::json!({ "access_token": access }).to_string(),
            "application/json",
        ))
        .mount(&server)
        .await;
    server
}

/// The token's own scope counts, not everything its owner holds.
#[quench_test::test]
async fn an_application_token_grants_what_its_exchange_says() {
    let jwt = JwtConfig::for_tests_with_signing();
    let users = user_db_with("alice", "correct-horse").await;
    let server = gatehouse(&jwt, "warehouse:read").await;

    let user = validate_app_token(&server.uri(), "alice", "lht_abc", &jwt, &users)
        .await
        .expect("accepted");
    assert!(user.can("warehouse", "read"));
    assert!(!user.can("warehouse", "write"));

    // Someone else's name with alice's token.
    assert!(
        validate_app_token(&server.uri(), "bob", "lht_abc", &jwt, &users)
            .await
            .is_none()
    );
}

#[quench_test::test]
async fn an_application_token_gatehouse_refuses_is_no_login() {
    let jwt = JwtConfig::for_tests_with_signing();
    let users = user_db_with("alice", "correct-horse").await;
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/token"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    assert!(
        validate_app_token(&server.uri(), "alice", "lht_revoked", &jwt, &users)
            .await
            .is_none()
    );
}
