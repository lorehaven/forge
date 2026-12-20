// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(
    clippy::wildcard_imports,
    clippy::similar_names,
    clippy::assert_is_empty,
    clippy::cloned_ref_to_slice_refs
)]

#[path = "integration/support.rs"]
mod support;

#[path = "integration/devices_tests.rs"]
mod devices_tests;
#[path = "integration/library_tests.rs"]
mod library_tests;

quench_test::main!();
