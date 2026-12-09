// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::wildcard_imports, clippy::unwrap_used, clippy::too_many_lines)]

#[path = "unit/content_tests.rs"]
mod content_tests;
#[path = "unit/days_tests.rs"]
mod days_tests;
#[path = "unit/exam_tests.rs"]
mod exam_tests;
#[path = "unit/mindmap_tests.rs"]
mod mindmap_tests;
#[path = "unit/prompts_tests.rs"]
mod prompts_tests;
#[path = "unit/schedule_tests.rs"]
mod schedule_tests;
#[path = "unit/text_tests.rs"]
mod text_tests;

quench_test::main!();
