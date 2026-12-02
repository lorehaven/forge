//! Tests of `artificer::eval`.

use std::path::Path;

use artificer::eval::*;

/// TOML turns `\r` in a basic string into a real carriage return: a task that says `"\r\n"` reached the model as
/// quotes around invisible characters, and the requirement was lost in 10 of 11 runs.
#[quench_test::test]
fn shipped_task_prompts_contain_no_control_characters_in_quotes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("evals");
    let mut tasks = load_tasks(&root.join("tasks"), &[]).unwrap();
    assert!(tasks.len() >= 13);
    tasks.extend(load_tasks(&root.join("tasks-extra"), &[]).unwrap());
    for (task, _) in tasks {
        assert!(!task.prompt.contains(['\r', '\t']), "{}", task.id);
        assert!(!task.prompt.contains("\"\n\""), "{}", task.id);
    }
}

#[quench_test::test]
fn a_run_error_is_not_hidden_by_the_failed_check() {
    let why = || "acceptance: no `to_html`".to_string();
    assert_eq!(
        with_run_error("loop error: no valid plan", why()),
        "loop error: no valid plan; acceptance: no `to_html`"
    );
    assert!(with_run_error("task timed out", why()).starts_with("task timed out; "));
    assert_eq!(with_run_error("a step note", why()), why());
}

#[quench_test::test]
fn counts_models_tokens_and_replans_from_a_log() {
    let log = r#"{"at":1,"kind":"worker","data":{"model":"worker","tokens":100}}
{"at":2,"kind":"worker","data":{"model":"planner","tokens":50}}
{"at":3,"kind":"worker","data":{"model":"worker","tokens":10}}
{"at":4,"kind":"replan","data":{}}
{"at":5,"kind":"review-overruled","data":{}}
{"at":6,"kind":"tests-edited","data":{}}
{"at":7,"kind":"test-change","data":{"accepted":true}}
{"at":8,"kind":"test-change","data":{"accepted":false}}
{"at":9,"kind":"test-change","data":{"accepted":false}}
{"at":10,"kind":"tests-rederived","data":{"kept":true,"changed":[["1","2"],["3","4"]]}}
{"at":11,"kind":"tests-rederived","data":{"kept":false,"changed":[["1","2"]]}}
{"at":12,"kind":"characterized","data":{"tests":3,"dropped":9}}
not json
"#;
    assert_eq!(
        log_stats(log),
        LogStats {
            replans: 1,
            worker_attempts: 2,
            planner_attempts: 1,
            worker_tokens: 110,
            planner_tokens: 50,
            reviews_overruled: 1,
            tests_edited: 1,
            changes_accepted: 1,
            changes_refused: 2,
            rederived: 2,
            recorded: 3,
            recorded_dropped: 9,
        }
    );
}

#[quench_test::test]
fn the_shipped_tasks_parse_and_lib_tasks_have_acceptance_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("evals/tasks");
    let tasks = load_tasks(&dir, &[]).unwrap();
    assert!(tasks.len() >= 11);
    for (task, path) in tasks {
        assert!(!task.prompt.is_empty());
        assert!(
            !task.seed || path.join("seed/Cargo.toml").exists(),
            "{}: seed without a manifest",
            task.id
        );
        match task.kind.as_str() {
            "lib" => assert!(path.join("acceptance.rs").exists(), "{}", task.id),
            "bin" => assert!(!task.cli.is_empty(), "{}", task.id),
            other => panic!("{}: unknown kind {other}", task.id),
        }
    }
}

#[quench_test::test]
fn the_other_task_sets_parse_too() {
    for set in ["evals/tasks-extra", "evals/tasks-existing"] {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(set);
        let tasks = load_tasks(&dir, &[]).unwrap();
        assert!(tasks.len() >= 2, "{set}");
        for (task, path) in tasks {
            assert!(!task.prompt.is_empty());
            assert!(
                task.kind != "lib" || path.join("acceptance.rs").exists(),
                "{set}/{}",
                task.id
            );
            assert_eq!(
                task.seed,
                path.join("seed/Cargo.toml").exists(),
                "{}",
                task.id
            );
        }
    }
}
