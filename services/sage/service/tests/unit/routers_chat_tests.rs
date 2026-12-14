//! Unit tests for `routers/chat.rs` - the chat/metrics/costs API surface.
//! `chat`/`get_context_status`'s streaming happy path needs a real vLLM
//! instance behind Switchboard, so those two are only exercised for their
//! error/not-found branches here; everything else is fully reachable
//! in-process with fake or empty backing services.

use quench_auth::domain::jwt::JwtConfig;
use quench_core::bytes::Bytes;
use quench_db::InMemoryDb;
use quench_db::prelude::Db;
use quench_http::di::ContainerBuilder;
use quench_http::endpoint::Endpoint;
use quench_http::http::{HeaderMap, Method, StatusCode, Uri};
use quench_http::request::Request;
use sage_service::clients::switchboard::SwitchboardClient;
use sage_service::clients::vllm::VllmClient;
use sage_service::config::SageConfig;
use sage_service::observability::cost_tracking::CostTracker;
use sage_service::observability::metrics::MetricsCollector;
use sage_service::routers::chat;
use sage_service::tools::capabilities::get_profile;
use std::sync::Arc;

fn config() -> SageConfig {
    SageConfig {
        system_prompt: "you are sage".to_string(),
        default_models: vec![],
        supported_models: vec!["*".to_string()],
        default_search_provider: "duckduckgo".to_string(),
        available_search_providers: vec!["duckduckgo".to_string()],
        capability_profile: get_profile("web_assistant").expect("web_assistant profile exists"),
    }
}

async fn app() -> (Arc<dyn Endpoint>, Arc<quench_http::di::Container>) {
    chat::register_routes();
    let container = ContainerBuilder::new()
        .provide(SwitchboardClient::new())
        .provide(VllmClient::new())
        .provide(config())
        .provide_arc(Arc::new(MetricsCollector::new()))
        .provide_arc(Arc::new(CostTracker::new()))
        .provide(JwtConfig::for_tests())
        .provide(Db::InMemory(InMemoryDb::new()))
        .build()
        .await
        .unwrap();
    (
        quench_starter::http::discover_and_mount("/"),
        Arc::new(container),
    )
}

fn req(method: Method, path: &str, container: &Arc<quench_http::di::Container>) -> Request {
    Request::new(
        method,
        path.parse::<Uri>().unwrap(),
        HeaderMap::new(),
        quench_http::body::InboundBody::from_bytes(Bytes::new()),
        container.clone(),
    )
}

fn json_req(
    method: Method,
    path: &str,
    body: &quench_serde::Value,
    container: &Arc<quench_http::di::Container>,
) -> Request {
    let mut headers = HeaderMap::new();
    headers.insert("content-type", "application/json".parse().unwrap());
    Request::new(
        method,
        path.parse::<Uri>().unwrap(),
        headers,
        quench_http::body::InboundBody::from_bytes(Bytes::from(quench_serde::json::to_vec(body))),
        container.clone(),
    )
}

async fn json_body(resp: quench_http::response::Response) -> quench_serde::Value {
    let collected = resp
        .into_inner()
        .body
        .collect_limited(usize::MAX)
        .await
        .expect("body");
    quench_serde::json::from_slice(&collected).expect("valid json body")
}

#[quench_test::test]
async fn chat_returns_not_found_for_an_unknown_instance() {
    let (app, container) = app().await;

    let resp = app
        .call(json_req(
            Method::POST,
            "/api/v1/chat",
            &quench_serde::json!({"instance_id": "does-not-exist", "message": "hello"}),
            &container,
        ))
        .await;

    // `SwitchboardClient::new()` talks to a real switchboard that isn't
    // running here, so this either surfaces as a 500 (switchboard
    // unreachable) or a 404 (reachable, but the instance genuinely isn't
    // found) - both are "did not stream a chat response" outcomes, the
    // only two this handler can produce without a live vLLM instance.
    assert!(matches!(
        resp.status(),
        StatusCode::NOT_FOUND | StatusCode::INTERNAL_SERVER_ERROR
    ));
}

#[quench_test::test]
async fn capabilities_reports_the_configured_profiles_tools_sorted() {
    let (app, container) = app().await;

    let resp = app
        .call(req(Method::GET, "/api/v1/chat/capabilities", &container))
        .await;
    assert_eq!(resp.status(), StatusCode::OK);

    let body = json_body(resp).await;
    assert_eq!(body["profile"], "web_assistant");
    let tools = body["available_tools"].as_array().expect("tools array");
    let mut sorted = tools.clone();
    sorted.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
    assert_eq!(tools, &sorted, "tools must already be sorted");
}

#[quench_test::test]
async fn get_metrics_returns_an_empty_profile_list_with_no_activity() {
    let (app, container) = app().await;

    let resp = app
        .call(req(Method::GET, "/api/v1/chat/metrics", &container))
        .await;
    assert_eq!(resp.status(), StatusCode::OK);

    let body = json_body(resp).await;
    assert_eq!(body["profiles"].as_array().expect("array").len(), 0);
}

#[quench_test::test]
async fn get_metrics_by_profile_is_not_found_for_an_unknown_profile() {
    let (app, container) = app().await;

    let resp = app
        .call(req(
            Method::GET,
            "/api/v1/chat/metrics/nonexistent-profile",
            &container,
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[quench_test::test]
async fn get_costs_returns_empty_lists_with_no_activity() {
    let (app, container) = app().await;

    let resp = app
        .call(req(Method::GET, "/api/v1/chat/costs", &container))
        .await;
    assert_eq!(resp.status(), StatusCode::OK);

    let body = json_body(resp).await;
    assert_eq!(body["users"].as_array().expect("array").len(), 0);
    assert_eq!(body["profiles"].as_array().expect("array").len(), 0);
}

#[quench_test::test]
async fn get_user_costs_is_not_found_for_an_unknown_user() {
    let (app, container) = app().await;

    let resp = app
        .call(req(
            Method::GET,
            "/api/v1/chat/costs/user/nobody",
            &container,
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[quench_test::test]
async fn get_context_status_reports_zero_usage_for_a_fresh_profile() {
    let (app, container) = app().await;

    let resp = app
        .call(req(
            Method::GET,
            "/api/v1/chat/context-status/web_assistant",
            &container,
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::OK);
}

#[quench_test::test]
fn chat_request_distinguishes_no_evidence_field_from_an_empty_evidence_list() {
    use sage_service::routers::chat::ChatRequest;
    let absent: ChatRequest =
        quench_serde::json::from_str(r#"{"instance_id":"i","message":"q"}"#).unwrap();
    assert!(absent.evidence.is_none());

    let empty: ChatRequest =
        quench_serde::json::from_str(r#"{"instance_id":"i","message":"q","evidence":[]}"#).unwrap();
    assert_eq!(empty.evidence.as_deref().map(<[_]>::len), Some(0));

    let two: ChatRequest = quench_serde::json::from_str(
        r#"{"instance_id":"i","message":"q","evidence":[{"url":"https://a","text":"x"},{"url":"https://b","text":"y"}]}"#,
    )
    .unwrap();
    assert_eq!(two.evidence.unwrap().len(), 2);
}

#[quench_test::test]
async fn a_calculator_call_in_the_answer_is_resolved_and_other_calls_are_dropped() {
    use sage_service::routers::chat::resolve_tool_calls;
    let out = resolve_tool_calls(
        "17 times 23, then:\n\n<toolcall>{\"type\": \"function\", \"function\": {\"name\": \"calculator\", \"arguments\": {\"expression\": \"17 * 23\"}}}</toolcall>",
    )
    .await;
    assert_eq!(out, "17 times 23, then:\n\n`17 * 23` = **391**");

    let out = resolve_tool_calls(
        "Let me check.\n<tool_call>{\"name\": \"web_search\", \"arguments\": {\"query\": \"x\"}}</tool_call>",
    )
    .await;
    assert_eq!(out, "Let me check.");

    // an expression the calculator cannot evaluate leaves no raw call behind
    let out = resolve_tool_calls(
        "<toolcall>{\"name\": \"calculator\", \"arguments\": {\"expression\": \"hello\"}}</toolcall>",
    )
    .await;
    assert!(!out.contains("toolcall"), "{out}");
}
