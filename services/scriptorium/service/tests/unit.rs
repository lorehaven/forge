#![allow(clippy::wildcard_imports, clippy::unwrap_used)]

#[path = "unit/devices_tests.rs"]
mod devices_tests;
#[path = "unit/epub_tests.rs"]
mod epub_tests;
#[path = "unit/progress_tests.rs"]
mod progress_tests;

quench_test::main!();
