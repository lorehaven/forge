use crate::routers::instances::backend::InstanceBackend;
use crate::routers::instances::{Instance, LaunchRequest};
use quench_core::async_trait;
use quench_core::time::Time;
use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

static MOCK_INSTANCES: LazyLock<RwLock<HashMap<String, Instance>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

#[derive(Debug)]
pub struct MockBackend;

#[async_trait]
impl InstanceBackend for MockBackend {
    fn name(&self) -> &'static str {
        "mock"
    }

    async fn list_instances(&self) -> Result<Vec<Instance>, String> {
        Ok(MOCK_INSTANCES.read().unwrap().values().cloned().collect())
    }

    async fn launch_instance(&self, req: LaunchRequest) -> Result<Instance, String> {
        let id = format!("mock-{}", Time::now().timestamp_millis());
        let engine = crate::routers::instances::Engine::for_launch(&req)?;
        let instance = Instance {
            id: id.clone(),
            namespace: req.namespace.unwrap_or_else(|| "default".to_string()),
            model: req.model,
            host: req.host,
            port: req.port,
            quantization: req.quantization,
            dtype: req.dtype,
            limit_mm_per_prompt: req.limit_mm_per_prompt,
            max_model_len: req.max_model_len,
            gpu_memory_utilization: req.gpu_memory_utilization,
            enable_prefix_caching: req.enable_prefix_caching,
            enable_tool_calling: req.enable_tool_calling,
            task: req.task,
            device: req.device,
            engine: Some(engine.name().to_string()),
            started_at: Time::now(),
            status: "running".to_string(),
            log_path: None,
            last_error: None,
        };

        MOCK_INSTANCES.write().unwrap().insert(id, instance.clone());
        Ok(instance)
    }

    async fn stop_instance(&self, id: String) -> Result<(), String> {
        if MOCK_INSTANCES.write().unwrap().remove(&id).is_some() {
            Ok(())
        } else {
            Err(format!("Instance {id} not found"))
        }
    }
}
