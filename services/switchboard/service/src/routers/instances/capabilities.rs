//! What the signed-in person may do and what the service has switched on: the client reads it once to decide which
//! screens and buttons to show (the old pages decided this on the server, per request).

use crate::routers::instances::backend::{InstanceBackend, ManagementMode};
use crate::routers::instances::setting;
use crate::routers::models::mod_impl::{OptionalClaims, can};
use crate::routers::{inference_management_enabled, models_dashboard_enabled};
use quench_auth::domain::jwt::JwtConfig;
use quench_http::prelude::{Inject, Json, get};
use quench_serde::Serialize;
use std::sync::Arc;

// Plain yes/no answers the client reads one by one: not a state machine.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Serialize)]
pub struct Capabilities {
    /// The models registry is on (`FEATURE_MODELS_DASHBOARD_ENABLED`).
    pub models_dashboard: bool,
    /// The vLLM management screen is on (`FEATURE_VLLM_MANAGEMENT_ENABLED`).
    pub inference_management: bool,
    pub can_launch: bool,
    pub can_stop: bool,
    pub can_delete_model: bool,
    /// Where instances run (`native`, `mock`, or the Kubernetes namespace): the launch form's namespace.
    pub namespace: String,
    /// What is running instances: `native`, `kubernetes`, `mock`, or `unavailable` when the configured one could not be
    /// set up (launches then fail with the reason).
    pub backend: String,
    /// The engine a launch runs on when it names none (`SWITCHBOARD_DEFAULT_ENGINE`): the launch form's choice.
    pub default_engine: String,
}

/// The namespace instances are launched into: `native`/`mock` for those backends, the pod's namespace on Kubernetes.
#[must_use]
pub fn instance_namespace() -> String {
    match ManagementMode::from_env() {
        ManagementMode::Kubernetes => setting("INFERENCE_K8S_NAMESPACE", "VLLM_K8S_NAMESPACE")
            .or_else(|| {
                std::fs::read_to_string("/var/run/secrets/kubernetes.io/serviceaccount/namespace")
                    .ok()
            })
            .unwrap_or_else(|| "default".to_string())
            .trim()
            .to_string(),
        ManagementMode::Native => "native".to_string(),
        ManagementMode::Mock => "mock".to_string(),
    }
}

#[get("/api/v1/inference/capabilities")]
pub async fn get_capabilities(
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
    Inject(backend): Inject<Arc<dyn InstanceBackend>>,
) -> Json<Capabilities> {
    Json(Capabilities {
        models_dashboard: models_dashboard_enabled(),
        inference_management: inference_management_enabled(),
        can_launch: can(claims.as_ref(), &config, "launch"),
        can_stop: can(claims.as_ref(), &config, "stop"),
        can_delete_model: can(claims.as_ref(), &config, "delete-model"),
        namespace: instance_namespace(),
        backend: backend.name().to_string(),
        default_engine: crate::routers::instances::default_engine()
            .name()
            .to_string(),
    })
}

// The paths before the rename (`/api/v1/vllm/...`), kept so callers released against them
// (Sage, welder) keep working. Same handler, same permission checks.

#[get("/api/v1/vllm/capabilities")]
pub async fn get_capabilities_legacy(
    claims: OptionalClaims,
    Inject(config): Inject<JwtConfig>,
    backend: Inject<Arc<dyn InstanceBackend>>,
) -> Json<Capabilities> {
    get_capabilities(claims, Inject(config), backend).await
}
