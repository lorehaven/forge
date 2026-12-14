use pulley::agent::AgentConfig;
use pulley::config::Config;
use pulley::remote::{Device, execute};
use pulley::update::{installed_by_cargo, is_newer, printed_version, searched_version, set_aside};
use pulley_wire::{Allow, Command, kinds};
use quench_core::tmp::TempDir;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[quench_test::test]
fn versions_compare_by_number_and_garbage_is_never_newer() {
    assert!(is_newer("0.1.23", "0.1.22"));
    assert!(is_newer("0.10.0", "0.9.9"), "by number, not by text");
    assert!(is_newer("1.0.0", "0.99.99"));
    assert!(!is_newer("0.1.22", "0.1.22"));
    assert!(!is_newer("0.1.21", "0.1.22"), "never back to an older one");
    assert!(!is_newer("latest", "0.1.0"));
    assert!(!is_newer("1.2", "0.1.0"));
}

#[quench_test::test]
fn the_registry_version_is_read_from_cargo_search() {
    let output =
        "pulley = \"0.1.23\"    # rsync-backed backup and sync jobs\n... and 2 crates more\n";
    assert_eq!(searched_version(output).as_deref(), Some("0.1.23"));
    assert_eq!(
        searched_version("pulley-wire = \"0.1.0\"    # wire\n"),
        None,
        "another crate"
    );
    assert_eq!(searched_version(""), None);
}

#[quench_test::test]
fn the_installed_version_is_read_from_its_version_line() {
    assert_eq!(
        printed_version("pulley 0.1.23\n").as_deref(),
        Some("0.1.23")
    );
    assert_eq!(printed_version("something else"), None);
}

#[quench_test::test]
fn only_a_pulley_in_cargos_bin_directory_updates_itself() {
    let cargo = TempDir::new().unwrap();
    let elsewhere = TempDir::new().unwrap();
    assert!(installed_by_cargo(
        &cargo.path().join("pulley"),
        cargo.path()
    ));
    assert!(!installed_by_cargo(
        &elsewhere.path().join("pulley"),
        cargo.path()
    ));
    let program = cargo.path().join(if cfg!(windows) {
        "pulley.exe"
    } else {
        "pulley"
    });
    assert_eq!(
        set_aside(&program).parent(),
        Some(cargo.path()),
        "moved aside in place"
    );
    assert_ne!(set_aside(&program), program);
}

fn device(allow: Allow) -> Device {
    Device::new(
        AgentConfig {
            server: "https://h".into(),
            device: "nas".into(),
            key: "pdk_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into(),
            allow,
        },
        Ok(Config { jobs: Vec::new() }),
    )
}

#[quench_test::test]
fn an_update_needs_its_own_permission() {
    let update = Command {
        id: "u1".into(),
        kind: kinds::UPDATE.into(),
        ..Command::default()
    };
    let runs_everything_else = device(Allow {
        run: true,
        config: true,
        ..Allow::default()
    });
    let error = execute(&update, &runs_everything_else, &mut |_| {}).unwrap_err();
    assert!(error.contains("[allow] update"), "{error}");
}

#[quench_test::test]
fn the_workers_stop_for_a_restart_and_start_again_when_it_fails() {
    let here = Arc::new(device(Allow::default()));
    let watched = Arc::clone(&here);
    std::thread::spawn(move || {
        let _ = pulley::daemon::supervise(
            &watched,
            Duration::from_millis(10),
            &|_| pulley::source::Availability::Ready,
            &|_| Ok(()),
        );
    });
    let wait_for = |done: &dyn Fn() -> bool| {
        let until = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < until, "timed out");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    here.restart_as("/nowhere/pulley".into());
    // As `restart_after_update` waits: the idle flag is process-wide, so another test's sync may still be running.
    wait_for(&|| here.is_parked() && pulley::daemon::idle());
    here.resume();
    wait_for(&|| !here.is_parked());
}
