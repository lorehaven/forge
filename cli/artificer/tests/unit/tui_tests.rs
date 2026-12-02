//! Tests of `artificer::tui`.

use artificer::skin::Skin;
use quench_serde::Value;

use artificer::tui::*;
use quench_serde::json;

fn ev(kind: &str, data: Value) -> Value {
    json!({ "at": 100, "kind": kind, "data": data })
}

#[quench_test::test]
fn steps_follow_the_events_and_a_replan_keeps_finished_work() {
    let mut app = App::default();
    app.apply(&ev("start", json!({ "task": "build a calculator" })));
    app.apply(&ev(
        "plan",
        json!({ "steps": [{ "title": "tokenizer" }, { "title": "parser" }] }),
    ));
    app.apply(&ev("step-start", json!({ "title": "tokenizer" })));
    app.apply(&ev(
        "worker",
        json!({ "attempt": 2, "model": "planner", "tokens": 50, "reply": "edit" }),
    ));
    assert_eq!(
        (app.steps[0].state, app.steps[0].attempts),
        (StepState::Running, 2)
    );
    app.apply(&ev(
        "step-done",
        json!({ "title": "tokenizer", "attempts": 2 }),
    ));
    app.apply(&ev("step-start", json!({ "title": "parser" })));
    app.apply(&ev(
        "step-failed",
        json!({ "title": "parser", "attempts": 4, "why": "borrow error" }),
    ));
    assert_eq!(app.steps[1].state, StepState::Failed);
    app.apply(&ev(
        "replan",
        json!({ "steps": [{ "title": "parser (smaller)" }] }),
    ));
    let states: Vec<_> = app
        .steps
        .iter()
        .map(|s| (s.title.as_str(), s.state))
        .collect();
    assert_eq!(
        states,
        vec![
            ("tokenizer", StepState::Done),
            ("parser (smaller)", StepState::Pending)
        ]
    );
    assert_eq!(app.tokens, 50);
    app.apply(&ev("end", json!({ "ok": true, "tests": 12, "gaps": [] })));
    assert_eq!(app.finished, Some((true, 12, vec![])));
}

#[quench_test::test]
fn failed_tests_of_features_together_count_as_things_to_check() {
    let mut app = App::default();
    app.apply(&ev(
        "end",
        json!({ "ok": true, "tests": 3, "gaps": [], "warnings": ["a"], "mixed": ["b", "c"] }),
    ));
    assert_eq!(app.to_check, 3);
}

#[quench_test::test]
fn the_screen_renders_steps_and_status() {
    let mut app = App::default();
    app.apply(&ev("start", json!({ "task": "word counter" })));
    app.apply(&ev(
        "plan",
        json!({ "steps": [{ "title": "count words" }] }),
    ));
    app.apply(&ev(
        "stage",
        json!({ "stage": "work", "detail": "attempt 1/4 by worker" }),
    ));
    app.apply(&ev("gate", json!({ "ok": false, "command": "cargo test", "output": "assertion failed: left == right" })));
    let screen: String = frame(&app, &Skin::detect(), 100, 30)
        .iter()
        .map(forge_tui::Line::plain)
        .collect::<Vec<_>>()
        .join("\n");
    for needle in [
        "word counter",
        "count words",
        "attempt 1/4 by worker",
        "assertion failed",
    ] {
        assert!(screen.contains(needle), "missing {needle:?}");
    }
}
