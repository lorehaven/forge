//! `GET /api/v1/inference/capabilities`: what the client reads once to decide what to show.

use crate::env_support::env_lock;
use quench_auth::domain::jwt::JwtConfig;
use quench_http::prelude::Inject;
use std::sync::Arc;
use switchboard_service::routers::instances::backend::InstanceBackend;
use switchboard_service::routers::instances::capabilities::{get_capabilities, instance_namespace};
use switchboard_service::routers::instances::mock::MockBackend;
use switchboard_service::routers::instances::unavailable::UnavailableBackend;
use switchboard_service::routers::models::mod_impl::OptionalClaims;

fn config(auth_enabled: bool) -> Inject<JwtConfig> {
    let mut config = JwtConfig::for_tests();
    config.auth_enabled = auth_enabled;
    Inject(Arc::new(config))
}

fn mock() -> Inject<Arc<dyn InstanceBackend>> {
    Inject(Arc::new(Arc::new(MockBackend) as Arc<dyn InstanceBackend>))
}

#[quench_test::test]
async fn the_backend_reported_is_the_one_running_not_the_one_configured() {
    let _guard = env_lock().lock().await;
    quench_core::env::set("VLLM_MANAGEMENT_MODE", "kubernetes");
    let broken: Arc<dyn InstanceBackend> =
        Arc::new(UnavailableBackend::new("no cluster".to_string()));
    let caps = get_capabilities(
        OptionalClaims(None),
        config(false),
        Inject(Arc::new(broken.clone())),
    )
    .await
    .0;
    quench_core::env::remove("VLLM_MANAGEMENT_MODE");
    assert_eq!(caps.backend, "unavailable");
    assert_eq!(broken.list_instances().await.unwrap_err(), "no cluster");
    assert_eq!(
        broken.stop_instance("any".to_string()).await.unwrap_err(),
        "no cluster"
    );
}

#[quench_test::test]
async fn with_auth_off_everything_is_allowed() {
    let _guard = env_lock().lock().await;
    quench_core::env::remove("VLLM_MANAGEMENT_MODE");
    let caps = get_capabilities(OptionalClaims(None), config(false), mock())
        .await
        .0;
    assert!(caps.can_launch && caps.can_stop && caps.can_delete_model);
    assert_eq!(caps.namespace, "native");
}

#[quench_test::test]
async fn with_auth_on_a_visitor_without_claims_may_do_nothing() {
    let _guard = env_lock().lock().await;
    let caps = get_capabilities(OptionalClaims(None), config(true), mock())
        .await
        .0;
    assert!(!caps.can_launch && !caps.can_stop && !caps.can_delete_model);
}

#[quench_test::test]
async fn the_namespace_follows_the_engine() {
    let _guard = env_lock().lock().await;
    quench_core::env::set("VLLM_MANAGEMENT_MODE", "mock");
    assert_eq!(instance_namespace(), "mock");
    quench_core::env::remove("VLLM_MANAGEMENT_MODE");
    assert_eq!(instance_namespace(), "native");
}

#[quench_test::test]
fn the_answer_has_the_fields_the_client_reads() {
    let caps = switchboard_service::routers::instances::capabilities::Capabilities {
        models_dashboard: true,
        inference_management: false,
        can_launch: true,
        can_stop: false,
        can_delete_model: true,
        namespace: "ml".into(),
        backend: "native".into(),
        default_engine: "bellows".into(),
    };
    let json = quench_serde::json::to_string(&caps);
    for key in [
        "models_dashboard",
        "inference_management",
        "can_launch",
        "can_stop",
        "can_delete_model",
        "namespace",
        "backend",
    ] {
        assert!(json.contains(key), "{json}");
    }
}
