// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::wildcard_imports)]

#[path = "unit/config_tests.rs"]
mod config_tests;
#[path = "unit/schema_db_tests.rs"]
mod schema_db_tests;
#[path = "unit/schema_tests.rs"]
mod schema_tests;

quench_test::main!();
