// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::unwrap_used)]

#[path = "unit/device_tests.rs"]
mod device_tests;
#[path = "unit/otp_tests.rs"]
mod otp_tests;

quench_test::main!();
