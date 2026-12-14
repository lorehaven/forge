//! `GET /api/v1/repositories`, which gatehouse's permission editor offers repository grants from.

// The storage root is a process-wide setting, so its guard is held for a whole test.
#![allow(clippy::future_not_send, clippy::significant_drop_tightening)]

use crate::support;

use quench_auth::domain::jwt::JwtConfig;
use quench_http::http::{Method, StatusCode};
use warehouse_service::routers::docker;

fn config() -> JwtConfig {
    let mut config = JwtConfig::for_tests_with_signing();
    config.service_name = "warehouse".to_string();
    config.audiences = vec!["warehouse".to_string()];
    config.auth_enabled = true;
    config
}

async fn list(grant: Option<&str>) -> (StatusCode, String) {
    let storage = support::WithDockerStorageRoot::new();
    std::fs::create_dir_all(storage.dir.path().join("team-a/app/tags")).unwrap();
    let config = config();
    docker::register_routes();
    let container = support::container_builder()
        .provide(config.clone())
        .build()
        .await
        .unwrap();
    let (app, container) = support::app(container);
    let app = docker::wrap_auth(app, config.clone(), "");
    let bearer = match grant {
        Some(grant) => Some(format!(
            "Bearer {}",
            config
                .issue_access_token_for(
                    "gatehouse".to_string(),
                    vec!["warehouse".to_string()],
                    format!("user {grant}"),
                    None,
                )
                .await
                .unwrap()
        )),
        None => None,
    };
    let headers: Vec<(&str, &str)> = bearer
        .iter()
        .map(|token| ("authorization", token.as_str()))
        .collect();
    let request = support::raw_req(
        Method::GET,
        "/api/v1/repositories",
        &headers,
        b"",
        &container,
    );
    let response = app.call(request).await;
    let status = response.status();
    let (_, body) = support::parts(response).await;
    (status, String::from_utf8_lossy(body.as_ref()).into_owned())
}

#[quench_test::test]
async fn a_reader_gets_the_repositories_by_name() {
    assert_eq!(
        list(Some("warehouse:read")).await,
        (StatusCode::OK, r#"[{"name":"team-a/app"}]"#.to_string())
    );
}

#[quench_test::test]
async fn a_repository_grant_or_no_token_lists_nothing() {
    let limited = list(Some("warehouse:repository:team-a/app:read")).await;
    assert_eq!(limited.0, StatusCode::FORBIDDEN);
    assert_eq!(list(None).await.0, StatusCode::UNAUTHORIZED);
}
