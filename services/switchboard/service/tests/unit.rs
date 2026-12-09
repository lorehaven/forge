// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::wildcard_imports)]

#[path = "unit/env_support.rs"]
mod env_support;

#[path = "unit/routers_models_types_tests.rs"]
mod routers_models_types_tests;

#[path = "unit/routers_models_discovery_tests.rs"]
mod routers_models_discovery_tests;

#[path = "unit/routers_models_store_tests.rs"]
mod routers_models_store_tests;

#[path = "unit/routers_models_mod_impl_tests.rs"]
mod routers_models_mod_impl_tests;

#[path = "unit/routers_models_handlers_tests.rs"]
mod routers_models_handlers_tests;
#[path = "unit/routers_models_list_tests.rs"]
mod routers_models_list_tests;

#[path = "unit/routers_instances_types_tests.rs"]
mod routers_instances_types_tests;

#[path = "unit/routers_instances_kubernetes_backend_tests.rs"]
mod routers_instances_kubernetes_backend_tests;
#[path = "unit/routers_instances_kubernetes_tests.rs"]
mod routers_instances_kubernetes_tests;

#[path = "unit/routers_instances_reaper_tests.rs"]
mod routers_instances_reaper_tests;

#[path = "unit/routers_instances_stop_tests.rs"]
mod routers_instances_stop_tests;

#[path = "unit/routers_instances_launch_tests.rs"]
mod routers_instances_launch_tests;

#[path = "unit/routers_gpu_monitor_tests.rs"]
mod routers_gpu_monitor_tests;
#[path = "unit/routers_gpu_tests.rs"]
mod routers_gpu_tests;

#[path = "unit/routers_instances_mod_tests.rs"]
mod routers_instances_mod_tests;

#[path = "unit/routers_instances_mock_tests.rs"]
mod routers_instances_mock_tests;

#[path = "unit/routers_instances_native_tests.rs"]
mod routers_instances_native_tests;

#[path = "unit/routers_ui_pages_tests.rs"]
mod routers_ui_pages_tests;

#[path = "unit/routers_instances_capabilities_tests.rs"]
mod routers_instances_capabilities_tests;

#[path = "unit/client_tests.rs"]
mod client_tests;

quench_test::main!();

#[path = "unit/routers_instances_defaults_tests.rs"]
mod routers_instances_defaults_tests;
