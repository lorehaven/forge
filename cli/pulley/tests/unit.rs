// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::wildcard_imports, clippy::assert_is_empty)]

#[path = "unit/agent_tests.rs"]
mod agent_tests;
#[path = "unit/cli_tests.rs"]
mod cli_tests;
#[path = "unit/config_tests.rs"]
mod config_tests;
#[path = "unit/daemon_tests.rs"]
mod daemon_tests;
#[path = "unit/enroll_tests.rs"]
mod enroll_tests;
#[path = "unit/env_support.rs"]
mod env_support;
#[path = "unit/job_log_tests.rs"]
mod job_log_tests;
#[path = "unit/paths_tests.rs"]
mod paths_tests;
#[path = "unit/remote_tests.rs"]
mod remote_tests;
#[path = "unit/repl_tests.rs"]
mod repl_tests;
#[path = "unit/report_tests.rs"]
mod report_tests;
#[path = "unit/rsync_tests.rs"]
mod rsync_tests;
#[path = "unit/service_tests.rs"]
mod service_tests;
#[cfg(unix)]
#[path = "unit/service_unix_mod_tests.rs"]
mod service_unix_mod_tests;
#[cfg(unix)]
#[path = "unit/service_unix_runit_tests.rs"]
mod service_unix_runit_tests;
#[cfg(unix)]
#[path = "unit/service_unix_systemd_tests.rs"]
mod service_unix_systemd_tests;
#[path = "unit/source_tests.rs"]
mod source_tests;
#[path = "unit/status_tests.rs"]
mod status_tests;
#[path = "unit/update_tests.rs"]
mod update_tests;

/// Runs every test against a scratch `HOME`, set here before any test thread exists. Tests that drive the daemon write job
/// logs and run history under `~/.config/pulley`; without this they would land in the real home of whoever runs the tests.
fn main() {
    let home = std::env::temp_dir().join(format!("pulley-unit-home-{}", std::process::id()));
    std::fs::create_dir_all(&home).expect("scratch home");
    // Single-threaded here: no test has started yet.
    quench_core::env::set("HOME", &home);
    let status = quench_test::run_registered();
    let _ = std::fs::remove_dir_all(&home);
    std::process::exit(status);
}
