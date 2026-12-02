//! Tests of `artificer::gate`.

use artificer::config::Gate;
use std::time::Duration;

use artificer::config::Sandbox;
use artificer::gate::*;

#[quench_test::test]
fn counts_passed_tests_across_binaries() {
    let out = "running 3 tests\ntest result: ok. 3 passed; 0 failed\n\ntest result: ok. 12 passed; 0 failed; 1 ignored\ntest result: FAILED. 0 passed; 1 failed\n";
    assert_eq!(count_passed(out), 15);
}

#[quench_test::test]
fn warnings_are_dropped_so_the_error_shows() {
    let text = "warning: unused variable: `x`\n --> src/a.rs:1:1\n\nerror[E0425]: cannot find value `y`\n --> src/a.rs:2:1\n\nwarning: 1 warning emitted";
    let out = drop_warnings(text);
    assert!(out.contains("E0425") && !out.contains("unused variable"));
    let only_warnings = "warning: something\n";
    assert_eq!(drop_warnings(only_warnings), only_warnings);
}

#[quench_test::test]
fn trim_keeps_both_ends_and_respects_char_boundaries() {
    let text = format!("{}{}", "é".repeat(5000), "z".repeat(5000));
    let out = trim_output(&text, 100, 100);
    assert!(out.starts_with('é') && out.ends_with('z') && out.contains("bytes omitted"));
    assert_eq!(trim_output("short", 100, 100), "short");
}

#[quench_test::test]
async fn reports_the_failing_command_and_stops() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let gate = Gate {
        commands: vec![
            vec!["true".into()],
            vec!["sh".into(), "-c".into(), "echo boom >&2; exit 3".into()],
            vec!["false".into()],
        ],
        timeout_secs: 10,
        target_dir: None,
        memory_mb: 0,
        sandbox: Sandbox::Off,
        ..Gate::default()
    };
    let result = run(&gate, dir.path()).await.unwrap();
    assert!(!result.ok);
    assert_eq!(
        result.failed_command.as_deref(),
        Some("sh -c echo boom >&2; exit 3")
    );
    assert!(result.output.contains("boom"));
}

#[quench_test::test]
async fn times_out() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let gate = Gate {
        commands: vec![vec!["sleep".into(), "5".into()]],
        timeout_secs: 1,
        target_dir: None,
        memory_mb: 0,
        sandbox: Sandbox::Off,
        ..Gate::default()
    };
    assert!(
        run(&gate, dir.path())
            .await
            .unwrap()
            .output
            .contains("timed out")
    );
}

#[quench_test::test]
async fn a_command_cannot_take_more_memory_than_the_limit() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    // `head -c` into a shell variable: the shell has to hold all of it
    let hungry = "x=$(head -c 200000000 /dev/zero | tr '\\0' a); echo ${#x}";
    let mut gate = Gate {
        commands: vec![vec!["sh".into(), "-c".into(), hungry.into()]],
        timeout_secs: 60,
        target_dir: None,
        memory_mb: 32,
        sandbox: Sandbox::Off,
        ..Gate::default()
    };
    assert!(!run(&gate, dir.path()).await.unwrap().ok);
    gate.memory_mb = 0;
    assert!(run(&gate, dir.path()).await.unwrap().ok);
}

#[quench_test::test]
fn a_failed_allocation_is_explained() {
    let out = "memory allocation of 103079215080 bytes failed";
    assert!(memory_note(out, 16_384).contains("16384 MiB"));
    assert_eq!(memory_note(out, 0), "");
    assert_eq!(memory_note("assertion failed", 16_384), "");
}

#[quench_test::test]
async fn what_was_printed_before_the_time_ran_out_is_kept() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let mut gate = Gate {
        sandbox: Sandbox::Off,
        memory_mb: 0,
        timeout_secs: 1,
        ..Gate::default()
    };
    let script = "echo said; echo warned >&2; sleep 60 & echo $! > child; wait";
    let started = std::time::Instant::now();
    let ran = capture_partial(&gate, dir.path(), &["sh", "-c", script])
        .await
        .unwrap();
    assert!(started.elapsed() < Duration::from_secs(30));
    assert_eq!(
        (ran.output.as_str(), ran.stopped),
        ("warned\nsaid\n", Some(1))
    );
    let child = std::fs::read_to_string(dir.path().join("child")).unwrap();
    let stat = format!("/proc/{}/stat", child.trim());
    // gone, or dead and waiting to be collected
    let alive = || std::fs::read_to_string(&stat).is_ok_and(|s| !s.contains(") Z "));
    for _ in 0..100 {
        if !alive() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!alive());
    gate.timeout_secs = 60;
    let ran = capture_partial(&gate, dir.path(), &["sh", "-c", "echo done; exit 3"])
        .await
        .unwrap();
    assert_eq!((ran.output.as_str(), ran.stopped), ("done\n", None));
}

#[quench_test::test]
async fn a_timeout_also_stops_what_the_command_started() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let gate = Gate {
        sandbox: Sandbox::Off,
        memory_mb: 64,
        ..Gate::default()
    };
    let spec = artificer::sandbox::Confined::new(dir.path());
    let mut cmd = artificer::sandbox::confined(&gate, "sh", spec).unwrap();
    cmd.args(["-c", "sleep 60 & echo $! > child; wait"]);
    assert!(output_within(cmd, 1).await.unwrap().is_none());
    let child = std::fs::read_to_string(dir.path().join("child")).unwrap();
    let stat = format!("/proc/{}/stat", child.trim());
    // gone, or dead and waiting to be collected
    for _ in 0..100 {
        match std::fs::read_to_string(&stat) {
            Ok(s) if !s.contains(") Z ") => tokio::time::sleep(Duration::from_millis(20)).await,
            _ => return,
        }
    }
    panic!("the child of a timed out command is still running");
}
