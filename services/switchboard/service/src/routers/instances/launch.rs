use super::types::{Engine, LaunchRequest, is_cpu_device};
use crate::routers::instances::backend::InstanceBackend;
use crate::routers::models::mod_impl::{OptionalClaims, can};
use quench_auth::domain::jwt::JwtConfig;
use quench_http::prelude::{Form, Inject, Json, Response, post};
use std::sync::Arc;

#[post("/api/v1/inference/instances")]
pub async fn launch_instance(
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
    Json(req): Json<LaunchRequest>,
    Inject(backend): Inject<Arc<dyn InstanceBackend>>,
) -> Response {
    if !can(claims.as_ref(), &config, "launch") {
        return Response::new(quench_http::http::StatusCode::FORBIDDEN);
    }

    if req.model.trim().is_empty() {
        return Response::text(
            quench_http::http::StatusCode::BAD_REQUEST,
            "api_error_model_name_empty",
        );
    }
    // Shown as it is: it says what to change.
    if let Err(why) = Engine::for_launch(&req) {
        return Response::text(quench_http::http::StatusCode::BAD_REQUEST, &why);
    }

    match backend.launch_instance(req).await {
        Ok(instance) => Response::json(quench_http::http::StatusCode::ACCEPTED, &instance)
            .unwrap_or_else(|_| {
                Response::new(quench_http::http::StatusCode::INTERNAL_SERVER_ERROR)
            }),
        Err(err) => {
            quench_log::error!("Failed to launch instance: {}", err);
            Response::text(
                quench_http::http::StatusCode::INTERNAL_SERVER_ERROR,
                "api_error_instance_launch_failed",
            )
        }
    }
}

#[derive(Debug, quench_serde::Deserialize)]
pub struct LaunchRequestForm {
    model: String,
    host: Option<String>,
    port: Option<String>,
    namespace: Option<String>,
    quantization: Option<String>,
    dtype: Option<String>,
    limit_mm_per_prompt: Option<String>,
    max_model_len: Option<String>,
    gpu_memory_utilization: Option<String>,
    enable_prefix_caching: Option<bool>,
    prefix_caching: Option<bool>,
    enable_tool_calling: Option<bool>,
    task: Option<String>,
    device: Option<String>,
    engine: Option<String>,
}

// Not under `/instances/`: `DELETE /instances/{id}` also matches `/instances/form`, and
// which of the two the router tries first depends on link order, so a POST there can 405.
#[post("/api/v1/inference/launch")]
pub async fn launch_instance_form(
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
    Form(form): Form<LaunchRequestForm>,
    Inject(backend): Inject<Arc<dyn InstanceBackend>>,
) -> Response {
    if !can(claims.as_ref(), &config, "launch") {
        return Response::new(quench_http::http::StatusCode::FORBIDDEN);
    }

    let device = form.device.as_deref().and_then(|value| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    });
    // The GPU utilization field is disabled in the form for CPU launches, so
    // it arrives empty; make that explicit rather than falling back to 0.90.
    let gpu_memory_utilization = if is_cpu_device(device.as_deref()) {
        None
    } else {
        Some(parse_optional_f32(form.gpu_memory_utilization.as_deref()).unwrap_or(0.90))
    };

    let req = LaunchRequest {
        model: form.model.clone(),
        host: form.host.clone().unwrap_or_else(|| "0.0.0.0".to_string()),
        port: parse_optional_u16(form.port.as_deref()).unwrap_or(8000),
        namespace: form.namespace.as_deref().and_then(|value| {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }),
        quantization: form.quantization.as_deref().and_then(|value| {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }),
        dtype: form.dtype.as_deref().and_then(|value| {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }),
        limit_mm_per_prompt: form.limit_mm_per_prompt.as_deref().and_then(|value| {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }),
        max_num_seqs: None,
        max_model_len: parse_optional_u32(form.max_model_len.as_deref()),
        gpu_memory_utilization,
        enable_prefix_caching: form
            .enable_prefix_caching
            .or(form.prefix_caching)
            .unwrap_or(false),
        enable_tool_calling: form.enable_tool_calling.unwrap_or(false),
        task: form.task.as_deref().and_then(|value| {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }),
        device,
        engine: form.engine.as_deref().and_then(|value| {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }),
    };
    if let Err(why) = Engine::for_launch(&req) {
        return Response::text(quench_http::http::StatusCode::BAD_REQUEST, &why);
    }

    match backend.launch_instance(req).await {
        Ok(_) => Response::html(
            quench_http::http::StatusCode::ACCEPTED,
            r#"<div id="launch-modal" class="modal launch-modal"></div>"#,
        ),
        Err(err) => {
            quench_log::error!("Failed to launch instance: {}", err);
            Response::text(
                quench_http::http::StatusCode::INTERNAL_SERVER_ERROR,
                "api_error_instance_launch_failed",
            )
        }
    }
}

#[must_use]
pub fn parse_optional_u16(value: Option<&str>) -> Option<u16> {
    value.and_then(|value| {
        let value = value.trim();
        (!value.is_empty())
            .then(|| value.parse::<u16>().ok())
            .flatten()
    })
}

#[must_use]
pub fn parse_optional_u32(value: Option<&str>) -> Option<u32> {
    value.and_then(|value| {
        let value = value.trim();
        (!value.is_empty())
            .then(|| value.parse::<u32>().ok())
            .flatten()
    })
}

#[must_use]
pub fn parse_optional_f32(value: Option<&str>) -> Option<f32> {
    value.and_then(|value| {
        let value = value.trim();
        (!value.is_empty())
            .then(|| value.parse::<f32>().ok())
            .flatten()
    })
}

// The paths before the rename (`/api/v1/vllm/...`), kept so callers released against them
// (Sage, welder) keep working. Same handler, same permission checks.

#[post("/api/v1/vllm/instances")]
pub async fn launch_instance_legacy(
    claims: OptionalClaims,
    Inject(config): Inject<JwtConfig>,
    req: Json<LaunchRequest>,
    Inject(backend): Inject<Arc<dyn InstanceBackend>>,
) -> Response {
    launch_instance(claims, Inject(config), req, Inject(backend)).await
}

#[post("/api/v1/vllm/launch")]
pub async fn launch_instance_form_legacy(
    claims: OptionalClaims,
    Inject(config): Inject<JwtConfig>,
    form: Form<LaunchRequestForm>,
    Inject(backend): Inject<Arc<dyn InstanceBackend>>,
) -> Response {
    launch_instance_form(claims, Inject(config), form, Inject(backend)).await
}
