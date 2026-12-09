//! The models Switchboard keeps running.
//!
//! `SWITCHBOARD_DEFAULT_MODELS` lists them, and a monitor launches whichever is missing, one at a time. Services that use models (Sage, Folio) only ask which are up; none of them needs another to have started
//! the models first.

use crate::routers::instances::backend::InstanceBackend;
use crate::routers::instances::{Engine, Instance, LaunchRequest};
use quench_serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// How often the monitor looks at what is running.
const CHECK_INTERVAL_SECS: u64 = 10;

/// Launch attempts (one per tick) before a model that will not start is skipped.
///
/// Launches are one at a time, so a stuck model would block the rest. Two minutes covers an old pod of the same model that is still terminating
/// ("pod ... is being deleted"), which refuses the new one until it is gone.
pub const MAX_LAUNCH_ATTEMPTS: u32 = 12;

/// One model to keep running, as the JSON in `SWITCHBOARD_DEFAULT_MODELS` writes it. The keys are those Sage's
/// `SAGE_DEFAULT_MODELS` always used, so the one value can feed both.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct DefaultModel {
    pub name: String,
    #[serde(rename = "gpu_utilization", default)]
    pub gpu_memory_utilization: Option<f32>,
    #[serde(rename = "context_len", default)]
    pub max_model_len: Option<u32>,
    #[serde(rename = "quant", default)]
    pub quantization: Option<String>,
    #[serde(default)]
    pub dtype: Option<String>,
    #[serde(rename = "limit_mm", default)]
    pub limit_mm_per_prompt: Option<String>,
    #[serde(default)]
    pub max_num_seqs: Option<u32>,
    #[serde(default)]
    pub enable_tool_calling: bool,
    #[serde(default)]
    pub task: Option<String>,
    #[serde(default)]
    pub device: Option<String>,
    #[serde(default)]
    pub engine: Option<String>,
}

impl DefaultModel {
    /// A model by its name alone: everything else is the engine's default.
    #[must_use]
    pub fn named(name: &str) -> Self {
        Self {
            name: name.to_string(),
            gpu_memory_utilization: None,
            max_model_len: None,
            quantization: None,
            dtype: None,
            limit_mm_per_prompt: None,
            max_num_seqs: None,
            enable_tool_calling: false,
            task: None,
            device: None,
            engine: None,
        }
    }

    /// The models in `input`: a JSON array of objects, one object, or a bare model name. Empty when there is nothing to start
    /// or the JSON cannot be read (which is logged).
    #[must_use]
    pub fn parse_list(input: &str) -> Vec<Self> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        if let Ok(list) = quench_serde::json::from_str::<Vec<Self>>(trimmed) {
            return list;
        }
        if let Ok(single) = quench_serde::json::from_str::<Self>(trimmed) {
            return vec![single];
        }
        if !trimmed.starts_with('{') && !trimmed.starts_with('[') {
            return vec![Self::named(trimmed)];
        }
        quench_log::error!("Failed to parse SWITCHBOARD_DEFAULT_MODELS as JSON: {trimmed}");
        Vec::new()
    }

    /// The models set in the environment (`SWITCHBOARD_DEFAULT_MODELS`).
    #[must_use]
    pub fn from_env() -> Vec<Self> {
        Self::parse_list(&quench_core::env::get_or("SWITCHBOARD_DEFAULT_MODELS", ""))
    }

    /// What the backend is asked to launch.
    #[must_use]
    pub fn request(&self) -> LaunchRequest {
        LaunchRequest {
            model: self.name.clone(),
            host: "0.0.0.0".to_string(),
            port: 8000,
            namespace: None,
            quantization: self.quantization.clone(),
            dtype: self.dtype.clone(),
            limit_mm_per_prompt: self.limit_mm_per_prompt.clone(),
            max_num_seqs: self.max_num_seqs,
            max_model_len: self.max_model_len,
            gpu_memory_utilization: self.gpu_memory_utilization,
            enable_prefix_caching: false,
            enable_tool_calling: self.enable_tool_calling,
            task: self.task.clone(),
            device: self.device.clone(),
            engine: self.engine.clone(),
        }
    }
}

/// Still coming up: weights loading, the pod being scheduled.
fn is_starting(status: &str) -> bool {
    status == "starting"
}

/// Covers its model: up, on its way up, or stopped by a reboot (the restorer brings those back; launching another pod of the
/// same name would only be refused).
fn is_covering(status: &str) -> bool {
    matches!(status, "running" | "starting" | "completed")
}

/// The next default model to launch. Models go one at a time: while any instance is starting this is `None`, so they do not
/// compete for the GPU's memory while loading.
#[must_use]
pub fn next_to_launch<'a, S: std::hash::BuildHasher>(
    models: &'a [DefaultModel],
    instances: &[Instance],
    attempts: &HashMap<String, u32, S>,
) -> Option<&'a DefaultModel> {
    if instances.iter().any(|i| is_starting(&i.status)) {
        return None;
    }
    models.iter().find(|m| {
        attempts
            .get(&m.name)
            .is_none_or(|n| *n < MAX_LAUNCH_ATTEMPTS)
            && !instances
                .iter()
                .any(|i| i.model == m.name && is_covering(&i.status))
    })
}

/// One look: forget the attempts of models that are up, then launch the next missing one, if any.
pub async fn check<S: std::hash::BuildHasher>(
    backend: &Arc<dyn InstanceBackend>,
    models: &[DefaultModel],
    attempts: &mut HashMap<String, u32, S>,
) {
    let instances = match backend.list_instances().await {
        Ok(list) => list,
        Err(err) => {
            quench_log::error!("default models: cannot list instances: {err}");
            return;
        }
    };
    // A model that came up starts with a clean slate, so a later stop is retried instead of counted as exhausted.
    for m in models {
        if instances
            .iter()
            .any(|i| i.model == m.name && i.status == "running")
        {
            attempts.remove(&m.name);
        }
    }
    let Some(model) = next_to_launch(models, &instances, attempts) else {
        return;
    };
    let attempt = {
        let n = attempts.entry(model.name.clone()).or_insert(0);
        *n += 1;
        *n
    };
    let request = model.request();
    if let Err(why) = Engine::for_launch(&request) {
        quench_log::error!("default model '{}' cannot be launched: {why}", model.name);
        return;
    }
    quench_log::info!(
        "default model '{}' is not running: launching it (attempt {attempt} of {MAX_LAUNCH_ATTEMPTS})",
        model.name
    );
    match backend.launch_instance(request).await {
        Ok(instance) => quench_log::info!(
            "default model '{}' launch requested (instance {})",
            model.name,
            instance.id
        ),
        Err(err) => quench_log::error!("default model '{}' failed to launch: {err}", model.name),
    }
    if attempt >= MAX_LAUNCH_ATTEMPTS {
        quench_log::error!(
            "that was the last attempt for default model '{}': it is skipped so the others can start",
            model.name
        );
    }
}

/// Keeps the models in `SWITCHBOARD_DEFAULT_MODELS` running. Nothing is started when the list is empty.
pub fn spawn_defaults(backend: Arc<dyn InstanceBackend>) {
    let models = DefaultModel::from_env();
    if models.is_empty() {
        quench_log::info!("default models: none set (SWITCHBOARD_DEFAULT_MODELS)");
        return;
    }
    quench_log::info!(
        "default models: keeping {} running",
        models
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(CHECK_INTERVAL_SECS));
        let mut attempts: HashMap<String, u32> = HashMap::new();
        loop {
            interval.tick().await;
            check(&backend, &models, &mut attempts).await;
        }
    });
}
