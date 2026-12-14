// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::wildcard_imports)]

#[path = "support.rs"]
mod support;

#[path = "unit/app_config_tests.rs"]
mod app_config_tests;
#[path = "unit/backend_ollama_tests.rs"]
mod backend_ollama_tests;
#[path = "unit/backend_switchboard_tests.rs"]
mod backend_switchboard_tests;
#[path = "unit/backend_tests.rs"]
mod backend_tests;
#[path = "unit/backend_vllm_tests.rs"]
mod backend_vllm_tests;
#[path = "unit/caller_tests.rs"]
mod caller_tests;
#[path = "unit/engine_tools_tests.rs"]
mod engine_tools_tests;
#[path = "unit/executor_tests.rs"]
mod executor_tests;
#[path = "unit/model_mod_tests.rs"]
mod model_mod_tests;
#[path = "unit/run_tests.rs"]
mod run_tests;
#[path = "unit/switchboard_client_tests.rs"]
mod switchboard_client_tests;
#[path = "unit/validate_tests.rs"]
mod validate_tests;
#[path = "unit/vllm_client_tests.rs"]
mod vllm_client_tests;

quench_test::main!();
