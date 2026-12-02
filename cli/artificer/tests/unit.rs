// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code. What a test file
// does for the sake of readability (small helpers declared where they are used, strings built with `format!`, scripted
// models with async methods that never wait) is allowed here, as in the other tools.
#![allow(
    clippy::assert_is_empty,
    clippy::format_collect,
    clippy::format_push_string,
    clippy::items_after_statements,
    clippy::literal_string_with_formatting_args,
    clippy::missing_const_for_fn,
    clippy::needless_pass_by_value,
    clippy::unnecessary_debug_formatting,
    clippy::unused_async_trait_impl,
    clippy::wildcard_imports
)]

#[path = "unit/arbiter_tests.rs"]
mod arbiter_tests;
#[path = "unit/assistant_tests.rs"]
mod assistant_tests;
#[path = "unit/chat_choice_tests.rs"]
mod chat_choice_tests;
#[path = "unit/chat_tests.rs"]
mod chat_tests;
#[path = "unit/chat_ui_tests.rs"]
mod chat_ui_tests;
#[path = "unit/checks_tests.rs"]
mod checks_tests;
#[path = "unit/cli_tests.rs"]
mod cli_tests;
#[path = "unit/config_tests.rs"]
mod config_tests;
#[path = "unit/edits_tests.rs"]
mod edits_tests;
#[path = "unit/eval_tests.rs"]
mod eval_tests;
#[path = "unit/finalize_tests.rs"]
mod finalize_tests;
#[path = "unit/fixup_tests.rs"]
mod fixup_tests;
#[path = "unit/gate_tests.rs"]
mod gate_tests;
#[path = "unit/llm_tests.rs"]
mod llm_tests;
#[path = "unit/memory_tests.rs"]
mod memory_tests;
#[path = "unit/mixed_tests.rs"]
mod mixed_tests;
#[path = "unit/models_tests.rs"]
mod models_tests;
#[path = "unit/oracle_tests.rs"]
mod oracle_tests;
#[path = "unit/plan_tests.rs"]
mod plan_tests;
#[path = "unit/probe_tests.rs"]
mod probe_tests;
#[path = "unit/project_tests.rs"]
mod project_tests;
#[path = "unit/rederive_tests.rs"]
mod rederive_tests;
#[path = "unit/replay_tests.rs"]
mod replay_tests;
#[path = "unit/repo_tests.rs"]
mod repo_tests;
#[path = "unit/risk_tests.rs"]
mod risk_tests;
#[path = "unit/run_tests.rs"]
mod run_tests;
#[path = "unit/sandbox_tests.rs"]
mod sandbox_tests;
#[path = "unit/session_tests.rs"]
mod session_tests;
#[path = "unit/tdd_tests.rs"]
mod tdd_tests;
#[path = "unit/tui_tests.rs"]
mod tui_tests;

quench_test::main!();
