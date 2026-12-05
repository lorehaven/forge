// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::wildcard_imports)]

#[path = "support.rs"]
mod support;

#[path = "unit/api_tests.rs"]
mod api_tests;
#[path = "unit/authz_tests.rs"]
mod authz_tests;
#[path = "unit/browse_tests.rs"]
mod browse_tests;
#[path = "unit/client_tests.rs"]
mod client_tests;
#[path = "unit/cluster_actions_tests.rs"]
mod cluster_actions_tests;
#[path = "unit/cluster_kube_tests.rs"]
mod cluster_kube_tests;
#[path = "unit/db_tests.rs"]
mod db_tests;
#[path = "unit/deployments_api_tests.rs"]
mod deployments_api_tests;
#[path = "unit/deployments_tests.rs"]
mod deployments_tests;
#[path = "unit/exec_tests.rs"]
mod exec_tests;
#[path = "../../../../cli/riveter/tests/support/fake_cluster.rs"]
mod fake_cluster;
#[path = "unit/kubectl_tests.rs"]
mod kubectl_tests;
#[path = "unit/local_executor_tests.rs"]
mod local_executor_tests;
#[path = "unit/operations_api_tests.rs"]
mod operations_api_tests;
#[path = "unit/planner_tests.rs"]
mod planner_tests;
#[path = "unit/pulley_api_tests.rs"]
mod pulley_api_tests;
#[path = "unit/reconciler_tests.rs"]
mod reconciler_tests;
#[path = "unit/resources_api_tests.rs"]
mod resources_api_tests;
#[path = "unit/resources_tests.rs"]
mod resources_tests;
#[path = "unit/settings_tests.rs"]
mod settings_tests;
#[path = "unit/simulate_tests.rs"]
mod simulate_tests;
#[path = "unit/steps_tests.rs"]
mod steps_tests;
#[path = "unit/targets_api_tests.rs"]
mod targets_api_tests;

quench_test::main!();
