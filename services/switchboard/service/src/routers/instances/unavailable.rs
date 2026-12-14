//! The backend when the configured one cannot be used: every operation fails with the reason.
//!
//! Running the models some other way instead would put them where nobody asked for them - a process inside switchboard's own pod rather than a
//! pod of their own, outside the cluster's limits and invisible to it.

use crate::routers::instances::backend::InstanceBackend;
use crate::routers::instances::{Instance, LaunchRequest};
use quench_core::async_trait;

#[derive(Debug)]
pub struct UnavailableBackend {
    reason: String,
}

impl UnavailableBackend {
    #[must_use]
    pub const fn new(reason: String) -> Self {
        Self { reason }
    }
}

#[async_trait]
impl InstanceBackend for UnavailableBackend {
    fn name(&self) -> &'static str {
        "unavailable"
    }

    async fn list_instances(&self) -> Result<Vec<Instance>, String> {
        Err(self.reason.clone())
    }

    async fn launch_instance(&self, _req: LaunchRequest) -> Result<Instance, String> {
        Err(self.reason.clone())
    }

    async fn stop_instance(&self, _id: String) -> Result<(), String> {
        Err(self.reason.clone())
    }
}
