// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::unwrap_used, clippy::assert_is_empty)]

#[path = "unit/wire_tests.rs"]
mod wire_tests;

quench_test::main!();
