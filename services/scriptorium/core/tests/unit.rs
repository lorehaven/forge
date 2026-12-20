// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::wildcard_imports, clippy::unwrap_used)]

#[path = "unit/device_tests.rs"]
mod device_tests;
#[path = "unit/library_tests.rs"]
mod library_tests;
#[path = "unit/lookup_tests.rs"]
mod lookup_tests;
#[path = "unit/model_tests.rs"]
mod model_tests;
#[path = "unit/offline_tests.rs"]
mod offline_tests;
#[path = "unit/opf_tests.rs"]
mod opf_tests;
#[path = "unit/query_tests.rs"]
mod query_tests;
#[path = "unit/reader_tests.rs"]
mod reader_tests;

quench_test::main!();
