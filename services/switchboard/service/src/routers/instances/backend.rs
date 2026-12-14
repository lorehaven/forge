use crate::routers::instances::{Instance, LaunchRequest};
use quench_core::async_trait;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagementMode {
    Native,
    Kubernetes,
    Mock,
}

impl ManagementMode {
    #[must_use]
    pub fn from_env() -> Self {
        match crate::routers::instances::setting(
            "INFERENCE_MANAGEMENT_MODE",
            "VLLM_MANAGEMENT_MODE",
        )
        .unwrap_or_default()
        .to_lowercase()
        .as_str()
        {
            "kubernetes" | "k8s" => Self::Kubernetes,
            "mock" => Self::Mock,
            _ => Self::Native,
        }
    }
}

#[async_trait]
pub trait InstanceBackend: Send + Sync {
    /// The backend that is actually running instances, as `/capabilities` reports it.
    fn name(&self) -> &'static str;

    async fn list_instances(&self) -> Result<Vec<Instance>, String>;
    async fn launch_instance(&self, req: LaunchRequest) -> Result<Instance, String>;
    async fn stop_instance(&self, id: String) -> Result<(), String>;

    /// Bring back the next instance that stopped without being asked to (e.g. after a machine
    /// reboot), returning its id. Does nothing while another instance is still loading, so
    /// models start one at a time. Only the Kubernetes backend has anything to restore.
    async fn restore_next(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
}
