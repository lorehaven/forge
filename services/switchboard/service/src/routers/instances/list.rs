use crate::routers::instances::backend::InstanceBackend;
use quench_http::prelude::{Inject, IntoResponse, Json, Response, get};
use std::sync::Arc;

#[get("/api/v1/inference/list")]
pub async fn list_instances_canonical(
    Inject(backend): Inject<Arc<dyn InstanceBackend>>,
) -> Response {
    list_instances_impl(backend).await
}

#[get("/api/v1/inference/instances")]
pub async fn list_instances_alias(Inject(backend): Inject<Arc<dyn InstanceBackend>>) -> Response {
    list_instances_impl(backend).await
}

async fn list_instances_impl(backend: Arc<Arc<dyn InstanceBackend>>) -> Response {
    match backend.list_instances().await {
        Ok(list) => Json(list).into_response(),
        Err(err) => {
            quench_log::error!("Failed to list instances: {}", err);
            Response::text(
                quench_http::http::StatusCode::INTERNAL_SERVER_ERROR,
                "api_error_instance_list_failed",
            )
        }
    }
}

// The paths before the rename (`/api/v1/vllm/...`), kept so callers released against them
// (Sage, welder) keep working. Same handler, same permission checks.

#[get("/api/v1/vllm/list")]
pub async fn list_instances_canonical_legacy(
    Inject(backend): Inject<Arc<dyn InstanceBackend>>,
) -> Response {
    list_instances_impl(backend).await
}

#[get("/api/v1/vllm/instances")]
pub async fn list_instances_alias_legacy(
    Inject(backend): Inject<Arc<dyn InstanceBackend>>,
) -> Response {
    list_instances_impl(backend).await
}
