// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::wildcard_imports, clippy::unwrap_used, clippy::too_many_lines)]

#[path = "unit/chunk_tests.rs"]
mod chunk_tests;
#[path = "unit/extract_tests.rs"]
mod extract_tests;
#[path = "unit/fetch_tests.rs"]
mod fetch_tests;
#[path = "unit/llm_tests.rs"]
mod llm_tests;

quench_test::main!();
