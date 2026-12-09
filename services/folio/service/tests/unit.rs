// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::wildcard_imports, clippy::unwrap_used)]

#[path = "unit/authz_tests.rs"]
mod authz_tests;
#[path = "unit/upload_tests.rs"]
mod upload_tests;

quench_test::main!();
