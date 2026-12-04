//! `init_backend`'s mode dispatch in `routers/instances/mod.rs`. There's no way to
//! downcast `Arc<dyn InstanceBackend>` back to a concrete type, so each case is
//! only checked by calling through to a real implementation without erroring.
//! `MockBackend`'s store is a process-global static also touched by
//! `routers_instances_mock_tests`, which may be running concurrently in this same
//! test binary, so the mock case here can't assert on the instance list's
//! contents. The `Kubernetes` arm isn't exercised here: reaching it requires
//! a kubeconfig or an in-cluster service account, which a test machine has no
//! business depending on.

use crate::env_support::env_lock;
use quench_auth::domain::jwt::JwtConfig;
use quench_core::bytes::Bytes;
use quench_http::di::ContainerBuilder;
use quench_http::endpoint::Endpoint;
use quench_http::http::{HeaderMap, Method, StatusCode, Uri};
use quench_http::request::Request;
use std::sync::Arc;
use switchboard_service::routers::instances::backend::{InstanceBackend, ManagementMode};
use switchboard_service::routers::instances::mock::MockBackend;
use switchboard_service::routers::instances::{init_backend, register_routes, setting, wrap_auth};

#[quench_test::test]
async fn init_backend_defaults_to_native_with_no_mode_set() {
    let _guard = env_lock().lock().await;
    quench_core::env::remove("INFERENCE_MANAGEMENT_MODE");
    quench_core::env::remove("VLLM_MANAGEMENT_MODE");

    // Native's `list_instances` shells out to find real vLLM processes; it
    // must not panic even when none exist.
    let engine = init_backend();
    let _ = engine.list_instances().await;
}

#[quench_test::test]
async fn init_backend_selects_mock_mode() {
    let _guard = env_lock().lock().await;
    quench_core::env::remove("INFERENCE_MANAGEMENT_MODE");
    quench_core::env::set("VLLM_MANAGEMENT_MODE", "mock");

    let engine = init_backend();
    let _ = engine.list_instances().await.expect("mock never errors");

    quench_core::env::remove("VLLM_MANAGEMENT_MODE");
}

#[quench_test::test]
async fn a_setting_is_read_by_its_name_else_by_the_name_before_the_rename() {
    let _guard = env_lock().lock().await;
    for key in ["INFERENCE_MANAGEMENT_MODE", "VLLM_MANAGEMENT_MODE"] {
        quench_core::env::remove(key);
    }
    assert_eq!(
        setting("INFERENCE_MANAGEMENT_MODE", "VLLM_MANAGEMENT_MODE"),
        None
    );
    assert_eq!(ManagementMode::from_env(), ManagementMode::Native);
    // A deployment still configured with the old name.
    quench_core::env::set("VLLM_MANAGEMENT_MODE", "mock");
    assert_eq!(ManagementMode::from_env(), ManagementMode::Mock);
    // The new name wins; an empty one counts as unset.
    quench_core::env::set("INFERENCE_MANAGEMENT_MODE", "k8s");
    assert_eq!(ManagementMode::from_env(), ManagementMode::Kubernetes);
    quench_core::env::set("INFERENCE_MANAGEMENT_MODE", " ");
    assert_eq!(ManagementMode::from_env(), ManagementMode::Mock);
    for key in ["INFERENCE_MANAGEMENT_MODE", "VLLM_MANAGEMENT_MODE"] {
        quench_core::env::remove(key);
    }
}

async fn routes(auth_enabled: bool) -> (Arc<dyn Endpoint>, Arc<quench_http::di::Container>) {
    register_routes();
    let mut config = JwtConfig::for_tests();
    config.auth_enabled = auth_enabled;
    let backend: Arc<dyn InstanceBackend> = Arc::new(MockBackend);
    let container = ContainerBuilder::new()
        .provide(config.clone())
        .provide(backend)
        .build()
        .await
        .unwrap();
    let app = wrap_auth(quench_starter::http::discover_and_mount("/"), config, "");
    (app, Arc::new(container))
}

async fn call(
    routes: &(Arc<dyn Endpoint>, Arc<quench_http::di::Container>),
    method: Method,
    path: &str,
) -> (StatusCode, String) {
    let request = Request::new(
        method,
        path.parse::<Uri>().unwrap(),
        HeaderMap::new(),
        quench_http::body::InboundBody::from_bytes(Bytes::new()),
        routes.1.clone(),
    );
    let response = routes.0.call(request).await.into_inner();
    let body = response.body.collect_limited(usize::MAX).await.unwrap();
    (response.status, String::from_utf8_lossy(&body).into_owned())
}

#[quench_test::test]
async fn the_paths_before_the_rename_answer_the_same_behind_the_same_sign_in() {
    let signed_out = routes(true).await;
    for api in ["inference", "vllm"] {
        for (method, path) in [
            (Method::GET, "capabilities"),
            (Method::GET, "list"),
            (Method::GET, "instances"),
            (Method::POST, "instances"),
            (Method::POST, "launch"),
            (Method::DELETE, "instances/mock-1"),
        ] {
            let path = format!("/api/v1/{api}/{path}");
            let (status, _) = call(&signed_out, method.clone(), &path).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {path}");
        }
    }

    let open = routes(false).await;
    let (new_status, new_body) = call(&open, Method::GET, "/api/v1/inference/capabilities").await;
    let (old_status, old_body) = call(&open, Method::GET, "/api/v1/vllm/capabilities").await;
    assert_eq!((new_status, old_status), (StatusCode::OK, StatusCode::OK));
    assert_eq!(new_body, old_body);
    assert!(new_body.contains("inference_management"), "{new_body}");
    for path in [
        "/api/v1/inference/instances",
        "/api/v1/vllm/instances",
        "/api/v1/vllm/list",
    ] {
        let (status, body) = call(&open, Method::GET, path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(body.starts_with('['), "{path}: {body}");
    }
}
