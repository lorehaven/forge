pub mod backend;
pub mod capabilities;
pub mod defaults;
pub mod kubernetes;
pub mod launch;
pub mod list;
pub mod mock;
pub mod native;
pub mod reaper;
pub mod stop;
pub mod types;
pub mod unavailable;

use crate::routers::instances::backend::{InstanceBackend, ManagementMode};
use crate::routers::instances::kubernetes::KubernetesBackend;
use crate::routers::instances::mock::MockBackend;
use crate::routers::instances::native::NativeBackend;
use crate::routers::instances::unavailable::UnavailableBackend;
use quench_auth::domain::jwt::JwtConfig;
use quench_auth::http::middleware::auth::Auth;
use quench_http::prelude::{Endpoint, OnPathPrefix, wrap};
use std::sync::Arc;

pub use defaults::spawn_defaults;
pub use reaper::{spawn_reaper, spawn_restorer};
pub use types::*;

// Initialization

/// The configured backend. Never another one in its place: when it cannot be set up, everything about instances fails and
/// says why.
#[must_use]
pub fn init_backend() -> Arc<dyn InstanceBackend> {
    let mode = ManagementMode::from_env();
    quench_log::info!("Initializing instance management in {:?} mode", mode);

    match mode {
        ManagementMode::Native => Arc::new(NativeBackend),
        ManagementMode::Mock => Arc::new(MockBackend),
        ManagementMode::Kubernetes => match KubernetesBackend::new() {
            Ok(e) => Arc::new(e),
            Err(err) => {
                let reason = format!("the Kubernetes backend cannot be set up: {err}");
                quench_log::error!("{reason}. No instance can be launched until this is fixed.");
                Arc::new(UnavailableBackend::new(reason))
            }
        },
    }
}

// Middleware wrapping

/// No `RequireWrite`: launch/stop check `mod_impl::can` directly.
/// `base_path` matters - `OnPathPrefix` sees the raw un-mounted path.
pub fn wrap_auth(
    app: Arc<dyn Endpoint>,
    jwt_config: JwtConfig,
    base_path: &str,
) -> Arc<dyn Endpoint> {
    // Both the current prefix and the one before the rename: the old paths are still served.
    let prefix = |api: &str| -> &'static str {
        Box::leak(format!("{base_path}/api/v1/{api}").into_boxed_str())
    };
    let app = wrap(
        app,
        OnPathPrefix::new(prefix("inference"), Auth::new(jwt_config.clone())),
    );
    wrap(
        app,
        OnPathPrefix::new(prefix("vllm"), Auth::new(jwt_config)),
    )
}

pub fn register_routes() {
    let _ = list::list_instances_canonical as fn(_) -> _;
    let _ = list::list_instances_alias as fn(_) -> _;
    let _ = launch::launch_instance as fn(_, _, _, _) -> _;
    let _ = launch::launch_instance_form as fn(_, _, _, _) -> _;
    let _ = capabilities::get_capabilities as fn(_, _, _) -> _;
    let _ = stop::stop_instance as fn(_, _, _, _) -> _;
    let _ = list::list_instances_canonical_legacy as fn(_) -> _;
    let _ = list::list_instances_alias_legacy as fn(_) -> _;
    let _ = launch::launch_instance_legacy as fn(_, _, _, _) -> _;
    let _ = launch::launch_instance_form_legacy as fn(_, _, _, _) -> _;
    let _ = capabilities::get_capabilities_legacy as fn(_, _, _) -> _;
    let _ = stop::stop_instance_legacy as fn(_, _, _, _) -> _;
}
