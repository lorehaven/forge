use super::mod_impl::{OptionalClaims, is_admin};
use super::types::RunningModel;
use crate::routers::instances::backend::InstanceBackend;
use quench_auth::domain::jwt::JwtConfig;
use quench_http::prelude::{HttpError, Inject, IntoResponse, Json, Response, get};
use std::sync::Arc;

#[get("/api/v1/models/running")]
pub async fn list_running_models(
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
    Inject(backend): Inject<Arc<dyn InstanceBackend>>,
) -> Result<Response, HttpError> {
    if !is_admin(claims.as_ref(), &config) {
        return Ok(Response::new(quench_http::http::StatusCode::FORBIDDEN));
    }

    match backend.list_instances().await {
        Ok(instances) => {
            let running: Vec<RunningModel> = instances
                .into_iter()
                .map(|i| RunningModel {
                    id: i.id,
                    model: i.model,
                    endpoint: format!("http://{}:{}", i.host, i.port),
                    status: i.status,
                })
                .collect();
            Ok(Json(running).into_response())
        }
        Err(err) => {
            quench_log::error!("Failed to list running models: {}", err);
            Ok(Response::text(
                quench_http::http::StatusCode::INTERNAL_SERVER_ERROR,
                "api_error_instance_list_failed",
            ))
        }
    }
}
