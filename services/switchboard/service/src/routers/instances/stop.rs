use crate::routers::instances::backend::InstanceBackend;
use crate::routers::models::mod_impl::{OptionalClaims, can};
use quench_auth::domain::jwt::JwtConfig;
use quench_http::prelude::{Inject, Path, Response, delete};
use std::sync::Arc;

#[delete("/api/v1/inference/instances/{id}")]
pub async fn stop_instance(
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
    Path(id): Path<String>,
    Inject(backend): Inject<Arc<dyn InstanceBackend>>,
) -> Response {
    if !can(claims.as_ref(), &config, "stop") {
        return Response::new(quench_http::http::StatusCode::FORBIDDEN);
    }

    match backend.stop_instance(id).await {
        Ok(()) => Response::html(
            quench_http::http::StatusCode::OK,
            r#"<div id="confirm-stop-instance-modal" class="estimates-modal"></div>"#,
        ),
        Err(err) => {
            if err.to_lowercase().contains("not found") {
                quench_log::warn!("Instance to stop not found: {}", err);
                return Response::text(
                    quench_http::http::StatusCode::NOT_FOUND,
                    "api_error_instance_not_found",
                );
            }
            quench_log::error!("Failed to stop instance: {}", err);
            Response::text(
                quench_http::http::StatusCode::INTERNAL_SERVER_ERROR,
                "api_error_instance_stop_failed",
            )
        }
    }
}

// The paths before the rename (`/api/v1/vllm/...`), kept so callers released against them
// (Sage, welder) keep working. Same handler, same permission checks.

#[delete("/api/v1/vllm/instances/{id}")]
pub async fn stop_instance_legacy(
    claims: OptionalClaims,
    Inject(config): Inject<JwtConfig>,
    id: Path<String>,
    Inject(backend): Inject<Arc<dyn InstanceBackend>>,
) -> Response {
    stop_instance(claims, Inject(config), id, Inject(backend)).await
}
