//! Tests of `artificer::oracle`.

use artificer::cli::Case;
use artificer::config::Gate;

use artificer::oracle::*;

fn plain() -> Gate {
    Gate {
        sandbox: artificer::config::Sandbox::Off,
        memory_mb: 0,
        ..Gate::default()
    }
}

#[quench_test::test]
fn the_task_must_name_a_command_and_ask_for_an_equivalent() {
    assert_eq!(
        detect("check how does wc command work. i want you to create an equivalent of it")
            .as_deref(),
        Some("wc")
    );
    assert_eq!(
        detect("Build a clone of `sort` in Rust").as_deref(),
        Some("sort")
    );
    // a cue without a command, and a command word used as an ordinary word
    assert_eq!(detect("make an equivalent of the shell"), None);
    assert_eq!(
        detect("write a function to sort numbers, an equivalent of bubble sort"),
        None
    );
    // no cue: just using a command
    assert_eq!(detect("a program that calls the wc command"), None);
}

#[quench_test::test]
fn only_allowlisted_commands_resolve() {
    assert!(resolve("rm").is_none());
    assert!(resolve("sh").is_none());
    assert!(resolve("cat").is_some());
}

#[quench_test::test]
fn cases_that_could_leave_the_scratch_directory_are_dropped() {
    let case = |args: &[&str]| Case {
        args: args.iter().map(std::string::ToString::to_string).collect(),
        stdin: String::new(),
        stdout: None,
        stdout_contains: None,
        code: 0,
        stderr_contains: None,
        files: std::collections::BTreeMap::default(),
        either_stream: false,
    };
    let kept = safe_cases(&[
        case(&["a.txt"]),
        case(&["/etc/passwd"]),
        case(&["../x"]),
        case(&["-l"]),
    ]);
    assert_eq!(kept.len(), 2);
}

#[quench_test::test]
async fn differences_are_found_between_two_programs() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let (Some(cat), Some(tac)) = (resolve("cat"), resolve("tac")) else {
        return;
    };
    let same = Case {
        args: vec![],
        stdin: "a\n".into(),
        stdout: None,
        stdout_contains: None,
        code: 0,
        stderr_contains: None,
        files: std::collections::BTreeMap::default(),
        either_stream: false,
    };
    assert!(
        differences(
            &cat,
            &cat,
            dir.path(),
            std::slice::from_ref(&same),
            &plain()
        )
        .await
        .unwrap()
        .is_empty()
    );
    // `--help` text names the program, so it is not compared
    let help = Case {
        args: vec!["--help".into()],
        stdin: String::new(),
        ..same.clone()
    };
    assert!(
        differences(&cat, &tac, dir.path(), &[help], &plain())
            .await
            .unwrap()
            .is_empty()
    );
    // a single line reads the same backwards; two lines do not
    let two = Case {
        stdin: "a\nb\n".into(),
        ..same
    };
    let found = differences(&cat, &tac, dir.path(), &[two], &plain())
        .await
        .unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("real command prints"));
}
