//! The whole pipeline against a scripted fake model server: no GPU, but real `cargo` builds and tests of a real (tiny)
//! project. The fake answers by looking at which role's system prompt it receives.
// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code. What a test file
// does for the sake of readability (small helpers declared where they are used, strings built with `format!`, scripted
// models with async methods that never wait) is allowed here, as in the other tools.
#![allow(
    clippy::assert_is_empty,
    clippy::format_collect,
    clippy::format_push_string,
    clippy::items_after_statements,
    clippy::literal_string_with_formatting_args,
    clippy::missing_const_for_fn,
    clippy::needless_pass_by_value,
    clippy::unnecessary_debug_formatting,
    clippy::unused_async_trait_impl,
    clippy::wildcard_imports
)]

use artificer::config::Config;
use artificer::run::{self, Options, Source};
use quench_serde::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// What the fake model says, by role; `worker` answers per call number so a test can script a failure first.
struct Script {
    plan: Value,
    /// Per call: the first test file the planner writes, then (after a dispute) the next ones; the last repeats.
    tests: Vec<String>,
    dispute: Value,
    /// The requirements the planner extracts and, per requirement, the final review's `covered` flag.
    requirements: Vec<(String, bool)>,
    worker: Vec<String>,
    calls: Mutex<Vec<(String, usize)>>,
}

fn serve(script: Arc<Script>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let script = script.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut length = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(v) = line.to_lowercase().strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; length];
                reader.read_exact(&mut body).unwrap();
                let request: Value = quench_serde::json::from_slice(&body).unwrap_or(Value::Null);
                let system = request["messages"][0]["content"]
                    .as_str()
                    .unwrap_or("")
                    .to_string();
                // the second look at a failed mixed test: the scripted one agrees with the tests named `c01_`
                let content = if system.starts_with("A test of a Rust library failed") {
                    let asked = request["messages"][1]["content"].as_str().unwrap_or("");
                    let right =
                        asked.contains("fn c01_") && asked.contains("What the test run said");
                    json!({ "reasoning": "worked out", "test_is_right": right }).to_string()
                } else {
                    answer(&script, &system)
                };
                // `CUT:` in front of a scripted reply: the model ran into its length limit
                let cut = content
                    .strip_prefix("```rust\nCUT:")
                    .map(|rest| format!("```rust\n{rest}"));
                let finish = if cut.is_some() { "length" } else { "stop" };
                let content = cut.unwrap_or(content);
                let reply = json!({
                    "choices": [{ "message": { "content": content }, "finish_reason": finish }],
                    "usage": { "prompt_tokens": 10, "completion_tokens": 20 }
                })
                .to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                    reply.len()
                );
            });
        }
    });
    port
}

#[allow(clippy::too_many_lines)]
fn answer(script: &Script, system: &str) -> String {
    let role = if system.starts_with("You are the planner") {
        "plan"
    } else if system.starts_with("You write the acceptance tests") {
        "tests"
    } else if system.starts_with("You write characterization tests") {
        "characterize"
    } else if system.starts_with("A task is about to change a project") {
        "changed"
    } else if system.starts_with("You are a careful software engineer") {
        "worker"
    } else if system.starts_with("You are the final reviewer") {
        "final"
    } else if system.starts_with("List the distinct requirements") {
        "requirements"
    } else if system.starts_with("You check a plan against the requirements") {
        "coverage"
    } else if system.starts_with("You check a plan for a change") {
        "coupled"
    } else if system.starts_with("You check a finished software project") {
        "checklist"
    } else if system.starts_with("You judge a change") {
        "judge"
    } else if system.starts_with("A test written from a plan fails") {
        "dispute"
    } else if system.starts_with("You write the README") {
        "readme"
    } else if system.starts_with("You work out expected values") {
        "derive"
    } else if system.starts_with("Two people worked out") {
        "decide"
    } else if system.starts_with("You write edge-case probes") {
        "probe"
    } else if system.starts_with("You turn a task description into") {
        "smoke"
    } else if system.starts_with("You write tests that check a finished Rust library") {
        "mixed"
    } else if system.starts_with("Write ONE general lesson") {
        "lesson"
    } else {
        "other"
    };
    let n = {
        let mut calls = script.calls.lock().unwrap();
        let n = calls.iter().filter(|(r, _)| r == role).count();
        calls.push((role.to_string(), n));
        n
    };
    match role {
        // `dispute.later_plan` scripts every plan after the first and its revision
        "plan" if n >= 2 && !script.dispute["later_plan"].is_null() => script.dispute["later_plan"].to_string(),
        "plan" => script.plan.to_string(),
        "tests" => format!(
            "```rust\n{}```",
            script.tests[n.min(script.tests.len() - 1)]
        ),
        "dispute" => script.dispute.to_string(),
        // `dispute.groups` scripts the steps that cannot compile apart
        "coupled" => json!({ "groups": script.dispute["groups"].clone() }).to_string(),
        "changed" => json!({ "changed": [script.dispute["changed"].as_str().unwrap_or("")] }).to_string(),
        // `dispute.characterization` scripts the tests of today's behaviour
        "characterize" => format!("```rust\n{}```", script.dispute["characterization"].as_str().unwrap_or("")),
        // `dispute.verdict` scripts the judge of changed expectations; it approves unless told otherwise
        "judge" => json!({ "checks": [{ "assertion": 1, "reason": "scripted", "verdict": script.dispute["verdict"].as_str().unwrap_or("new") }] }).to_string(),
        "requirements" => json!({ "requirements": script.requirements.iter().map(|r| r.0.clone()).collect::<Vec<_>>() }).to_string(),
        "coverage" => json!({
            "coverage": script.requirements.iter().enumerate().map(|(i, (_, covered))| json!({
                "requirement": i + 1, "step": i32::from(*covered)
            })).collect::<Vec<_>>()
        })
        .to_string(),
        "checklist" => json!({
            "checks": script.requirements.iter().map(|(r, covered)| json!({
                "requirement": r, "verdict": covered, "unshown": "", "shown_by": if *covered { script.dispute["evidence"].as_str().unwrap_or("double") } else { "" }
            })).collect::<Vec<_>>()
        })
        .to_string(),
        // `dispute.answers` scripts the second working-out of expected values, `dispute.correct` the decision
        "derive" => json!({ "answers": script.dispute["answers"] }).to_string(),
        "decide" => json!({ "working": "scripted", "correct": script.dispute["correct"].as_str().unwrap_or("neither") }).to_string(),
        // `dispute.probe` scripts the edge-case probe of a library
        "probe" => format!("```rust\n{}```", script.dispute["probe"].as_str().unwrap_or("")),
        // `dispute.smoke` scripts the example runs of a finished program
        "smoke" => json!({ "cases": script.dispute["smoke"] }).to_string(),
        "mixed" => format!(
            "```rust\n{}```",
            script.dispute["mixed"].as_str().unwrap_or("")
        ),
        "worker" => {
            let mut text = script.worker[n.min(script.worker.len() - 1)].clone();
            // `PERSON:<path>=<line>\n` in front of a reply: someone writes that file while the model "thinks"
            while let Some((write, rest)) = text.strip_prefix("PERSON:").and_then(|r| r.split_once('\n')) {
                let (path, line) = write.split_once('=').unwrap();
                std::fs::write(path, format!("{line}\n")).unwrap();
                text = rest.to_string();
            }
            // `SLEEP:<ms>\n` in front of a scripted reply makes the fake model slow
            match text.strip_prefix("SLEEP:").and_then(|r| r.split_once('\n')) {
                Some((ms, rest)) => {
                    std::thread::sleep(std::time::Duration::from_millis(ms.parse().unwrap_or(0)));
                    rest.to_string()
                }
                None => text,
            }
        }
        "final" => json!({ "complete": true, "gaps": [] }).to_string(),
        "readme" => "```markdown\n# demo\n\nA tiny library.\n```".to_string(),
        "lesson" => {
            "Return the value with a plain expression instead of a statement ending in a semicolon."
                .to_string()
        }
        _ => "{}".to_string(),
    }
}

fn config(port: u16, target: &std::path::Path) -> Config {
    quench_serde::toml::from_str(&format!(
        r#"
[models.planner]
url = "http://127.0.0.1:{port}/v1"
model = "planner"
[models.worker]
url = "http://127.0.0.1:{port}/v1"
model = "worker"
[gate]
commands = [["cargo", "test", "--quiet"]]
target_dir = "{}"
timeout_secs = 300
sandbox = "{}"
[limits]
retries_per_step = 2
replans = 0
[pipeline]
# on by default; the tests of that stage switch it on again
mixed_tests = false
"#,
        target.display(),
        // where bubblewrap cannot work (the CI runner) the tests run unconfined, without the warning `auto` adds to
        // every report, which the assertions on warnings and verdicts do not expect
        if artificer::sandbox::available().bwrap {
            "auto"
        } else {
            "off"
        }
    ))
    .unwrap()
}

fn plan_for(api: &str, behaviors: &[&str]) -> Value {
    json!({
        "summary": "A tiny doubling library.",
        "steps": [{
            "title": "Implement double",
            "files": ["src/lib.rs"],
            "context_files": [],
            "instructions": "Add a function that doubles a number.",
            "behaviors": behaviors,
            "public_api": [api],
            "size_estimate": 5
        }]
    })
}

fn block(body: &str) -> String {
    format!("src/lib.rs\n<<<<<<< SEARCH\n=======\n{body}>>>>>>> REPLACE\n")
}

const TESTS: &str = "use demo::double;\n\n#[test]\nfn doubles() {\n    assert_eq!(double(4), 8);\n    assert_eq!(double(-3), -6);\n}\n\n#[test]\nfn zero() {\n    assert_eq!(double(0), 0);\n}\n";

fn scaffold(dir: &std::path::Path) {
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/lib.rs"), "").unwrap();
}

/// A wrong first attempt, then a right one: the failure goes back to the worker and the step passes on attempt 2.
#[quench_test::test]
async fn the_pipeline_retries_a_failing_step_then_finishes_with_readme_and_report() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let script = Arc::new(Script {
        plan: plan_for(
            "pub fn double(n: i32) -> i32",
            &["double(4) is 8", "double(-3) is -6", "double(0) is 0"],
        ),
        tests: vec![TESTS.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "" }),
        requirements: Vec::new(),
        worker: vec![
            block("pub fn double(n: i32) -> i32 {\n    n + n + 1\n}\n"), // wrong
            block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n"),
        ],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script.clone());
    let cfg = config(port, &root.path().join("target"));
    let memory = root.path().join("memory");
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "A library with a double function.".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: Some(memory.clone()),
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();

    assert!(report.ok, "{report:?}");
    assert_eq!(report.steps.len(), 1);
    assert_eq!(report.steps[0].attempts, 2, "the first attempt was wrong");
    assert!(
        report.tests_passed >= 2,
        "the planner's two tests ran: {}",
        report.tests_passed
    );
    assert!(report.readme && project.join("README.md").exists());
    assert!(
        project.join("tests").read_dir().unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("s01_"))
    );
    assert!(
        std::fs::read_to_string(project.join("src/lib.rs"))
            .unwrap()
            .contains("n * 2")
    );
    assert!(
        std::fs::read_to_string(&report.report_file)
            .unwrap()
            .contains("Implement double")
    );

    // the planner wrote the tests exactly once and the worker was asked twice
    let calls = script.calls.lock().unwrap().clone();
    let count = |role: &str| calls.iter().filter(|(r, _)| r == role).count();
    assert_eq!((count("plan"), count("tests"), count("worker")), (1, 1, 2));

    // the retry produced a lesson, filed under the compiler/test failure it came from
    let lessons = std::fs::read_to_string(memory.join("_global.jsonl")).unwrap();
    assert!(lessons.contains("plain expression"), "{lessons}");

    // and the log tells the story
    let log = std::fs::read_to_string(&report.log).unwrap();
    for kind in [
        "start",
        "plan",
        "tests",
        "gate",
        "step-done",
        "final-review",
        "lesson",
        "end",
    ] {
        assert!(
            log.contains(&format!("\"kind\":\"{kind}\"")),
            "no {kind} event"
        );
    }
}

/// The planner's first test file is wrong (`double(4) == 9`). The coder says so with `TEST-BUG:` instead of special-casing,
/// the planner agrees, writes corrected tests, and the next attempt passes.
#[quench_test::test]
async fn a_reported_test_bug_goes_to_a_dispute_and_the_tests_are_rewritten() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let wrong = "use demo::double;\n\n#[test]\nfn doubles() {\n    assert_eq!(double(4), 9);\n}\n";
    let script = Arc::new(Script {
        plan: plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]),
        tests: vec![wrong.to_string(), TESTS.to_string()],
        dispute: json!({ "test_is_wrong": true, "reason": "double(4) is 8, not 9.", "corrected_behaviors": ["double(4) is 8", "double(-3) is -6"] }),
        requirements: Vec::new(),
        worker: vec![
            "TEST-BUG: doubles: the specification says double(4) is 8, the test expects 9"
                .to_string(),
            block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n"),
        ],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script.clone());
    let mut cfg = config(port, &root.path().join("target"));
    cfg.pipeline.coder_owns_tests = false; // the dispute path is the read-only-tests behaviour
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "A library with a double function.".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(report.ok, "{report:?}");
    let calls = script.calls.lock().unwrap().clone();
    let count = |role: &str| calls.iter().filter(|(r, _)| r == role).count();
    assert_eq!(
        (count("tests"), count("dispute"), count("worker")),
        (2, 1, 2)
    );
    let src = std::fs::read_to_string(project.join("src/lib.rs")).unwrap();
    assert!(
        src.contains("n * 2") && !src.contains("== 4"),
        "the code is the plain implementation, not a special case: {src}"
    );
    let test_file = std::fs::read_dir(project.join("tests"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(
        !std::fs::read_to_string(test_file).unwrap().contains('9'),
        "the wrong test was replaced"
    );
}

/// The coder owns the tests: a wrong expectation is corrected by the coder itself, in the same reply as the code, with no
/// dispute and no regenerated test file.
#[quench_test::test]
async fn the_coder_fixes_a_wrong_test_itself() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let wrong = "use demo::double;\n\n#[test]\nfn doubles() {\n    assert_eq!(double(4), 9);\n}\n";
    let fix = "tests/s01_implement_double.rs\n<<<<<<< SEARCH\n    assert_eq!(double(4), 9);\n=======\n    assert_eq!(double(4), 8);\n>>>>>>> REPLACE\n";
    let script = Arc::new(Script {
        plan: plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]),
        tests: vec![wrong.to_string()],
        dispute: json!({ "test_is_wrong": true, "reason": "unused" }),
        requirements: Vec::new(),
        worker: vec![format!(
            "{fix}{}",
            block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n")
        )],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script.clone());
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "double".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(report.ok, "{report:?}");
    assert_eq!(
        report.steps[0].attempts, 1,
        "fixed and passing in one attempt"
    );
    let calls = script.calls.lock().unwrap().clone();
    let count = |role: &str| calls.iter().filter(|(r, _)| r == role).count();
    assert_eq!(
        (count("tests"), count("dispute"), count("worker")),
        (1, 0, 1),
        "no dispute, no regenerated tests"
    );
    let test = std::fs::read_to_string(project.join("tests/s01_implement_double.rs")).unwrap();
    assert!(
        test.contains("double(4), 8") && !test.contains("double(4), 9"),
        "the test was corrected in place: {test}"
    );
    assert!(
        std::fs::read_to_string(&report.log)
            .unwrap()
            .contains("\"kind\":\"tests-edited\"")
    );
    // the judge approved the correction: it is listed, and the result is plainly done
    assert_eq!(report.verdict(), "done", "{report:?}");
    assert!(
        report.approved.len() == 1 && report.approved[0].contains("double(4),9"),
        "{:?}",
        report.approved
    );
    assert!(read(report.report_file).contains("Test expectations changed"));
}

/// Owning the tests is not a licence to weaken them: dropping an assertion is refused, the test file is restored, and the
/// next attempt (which does not touch the tests) passes.
#[quench_test::test]
async fn weakening_a_test_is_refused_and_undone() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let drop_assertion = "tests/s01_implement_double.rs\n<<<<<<< SEARCH\n    assert_eq!(double(-3), -6);\n=======\n>>>>>>> REPLACE\n";
    let code = block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n");
    let script = Arc::new(Script {
        plan: plan_for(
            "pub fn double(n: i32) -> i32",
            &["double(4) is 8", "double(-3) is -6"],
        ),
        tests: vec![TESTS.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "" }),
        requirements: Vec::new(),
        worker: vec![format!("{drop_assertion}{code}"), code.clone()],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script.clone());
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "double".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(report.ok, "{report:?}");
    assert_eq!(
        report.steps[0].attempts, 2,
        "the first attempt weakened the tests and was refused"
    );
    let test = std::fs::read_to_string(project.join("tests/s01_implement_double.rs")).unwrap();
    assert!(
        test.contains("double(-3), -6"),
        "the dropped assertion was restored: {test}"
    );
    assert!(
        std::fs::read_to_string(&report.log)
            .unwrap()
            .contains("tests-edit-refused")
    );
}

/// The task's requirements become a checklist: one is covered by a real function, one is not, and the report says so.
#[quench_test::test]
async fn an_uncovered_requirement_is_reported_as_an_open_gap() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let script = Arc::new(Script {
        plan: plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]),
        tests: vec![TESTS.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "" }),
        requirements: vec![
            ("A function double that doubles a number.".to_string(), true),
            ("A function halve that halves a number.".to_string(), false),
        ],
        worker: vec![block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n")],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script.clone());
    let mut cfg = config(port, &root.path().join("target"));
    cfg.pipeline.finish_rounds = 0; // report the gap, do not try to close it
    // other runs have taken the names of the coming seconds: this one must not write into theirs
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    for secs in now..now + 600 {
        std::fs::create_dir_all(root.path().join(format!("run/runs/r{secs}"))).unwrap();
    }
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "double and halve".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(report.ok, "the product passes its tests: {report:?}");
    assert_eq!(report.gaps.len(), 1, "{:?}", report.gaps);
    assert!(report.gaps[0].contains("halve"), "{:?}", report.gaps);
    let log = std::fs::read_to_string(&report.log).unwrap();
    assert!(log.contains("\"kind\":\"requirements\"") && log.contains("halves a number"));
    // the plan was checked against the checklist before any code was written, and rewritten once for the missing requirement
    assert!(
        log.contains("\"kind\":\"plan-coverage\"") && log.contains("\"kind\":\"plan-revised\"")
    );
    let calls = script.calls.lock().unwrap().clone();
    assert_eq!(
        calls.iter().filter(|(r, _)| r == "plan").count(),
        2,
        "the plan, then the revised plan"
    );
    let report_md = std::fs::read_to_string(&report.report_file).unwrap();
    assert!(report_md.contains("Open gaps") && report_md.contains("halve"));
    // the reviewer's answers are kept, so that a gap can be traced
    let review: Value = log
        .lines()
        .map(|l| quench_serde::json::from_str::<Value>(l).unwrap())
        .find(|e| e["kind"] == "final-review")
        .unwrap();
    let answers: Vec<(Value, Value)> = review["data"]["answers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| (a["verdict"].clone(), a["evidence_found"].clone()))
        .collect();
    assert_eq!(
        answers,
        vec![(json!(true), json!(true)), (json!(false), json!(false))]
    );
    let own = report.log.parent().unwrap().file_name().unwrap();
    assert!(own.to_string_lossy().ends_with("-2"), "{own:?}");
}

/// The reviewer reads the test files whole, so a line of them that is no assertion is evidence too.
#[quench_test::test]
async fn a_line_of_a_test_file_counts_as_the_reviewers_evidence() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let tests = format!(
        "{TESTS}\n#[test]\nfn prints() {{\n    let _ = format!(\"{{:?}}\", only_here_marker());\n}}\n\nfn only_here_marker() -> i32 {{\n    1\n}}\n"
    );
    let script = Arc::new(Script {
        plan: plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]),
        tests: vec![tests],
        dispute: json!({ "test_is_wrong": false, "reason": "", "evidence": "let _ = format!(\"{:?}\", only_here_marker());" }),
        requirements: vec![("The marker can be printed.".to_string(), true)],
        worker: vec![block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n")],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script.clone());
    let mut cfg = config(port, &root.path().join("target"));
    cfg.pipeline.finish_rounds = 0;
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "double".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(report.ok, "{report:?}");
    // no test name holds the line, and neither does the code outline: only the test file's text does
    assert!(report.gaps.is_empty(), "{:?}", report.gaps);
}

/// When no plan can be made for what the final review found missing, the run ends with the gap reported, and the log says
/// why there was no plan.
#[quench_test::test]
async fn a_follow_up_plan_that_fails_is_logged_with_its_reason() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let script = Arc::new(Script {
        plan: plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]),
        tests: vec![TESTS.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "", "later_plan": { "summary": "nothing", "steps": [] } }),
        requirements: vec![
            ("A function double that doubles a number.".to_string(), true),
            ("A function halve that halves a number.".to_string(), false),
        ],
        worker: vec![block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n")],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script.clone());
    let mut cfg = config(port, &root.path().join("target"));
    cfg.pipeline.finish_rounds = 1;
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "double and halve".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(report.ok, "the product so far stands: {report:?}");
    assert_eq!(report.gaps.len(), 1, "{:?}", report.gaps);
    let failed: Vec<Value> = std::fs::read_to_string(&report.log)
        .unwrap()
        .lines()
        .map(|l| quench_serde::json::from_str::<Value>(l).unwrap())
        .filter(|e| e["kind"] == "replan-failed")
        .collect();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0]["data"]["after"], "final-review");
    let error = failed[0]["data"]["error"].as_str().unwrap();
    assert!(error.contains("did not produce a valid plan"), "{error}");
}

/// A plan that edits Cargo.toml is risky: the pipeline asks first. "No" leaves the project exactly as it was; "yes" runs it.
#[quench_test::test]
async fn a_risky_plan_waits_for_an_answer() {
    for answer in [false, true] {
        let root = quench_core::tmp::TempDir::new().unwrap();
        let project = root.path().join("demo");
        scaffold(&project);
        let mut plan = plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]);
        plan["steps"][0]["files"] = json!(["Cargo.toml", "src/lib.rs"]);
        let script = Arc::new(Script {
            plan,
            tests: vec![TESTS.to_string()],
            dispute: json!({ "test_is_wrong": false, "reason": "" }),
            requirements: Vec::new(),
            worker: vec![block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n")],
            calls: Mutex::new(Vec::new()),
        });
        let port = serve(script.clone());
        let cfg = config(port, &root.path().join("target"));
        let (ask, mut asked) = tokio::sync::mpsc::unbounded_channel::<run::Approval>();
        let questions = tokio::spawn(async move {
            let q = asked.recv().await.expect("the pipeline asks");
            let reasons = q.reasons.clone();
            q.reply.send(answer).unwrap();
            reasons
        });
        let report = run::run(
            &cfg,
            Options {
                source: Source::Plain(project.clone()),
                task: "double".into(),
                run_dir: root.path().join("run"),
                events: None,
                memory_dir: None,
                cancel: None,
                approve: Some(ask),
            },
        )
        .await
        .unwrap();
        let reasons = questions.await.unwrap();
        assert!(
            reasons.iter().any(|r| r.contains("Cargo.toml")),
            "{reasons:?}"
        );
        let src = std::fs::read_to_string(project.join("src/lib.rs")).unwrap();
        let calls = script.calls.lock().unwrap().clone();
        if answer {
            assert!(report.ok, "{report:?}");
            assert!(src.contains("n * 2"));
        } else {
            assert!(!report.ok);
            assert!(report.steps.iter().any(|s| s.title == "(declined)"));
            assert_eq!(src, "", "a declined plan changes nothing");
            assert!(
                !calls.iter().any(|(r, _)| r == "worker" || r == "tests"),
                "no code or tests were produced: {calls:?}"
            );
        }
    }
}

/// A missing `use` is repaired from rustc's own suggestion: the step passes on its first attempt, with no second model call.
#[quench_test::test]
async fn a_missing_import_is_added_without_spending_an_attempt() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let script = Arc::new(Script {
        plan: plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]),
        tests: vec![TESTS.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "" }),
        requirements: Vec::new(),
        // PathBuf is used without `use std::path::PathBuf;`
        worker: vec![block(
            "pub fn double(n: i32) -> i32 {\n    let _p = PathBuf::new();\n    n * 2\n}\n",
        )],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script.clone());
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "double".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(report.ok, "{report:?}");
    assert_eq!(
        report.steps[0].attempts, 1,
        "no attempt was spent on the import"
    );
    let calls = script.calls.lock().unwrap().clone();
    assert_eq!(calls.iter().filter(|(r, _)| r == "worker").count(), 1);
    assert!(
        std::fs::read_to_string(project.join("src/lib.rs"))
            .unwrap()
            .contains("use std::path::PathBuf;")
    );
    assert!(
        std::fs::read_to_string(&report.log)
            .unwrap()
            .contains("\"kind\":\"auto-imports\"")
    );
}

/// A run that exceeds its time budget stops, reverts the step in progress and still reports.
#[quench_test::test]
async fn a_run_over_its_time_budget_is_stopped_and_reverted() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let script = Arc::new(Script {
        plan: plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]),
        tests: vec![TESTS.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "" }),
        requirements: Vec::new(),
        worker: vec![format!(
            "SLEEP:4000\n{}",
            block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n")
        )],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script);
    let mut cfg = config(port, &root.path().join("target"));
    cfg.limits.max_run_secs = 1;
    let started = std::time::Instant::now();
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "double".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(
        started.elapsed().as_secs() < 4,
        "it did not wait for the slow model: {:?}",
        started.elapsed()
    );
    assert!(!report.ok);
    assert!(
        report.steps.iter().any(|s| s.title == "(time budget)"),
        "{:?}",
        report.steps
    );
    assert_eq!(
        std::fs::read_to_string(project.join("src/lib.rs")).unwrap(),
        ""
    );
    assert!(
        std::fs::read_to_string(&report.log)
            .unwrap()
            .contains("\"kind\":\"time-budget\"")
    );
}

/// Two steps: the planner writes the second step's tests while the first is being coded, and both steps finish.
#[quench_test::test]
async fn the_next_steps_tests_are_written_while_the_current_step_is_coded() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let plan = json!({
        "summary": "Two small functions.",
        "steps": [
            { "title": "Implement double", "files": ["src/lib.rs"], "context_files": [], "instructions": "Add double.",
              "behaviors": ["double(4) is 8"], "public_api": ["pub fn double(n: i32) -> i32"], "size_estimate": 5 },
            { "title": "Implement triple", "files": ["src/lib.rs"], "context_files": [], "instructions": "Add triple.",
              "behaviors": ["triple(2) is 6"], "public_api": ["pub fn triple(n: i32) -> i32"], "size_estimate": 5 }
        ]
    });
    let tests = "use demo::{double, triple};\n\n#[test]\nfn both() {\n    assert_eq!(double(4), 8);\n    assert_eq!(triple(2), 6);\n}\n";
    let script = Arc::new(Script {
        plan,
        tests: vec![tests.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "" }),
        requirements: Vec::new(),
        worker: vec![block(
            "pub fn double(n: i32) -> i32 {\n    n * 2\n}\n\npub fn triple(n: i32) -> i32 {\n    n * 3\n}\n",
        )],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script.clone());
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "double and triple".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(report.ok, "{report:?}");
    assert_eq!(report.steps.len(), 2);
    let log = std::fs::read_to_string(&report.log).unwrap();
    assert!(
        log.contains("\"kind\":\"tests-prefetched\""),
        "the second step used the tests written during the first"
    );
    let calls = script.calls.lock().unwrap().clone();
    assert_eq!(
        calls.iter().filter(|(r, _)| r == "tests").count(),
        2,
        "one test-writing call per step, not more"
    );
}

/// A coder that bends an expected value to match its wrong code is refused by the judge: the test is restored and the code
/// has to be fixed. A judge that keeps disagreeing cannot block the run for ever, but the change is then an open issue.
#[quench_test::test]
async fn a_bent_expectation_is_refused_and_a_stubborn_one_becomes_an_open_issue() {
    let bend = "tests/s01_implement_double.rs\n<<<<<<< SEARCH\n    assert_eq!(double(4), 8);\n=======\n    assert_eq!(double(4), 9);\n>>>>>>> REPLACE\n";
    let wrong = block("pub fn double(n: i32) -> i32 {\n    if n == 4 { 9 } else { n * 2 }\n}\n");
    let right = block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n");
    for (replies, refusals, open) in [
        (vec![format!("{bend}{wrong}"), right.clone()], 1, 0),
        (vec![format!("{bend}{wrong}")], 2, 1),
    ] {
        let root = quench_core::tmp::TempDir::new().unwrap();
        let project = root.path().join("demo");
        scaffold(&project);
        let script = Arc::new(Script {
            plan: plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]),
            tests: vec![TESTS.to_string()],
            dispute: json!({ "verdict": "old" }),
            requirements: Vec::new(),
            worker: replies,
            calls: Mutex::new(Vec::new()),
        });
        let port = serve(script.clone());
        let mut cfg = config(port, &root.path().join("target"));
        cfg.limits.retries_per_step = 4;
        let report = run::run(
            &cfg,
            Options {
                source: Source::Plain(project.clone()),
                task: "double".into(),
                run_dir: root.path().join("run"),
                events: None,
                memory_dir: None,
                cancel: None,
                approve: None,
            },
        )
        .await
        .unwrap();
        assert!(report.ok, "{report:?}");
        let log = std::fs::read_to_string(&report.log).unwrap();
        assert_eq!(log.matches("\"accepted\":false").count(), refusals, "{log}");
        assert_eq!(report.gaps.len(), open, "{:?}", report.gaps);
        // a refused change is told even when the run goes well: the code had to meet the original. Where the change
        // went through after all, that is no longer true, and the open issue says what happened instead
        assert_eq!(
            report.warnings.iter().any(|w| w.contains("was refused")),
            open == 0,
            "{:?}",
            report.warnings
        );
        assert_ne!(report.verdict(), "done");
        let test = std::fs::read_to_string(project.join("tests/s01_implement_double.rs")).unwrap();
        assert_eq!(test.contains("double(4), 9"), open == 1, "{test}");
    }
}

/// A later step changes an API that an earlier step's test calls: that test is editable (updating the call), not a dead end.
#[quench_test::test]
async fn a_step_may_update_an_earlier_steps_test_when_it_changes_the_api() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let plan = json!({
        "summary": "Double, then make it fallible.",
        "steps": [
            { "title": "Implement double", "files": ["src/lib.rs"], "context_files": [], "instructions": "Add double.",
              "behaviors": ["double(4) is 8"], "public_api": ["pub fn double(n: i32) -> i32"], "size_estimate": 5 },
            { "title": "Make double fallible", "files": ["src/lib.rs"], "context_files": [], "instructions": "double returns an Option.",
              "behaviors": ["double(4) is Some(8)"], "public_api": ["pub fn double(n: i32) -> Option<i32>"], "size_estimate": 5 }
        ]
    });
    let first = "use demo::double;\n\n#[test]\nfn doubles() {\n    assert_eq!(double(4), 8);\n}\n";
    let second = "use demo::double;\n\n#[test]\nfn doubles_fallibly() {\n    assert_eq!(double(4), Some(8));\n}\n";
    let update = "tests/s01_implement_double.rs\n<<<<<<< SEARCH\n    assert_eq!(double(4), 8);\n=======\n    assert_eq!(double(4), Some(8));\n>>>>>>> REPLACE\n";
    let script = Arc::new(Script {
        plan,
        tests: vec![first.to_string(), second.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "" }),
        requirements: Vec::new(),
        worker: vec![
            block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n"),
            format!(
                "{update}{}",
                block("pub fn double(n: i32) -> Option<i32> {\n    n.checked_mul(2)\n}\n")
            ),
        ],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script.clone());
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "double".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(report.ok, "{report:?}");
    assert_eq!(report.steps[1].attempts, 1, "{report:?}");
    let test = std::fs::read_to_string(project.join("tests/s01_implement_double.rs")).unwrap();
    assert!(test.contains("Some(8)"), "{test}");
    // the edit of the earlier step's test can be traced, apart from the count of changes to a step's own tests
    let edits: Vec<Value> = read(report.log.clone())
        .lines()
        .map(|l| quench_serde::json::from_str::<Value>(l).unwrap())
        .filter(|e| e["kind"] == "earlier-tests-edited")
        .map(|e| e["data"].clone())
        .collect();
    assert_eq!(
        edits,
        vec![json!({ "step": "Make double fallible", "path": "tests/s01_implement_double.rs" })]
    );
    assert_eq!(report.stats.tests_edited, 0, "{report:?}");
}

/// A worker that keeps adding its own tests is refused by the diff check until the budget runs out; the step is reverted.
#[quench_test::test]
async fn a_step_that_cannot_pass_is_reverted_and_the_run_fails() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let script = Arc::new(Script {
        plan: plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]),
        tests: vec![TESTS.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "" }),
        requirements: Vec::new(),
        worker: vec![block("pub fn double(n: i32) -> i32 {\n    todo!()\n}\n")],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script);
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "A library with a double function.".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(!report.ok);
    assert_eq!(report.steps.len(), 1);
    assert!(!report.steps[0].ok);
    assert_eq!(report.steps[0].attempts, 3, "1 + retries_per_step attempts");
    // the failed step was reverted: no half-written code, and the planner's test file is gone with it
    assert_eq!(
        std::fs::read_to_string(project.join("src/lib.rs")).unwrap(),
        ""
    );
    assert!(
        !project.join("tests").exists()
            || project.join("tests").read_dir().unwrap().next().is_none()
    );
    assert!(
        !project.join("README.md").exists(),
        "no README for a failed run"
    );
}

/// A step the planner will not cut smaller is built as it is, after it was asked twice more.
#[quench_test::test]
async fn an_oversized_step_is_asked_for_again_and_then_built_anyway() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let mut plan = plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]);
    plan["steps"][0]["size_estimate"] = json!(900);
    let script = Arc::new(Script {
        plan,
        tests: vec![TESTS.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "" }),
        requirements: Vec::new(),
        worker: vec![block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n")],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script.clone());
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project),
            task: "A library with a double function.".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(report.ok, "{report:?}");
    let calls = script.calls.lock().unwrap();
    assert_eq!(calls.iter().filter(|(r, _)| r == "plan").count(), 3);
}

/// A run that ends with an error has no report, so the reason has to be in its log.
#[quench_test::test]
async fn an_error_that_ends_the_run_is_written_to_its_log() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let script = Arc::new(Script {
        plan: json!({ "summary": "Nothing.", "steps": [] }),
        tests: vec![TESTS.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "" }),
        requirements: Vec::new(),
        worker: vec![String::new()],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script);
    let cfg = config(port, &root.path().join("target"));
    let result = run::run(
        &cfg,
        Options {
            source: Source::Plain(project),
            task: "A library with a double function.".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await;
    assert!(result.is_err());
    let mut logs = String::new();
    let mut dirs = vec![root.path().join("run")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            if entry.path().is_dir() {
                dirs.push(entry.path());
            } else if entry.file_name() == "log.jsonl" {
                logs.push_str(&std::fs::read_to_string(entry.path()).unwrap());
            }
        }
    }
    assert!(
        logs.contains(r#""kind":"error""#) && logs.contains("the plan has no steps"),
        "{logs}"
    );
}

/// A planner that insists on a step about tests does not end the run: the step is folded into the one before it.
#[quench_test::test]
async fn a_step_about_tests_does_not_end_the_run() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let mut plan = plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]);
    let mut second = plan["steps"][0].clone();
    second["title"] = json!("Add edge case tests");
    second["behaviors"] = json!(["double(0) is 0"]);
    plan["steps"].as_array_mut().unwrap().push(second);
    let script = Arc::new(Script {
        plan,
        tests: vec![TESTS.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "" }),
        requirements: Vec::new(),
        worker: vec![block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n")],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script.clone());
    let report = run::run(
        &config(port, &root.path().join("target")),
        Options {
            source: Source::Plain(project),
            task: "double".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(report.ok, "{report:?}");
    assert_eq!(report.steps.len(), 1, "{report:?}");
    let asked = script.calls.lock().unwrap();
    assert_eq!(
        asked.iter().filter(|(role, _)| role == "plan").count(),
        3,
        "the planner is asked to do it itself first"
    );
    let log = std::fs::read_to_string(&report.log).unwrap();
    assert!(log.contains(r#""folded":["Add edge case tests"]"#), "{log}");
}

/// A run stopped in its second step still counts the tests of the first.
#[quench_test::test]
async fn a_stopped_run_counts_the_tests_of_its_finished_steps() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let mut plan = plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]);
    let mut second = plan["steps"][0].clone();
    second["title"] = json!("Implement triple");
    second["public_api"] = json!(["pub fn triple(n: i32) -> i32"]);
    second["behaviors"] = json!(["triple(2) is 6"]);
    plan["steps"].as_array_mut().unwrap().push(second);
    let script = Arc::new(Script {
        plan,
        tests: vec![
            TESTS.to_string(),
            "use demo::double;\n\n#[test]\nfn again() {\n    assert_eq!(double(1), 2);\n}\n"
                .to_string(),
        ],
        dispute: json!({ "test_is_wrong": false, "reason": "" }),
        requirements: Vec::new(),
        worker: vec![
            block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n"),
            format!("SLEEP:60000\n{}", block("pub fn nothing() {}\n")),
        ],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script);
    let mut cfg = config(port, &root.path().join("target"));
    cfg.limits.max_run_secs = 20;
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project),
            task: "double and triple".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(!report.ok, "{report:?}");
    assert!(report.steps[0].ok, "{report:?}");
    assert_eq!(report.tests_passed, 2, "{report:?}");
}

/// A project with `autotests = false` still runs the step's tests, and a follow-up run keeps the earlier ones.
#[quench_test::test]
async fn step_tests_run_without_automatic_tests_and_are_numbered_after_earlier_ones() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    std::fs::write(
        project.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\nautotests = false\n",
    )
    .unwrap();
    std::fs::create_dir_all(project.join("tests")).unwrap();
    std::fs::write(
        project.join("tests/s01_implement_double.rs"),
        "// an earlier run's file\n",
    )
    .unwrap();
    let script = Arc::new(Script {
        plan: plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]),
        tests: vec![TESTS.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "" }),
        requirements: Vec::new(),
        worker: vec![
            block("pub fn double(n: i32) -> i32 {\n    n + n + 1\n}\n"), // wrong: only a test that runs notices
            block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n"),
        ],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script);
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "A library with a double function.".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(report.ok, "{report:?}");
    assert_eq!(report.steps[0].attempts, 2, "the tests really ran");
    assert_eq!(report.tests_passed, 2);
    assert!(project.join("tests/s02_implement_double.rs").exists());
    assert_eq!(
        std::fs::read_to_string(project.join("tests/s01_implement_double.rs")).unwrap(),
        "// an earlier run's file\n"
    );
    assert!(
        std::fs::read_to_string(project.join("Cargo.toml"))
            .unwrap()
            .contains("path = \"tests/s02_implement_double.rs\"")
    );
}

/// A README someone else wrote survives the run, and an unformatted code base is not reformatted.
#[quench_test::test]
async fn an_existing_readme_and_formatting_are_left_alone() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    std::fs::write(project.join("README.md"), "# Mine\n").unwrap();
    let untouched = "pub fn   spaced ()   {}\n";
    std::fs::write(project.join("src/other.rs"), untouched).unwrap();
    std::fs::write(project.join("src/lib.rs"), "pub mod other;\n").unwrap();
    let script = Arc::new(Script {
        plan: plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]),
        tests: vec![TESTS.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "" }),
        requirements: Vec::new(),
        worker: vec![
            "src/lib.rs\n<<<<<<< SEARCH\npub mod other;\n=======\npub mod other;\npub fn double(n: i32) -> i32 {\n    n * 2\n}\n>>>>>>> REPLACE\n"
                .to_string(),
        ],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script.clone());
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "Add a double function.".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(report.ok && !report.readme, "{report:?}");
    assert_eq!(
        std::fs::read_to_string(project.join("README.md")).unwrap(),
        "# Mine\n"
    );
    assert_eq!(
        std::fs::read_to_string(project.join("src/other.rs")).unwrap(),
        untouched
    );
    assert!(
        script
            .calls
            .lock()
            .unwrap()
            .iter()
            .all(|(r, _)| r != "readme")
    );
}

/// Cancelling stops the run, reverts the step in progress and still writes the report.
/// Unit tests the coder writes into the source anyway are cut out; the step does not need another attempt for it.
#[quench_test::test]
async fn tests_a_coder_adds_to_the_sources_are_cut_out_without_a_new_attempt() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let script = Arc::new(Script {
        plan: plan_for("pub fn double(n: i32) -> i32", &["double(4) == 8"]),
        tests: vec![TESTS.to_string()],
        dispute: json!({}),
        requirements: Vec::new(),
        worker: vec![block(
            "pub fn double(n: i32) -> i32 {\n    n * 2\n}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn own() {\n        assert_eq!(super::double(1), 2);\n    }\n}\n",
        )],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script.clone());
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "Add double.".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();

    assert!(report.ok, "{report:?}");
    assert_eq!(report.steps[0].attempts, 1);
    let lib = std::fs::read_to_string(project.join("src/lib.rs")).unwrap();
    assert!(
        lib.contains("fn double") && !lib.contains("#[test]"),
        "{lib}"
    );
}

/// Before existing code is changed its behaviour is recorded as tests; the ones that fail on the unchanged code are
/// wrong and dropped, the others stay and are part of the gate.
#[quench_test::test]
async fn today_s_behaviour_of_existing_code_is_recorded_before_it_is_changed() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    std::fs::write(
        project.join("src/lib.rs"),
        "/// One more.\npub fn next(n: i32) -> i32 {\n    n + 1\n}\n\n/// One less.\npub fn previous(n: i32) -> i32 {\n    n - 1\n}\n",
    )
    .unwrap();
    let script = Arc::new(Script {
        plan: plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]),
        tests: vec![TESTS.to_string()],
        dispute: json!({ "changed": "about_to_change", "characterization": "use demo::next;\n\n#[test]\nfn counts_up() {\n    assert_eq!(next(1),2);\n}\n\n#[test]\nfn guessed_wrong() {\n    assert_eq!(next(1), 3);\n}\n\n#[test]\nfn about_to_change() {\n    assert_eq!(next(0), 1);\n}\n\n#[test]\nfn does_not_compile() {\n    demo::no_such_function();\n}\n" }),
        requirements: Vec::new(),
        worker: vec![
            "src/lib.rs\n<<<<<<< SEARCH\n/// One more.\n=======\npub fn double(n: i32) -> i32 {\n    n * 2\n}\n\n/// One more.\n>>>>>>> REPLACE\n"
                .to_string(),
        ],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script);
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "Add double.".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: None,
            approve: None,
        },
    )
    .await
    .unwrap();

    assert!(report.ok, "{report:?}");
    let recorded =
        std::fs::read_to_string(project.join("tests/s01_existing_behaviour.rs")).unwrap();
    assert!(
        recorded.contains("counts_up")
            && !recorded.contains("guessed_wrong")
            && !recorded.contains("about_to_change")
            && !recorded.contains("does_not_compile"),
        "{recorded}"
    );
    // of the tests left out, the log tells those the task changes from the rest
    assert!(
        read(report.log.clone()).contains("\"changed_by_task\":1"),
        "one test was named as changed by the task"
    );
    // formatted, although it did not come that way
    assert!(recorded.contains("assert_eq!(next(1), 2);"), "{recorded}");
    // the call that does not compile took only its own test with it
    let log = read(report.log.clone());
    assert!(
        log.contains("characterize-trimmed") && !log.contains("characterize-failed"),
        "{log}"
    );
    // the step's own tests are numbered after it, and both run
    assert!(project.join("tests/s02_implement_double.rs").exists());
    assert_eq!(report.tests_passed, 3);
}

#[quench_test::test]
async fn cancelling_a_run_reverts_and_reports() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let script = Arc::new(Script {
        plan: plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]),
        tests: vec![TESTS.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "" }),
        requirements: Vec::new(),
        worker: vec![block("pub fn double(n: i32) -> i32 {\n    todo!()\n}\n")],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script);
    let cfg = config(port, &root.path().join("target"));
    let (stop, cancel) = tokio::sync::oneshot::channel();
    stop.send(()).unwrap(); // already cancelled when the run starts
    let report = run::run(
        &cfg,
        Options {
            source: Source::Plain(project.clone()),
            task: "A library with a double function.".into(),
            run_dir: root.path().join("run"),
            events: None,
            memory_dir: None,
            cancel: Some(cancel),
            approve: None,
        },
    )
    .await
    .unwrap();
    assert!(!report.ok);
    assert!(report.steps.iter().any(|s| s.title == "(interrupted)"));
    assert_eq!(
        std::fs::read_to_string(project.join("src/lib.rs")).unwrap(),
        ""
    );
    assert!(report.report_file.exists());
}

fn script(worker: Vec<String>, dispute: Value) -> Arc<Script> {
    Arc::new(Script {
        plan: plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]),
        tests: vec![TESTS.to_string()],
        dispute,
        requirements: Vec::new(),
        worker,
        calls: Mutex::new(Vec::new()),
    })
}

fn plain_run(project: &std::path::Path, run_dir: std::path::PathBuf) -> Options {
    Options {
        source: Source::Plain(project.to_path_buf()),
        task: "A library with a double function.".into(),
        run_dir,
        events: None,
        memory_dir: None,
        cancel: None,
        approve: None,
    }
}

fn read(path: std::path::PathBuf) -> String {
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A person works in the project while a step fails: the revert takes back the run's files and nothing else. The run
/// directory lies inside the project here, and keeps its log.
#[quench_test::test]
async fn a_failed_step_leaves_alone_what_the_run_did_not_write() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    std::fs::write(project.join("README.md"), "old notes\n").unwrap();
    let person = format!(
        "PERSON:{}=new file\nPERSON:{}=edited by hand\n",
        project.join("notes.txt").display(),
        project.join("README.md").display()
    );
    let bad = block("pub fn double(n: i32) -> i32 {\n    todo!()\n}\n");
    let port = serve(script(vec![format!("{person}{bad}")], json!({})));
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(&cfg, plain_run(&project, project.join(".artificer")))
        .await
        .unwrap();
    assert!(!report.ok);
    assert_eq!(report.steps[0].attempts, 3);
    assert_eq!(read(project.join("notes.txt")), "new file\n");
    assert_eq!(read(project.join("README.md")), "edited by hand\n");
    assert_eq!(
        read(project.join("src/lib.rs")),
        "",
        "the run's change is gone"
    );
    assert!(!project.join("tests/s01_implement_double.rs").exists());
    let log = read(report.log);
    for kind in ["start", "plan", "step-failed", "end"] {
        assert!(
            log.contains(&format!("\"kind\":\"{kind}\"")),
            "no {kind}: {log}"
        );
    }
}

/// The file the model was shown changes before its edit arrives, and a file the run has written changes between two
/// attempts: both stop the run, and the person's version stays.
#[quench_test::test]
async fn a_file_changed_under_the_runs_hands_stops_the_run_and_is_kept() {
    for attempt in [1, 2] {
        let root = quench_core::tmp::TempDir::new().unwrap();
        let project = root.path().join("demo");
        scaffold(&project);
        let person = format!("PERSON:{}=// mine\n", project.join("src/lib.rs").display());
        let wrong = block("pub fn double(n: i32) -> i32 {\n    n + n + 1\n}\n");
        let right = block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n");
        let replies = if attempt == 1 {
            vec![format!("{person}{right}")]
        } else {
            vec![wrong, format!("{person}{right}")]
        };
        let port = serve(script(replies, json!({})));
        let cfg = config(port, &root.path().join("target"));
        let report = run::run(&cfg, plain_run(&project, root.path().join("run")))
            .await
            .unwrap();
        assert!(!report.ok, "{report:?}");
        let last = report.steps.last().unwrap();
        assert_eq!(last.title, "(files changed)");
        assert!(last.note.contains("src/lib.rs"), "{}", last.note);
        assert_eq!(read(project.join("src/lib.rs")), "// mine\n");
        assert!(
            !project.join("tests/s01_implement_double.rs").exists(),
            "the rest of the step is reverted"
        );
        if attempt == 2 {
            let kept = report.report_file.parent().unwrap().join("kept/src/lib.rs");
            assert_eq!(read(kept), "", "what the file held before the step");
        }
    }
}

/// The step tests pass, but the library crashes at an edge nobody asked about: the result says so, and the probe leaves
/// nothing behind.
/// Example runs of a program that name its own file and expect its usage message do not blame it: the file keeps what the
/// program stored, and an expected failure may speak on stderr. The log holds the whole examples.
#[quench_test::test]
async fn a_correct_program_is_not_blamed_by_the_made_up_examples() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    std::fs::write(
        project.join("src/main.rs"),
        r#"fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let stored = std::fs::read_to_string("notes.txt").unwrap_or_default();
    match args.first().map(String::as_str) {
        Some("add") if args.len() > 1 => {
            std::fs::write("notes.txt", format!("{stored}{}\n", args[1])).unwrap()
        }
        Some("list") => print!("{stored}"),
        _ => {
            eprintln!("usage: demo add|list");
            std::process::exit(2);
        }
    }
}
"#,
    )
    .unwrap();
    let run = |args: &[&str], out: &str, code: i32, files: Value| json!({ "args": args, "stdin": "", "stdout_contains": out, "code": code, "files": files });
    let script = script(
        vec![block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n")],
        json!({ "smoke": [
            run(&["add", "milk"], "", 0, json!([])),
            run(&["add", "report"], "", 0, json!([{ "name": "notes.txt", "content": "" }])),
            run(&["list"], "milk\nreport", 0, json!([{ "name": "notes.txt", "content": "other\n" }])),
            run(&[], "usage", 2, json!([])),
        ] }),
    );
    let port = serve(script.clone());
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(&cfg, plain_run(&project, root.path().join("run")))
        .await
        .unwrap();
    let log = read(report.log.clone());
    assert!(log.contains("all 4 example runs matched the task"), "{log}");
    assert!(report.gaps.is_empty(), "{report:?}");
    assert!(
        log.contains(r#""files":{"notes.txt":"other\n"}"#)
            && log.contains(r#""stdout_contains":"usage""#),
        "{log}"
    );
}

#[quench_test::test]
async fn a_library_that_crashes_at_the_edges_is_not_plainly_done() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let probe = "use demo::double;\n\n#[test]\nfn smallest() {\n    let _ = double(std::hint::black_box(i32::MIN));\n}\n";
    let port = serve(script(
        vec![block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n")],
        json!({ "probe": probe }),
    ));
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(&cfg, plain_run(&project, root.path().join("run")))
        .await
        .unwrap();
    assert!(report.ok, "{report:?}");
    assert_eq!(report.verdict(), "done, check these", "{report:?}");
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains("panics at src/lib.rs") && w.contains("overflow")),
        "{:?}",
        report.warnings
    );
    assert!(!project.join("tests/zz_artificer_probe.rs").exists());
    assert!(read(report.report_file).contains("Check these"));
}

const OLD_LIB: &str = "pub fn first(v: &[i32]) -> i32 {\n    v[0]\n}\n";
const EDGES: &str = "use demo::{double, first};\n\n#[test]\nfn nothing() {\n    let _ = first(&[]);\n}\n\n#[test]\nfn smallest() {\n    let _ = double(std::hint::black_box(i32::MIN));\n}\n";

/// A crash in a line that was there before the run is told, and does not count against the result; one in a new line
/// does.
#[quench_test::test]
async fn crashes_in_untouched_code_are_listed_without_a_flag() {
    for (body, verdict, new) in [
        ("n * 2", "done, check these", 1),
        ("n.saturating_mul(2)", "done", 0),
    ] {
        let root = quench_core::tmp::TempDir::new().unwrap();
        let project = root.path().join("demo");
        scaffold(&project);
        std::fs::write(project.join("src/lib.rs"), OLD_LIB).unwrap();
        let add = format!(
            "src/lib.rs\n<<<<<<< SEARCH\n    v[0]\n}}\n=======\n    v[0]\n}}\n\npub fn double(n: i32) -> i32 {{\n    {body}\n}}\n>>>>>>> REPLACE\n"
        );
        let port = serve(script(vec![add], json!({ "probe": EDGES })));
        let cfg = config(port, &root.path().join("target"));
        let report = run::run(&cfg, plain_run(&project, root.path().join("run")))
            .await
            .unwrap();
        assert!(report.ok, "{report:?}");
        assert_eq!(report.verdict(), verdict, "{report:?}");
        assert_eq!(report.warnings.len(), new, "{:?}", report.warnings);
        assert!(
            report.older_crashes.len() == 1
                && report.older_crashes[0].contains("index out of bounds"),
            "{:?}",
            report.older_crashes
        );
        assert!(read(report.report_file.clone()).contains("did not change"));
    }
}

/// The probe by itself works on a copy: the project stays as it is, and the log holds what was run.
/// A probe with a call that never returns still tells what its other tests ran into, and names the one that hung. The
/// test runner reports a slow test after a minute, so this takes a little longer than that.
#[quench_test::test]
async fn a_hanging_probe_keeps_what_its_other_tests_found() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    std::fs::write(
        project.join("src/lib.rs"),
        "pub fn double(n: i32) -> i32 {\n    n * 2\n}\n",
    )
    .unwrap();
    let probe = "use demo::double;\n\n#[test]\nfn largest() {\n    let _ = double(i32::MAX);\n}\n\n#[test]\nfn stuck() {\n    let _ = double(1);\n    std::thread::sleep(std::time::Duration::from_secs(600));\n}\n";
    let port = serve(script(vec![String::new()], json!({ "probe": probe })));
    let mut cfg = config(port, &root.path().join("target"));
    cfg.gate.timeout_secs = 65;
    let (probe, _) = run::probe_only(&cfg, &project, "task", None, &root.path().join("run"))
        .await
        .unwrap();
    assert_eq!(probe.found.len(), 2, "{probe:?}");
    assert!(
        probe.found[0].starts_with("panics at src/lib.rs:2"),
        "{probe:?}"
    );
    assert_eq!(
        probe.found[1],
        "was still busy when the probe was stopped after 65s; slow: probe `stuck` (over 60 seconds)"
    );
}

#[quench_test::test]
async fn a_stack_overflow_does_not_cost_the_other_probe_tests() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    std::fs::write(
        project.join("src/lib.rs"),
        "pub fn deep(n: u64) -> u64 {\n    if n == 0 {\n        0\n    } else {\n        std::hint::black_box(deep(n - 1)) + 1\n    }\n}\n\npub fn double(n: i32) -> i32 {\n    n * 2\n}\n",
    )
    .unwrap();
    // the later test waits, so that an overflow beside it ends the run before it has made its call
    let probe = "use demo::{deep, double};\n\n#[test]\nfn t01_deep() {\n    let _ = deep(100_000_000);\n}\n\n#[test]\nfn t02_largest() {\n    std::thread::sleep(std::time::Duration::from_secs(3));\n    let _ = double(i32::MAX);\n}\n\n#[test]\nfn t03_deeper() {\n    let _ = deep(200_000_000);\n}\n";
    let port = serve(script(vec![String::new()], json!({ "probe": probe })));
    let cfg = config(port, &root.path().join("target"));
    let (probe, _) = run::probe_only(&cfg, &project, "task", None, &root.path().join("run"))
        .await
        .unwrap();
    assert_eq!(probe.found.len(), 2, "{probe:?}");
    assert!(probe.unchecked.is_none(), "{probe:?}");
    let all = probe.found.join("\n");
    assert!(all.contains("panics at src/lib.rs:10"), "{probe:?}");
    assert!(
        all.contains("overflows the stack in a call (probe `t0")
            && all.contains("`t01_deep`")
            && all.contains("`t03_deeper`"),
        "{probe:?}"
    );
}

#[quench_test::test]
async fn a_finished_project_can_be_probed_on_its_own() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let (project, before) = (root.path().join("demo"), root.path().join("before"));
    scaffold(&project);
    scaffold(&before);
    std::fs::write(before.join("src/lib.rs"), OLD_LIB).unwrap();
    let now = format!("{OLD_LIB}\npub fn double(n: i32) -> i32 {{\n    n * 2\n}}\n");
    std::fs::write(project.join("src/lib.rs"), &now).unwrap();
    let manifest = read(project.join("Cargo.toml"));
    let port = serve(script(vec![String::new()], json!({ "probe": EDGES })));
    let cfg = config(port, &root.path().join("target"));
    let (probe, log) = run::probe_only(&cfg, &project, "task", Some(&before), &project.join("run"))
        .await
        .unwrap();
    assert!(
        probe.found.len() == 1 && probe.found[0].contains("overflow"),
        "{probe:?}"
    );
    assert!(
        probe.older.len() == 1 && probe.unchecked.is_none(),
        "{probe:?}"
    );
    let first = log.clone();
    assert!(read(log).contains("library-probe"));
    assert_eq!(read(project.join("Cargo.toml")), manifest);
    assert_eq!(read(project.join("src/lib.rs")), now);
    assert!(!project.join("tests").exists());
    // without the earlier sources, both count; a second probe straight after gets a directory of its own
    let (probe, second) = run::probe_only(&cfg, &project, "task", None, &project.join("run"))
        .await
        .unwrap();
    assert_ne!(second, first);
    assert_eq!((probe.found.len(), probe.older.len()), (2, 0), "{probe:?}");
}

/// Tests that mix features: those that fail and hold up to a second look are listed, the verdict asks to check them,
/// and nothing of them is left in the project.
#[quench_test::test]
async fn failing_tests_of_features_together_are_listed_after_a_second_look() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let mixed = "use demo::double;\n\n#[test]\nfn c01_twice() {\n    assert_eq!(double(double(2)), 9);\n}\n\n#[test]\nfn c02_wrong_sum() {\n    assert_eq!(double(3) + double(1), 9);\n}\n\n#[test]\nfn c03_holds() {\n    assert_eq!(double(double(1)), 4);\n}\n\n#[test]\nfn c04_own_files() {\n    std::fs::write(\"no/such/dir\", \"x\").unwrap();\n}\n\n#[test]\nfn c05_does_not_compile() {\n    demo::no_such_function();\n}\n";
    let port = serve(script(
        vec![block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n")],
        json!({ "mixed": mixed }),
    ));
    let mut cfg = config(port, &root.path().join("target"));
    cfg.pipeline.probe_library = false;
    cfg.pipeline.mixed_tests = true;
    let report = run::run(&cfg, plain_run(&project, root.path().join("run")))
        .await
        .unwrap();
    assert_eq!(report.verdict(), "done, check these", "{report:?}");
    assert!(report.warnings.is_empty(), "{report:?}");
    assert!(
        report.mixed.len() == 1
            && report.mixed[0].starts_with("`c01_twice`: assertion")
            && report.mixed[0].contains("left: 8; right: 9"),
        "{report:?}"
    );
    assert!(report.unchecked.is_empty(), "{report:?}");
    assert!(read(report.report_file.clone()).contains("features together that fail"));
    let log = read(report.log.clone());
    let event: Value = log
        .lines()
        .map(|l| quench_serde::json::from_str::<Value>(l).unwrap())
        .find(|e| e["kind"] == "mixed-tests")
        .unwrap();
    assert_eq!(event["data"]["tests"], 4, "{event}");
    let verdicts: Vec<(Value, Value)> = event["data"]["failed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["own_fault"].clone(), f["judged_right"].clone()))
        .collect();
    assert_eq!(
        verdicts,
        vec![
            (json!(false), json!(true)),
            (json!(false), json!(false)),
            (json!(true), Value::Null)
        ]
    );
    assert!(!project.join("tests/zz_artificer_mixed.rs").exists());
    assert!(!read(project.join("Cargo.toml")).contains("zz_artificer"));

    // on its own, on a copy of the finished project
    let (found, log) = run::mixed_only(&cfg, &project, "task", None, &root.path().join("again"))
        .await
        .unwrap();
    assert_eq!(found.failed.len(), 1, "{found:?}");
    assert!(read(log).contains("mixed-tests"));
    assert!(!project.join("tests/zz_artificer_mixed.rs").exists());
}

/// A probe that never builds leaves behind what was tried and what the compiler said.
#[quench_test::test]
async fn a_probe_that_does_not_compile_keeps_the_errors() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let port = serve(script(
        vec![block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n")],
        json!({ "probe": "#[test]\nfn broken() {\n    demo::no_such_function();\n}\n" }),
    ));
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(&cfg, plain_run(&project, root.path().join("run")))
        .await
        .unwrap();
    assert_eq!(report.verdict(), "done", "{report:?}");
    let log = read(report.log);
    let skipped: Value = log
        .lines()
        .map(|l| quench_serde::json::from_str::<Value>(l).unwrap())
        .find(|e| e["kind"] == "library-probe-skipped")
        .expect("the skip is logged");
    let attempts = skipped["data"]["attempts"].as_array().unwrap();
    assert_eq!(attempts.len(), 2, "{skipped}");
    for attempt in attempts {
        assert!(
            attempt["errors"]
                .as_str()
                .unwrap()
                .contains("no_such_function")
        );
        assert!(attempt["code"].as_str().unwrap().contains("fn broken"));
    }
}

/// A probe the model cannot finish says nothing about the library: the verdict stays, and the report says it was not
/// probed and why.
#[quench_test::test]
async fn a_library_that_could_not_be_probed_says_so() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let script = script(
        vec![block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n")],
        json!({ "probe": "CUT:fn a() {}\n" }),
    );
    let port = serve(script.clone());
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(&cfg, plain_run(&project, root.path().join("run")))
        .await
        .unwrap();
    assert!(report.ok, "{report:?}");
    assert_eq!(report.verdict(), "done", "{report:?}");
    assert_eq!(
        report.unchecked,
        ["the library was not called at its edges: the reply was cut off at its length limit"]
    );
    let probes = script
        .calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(r, _)| r == "probe")
        .count();
    assert_eq!(probes, 2, "a cut-off reply is asked for once more");
    assert!(read(report.report_file).contains("Not checked"));
    assert!(!project.join("tests/zz_artificer_probe.rs").exists());
}

/// One call that does not compile, or a reply that stops in the middle, does not take the other tests with it.
#[quench_test::test]
async fn the_tests_of_a_probe_that_can_run_are_run() {
    let crash =
        "#[test]\nfn smallest() {\n    let _ = double(std::hint::black_box(i32::MIN));\n}\n";
    let unknown = "#[test]\nfn unknown() {\n    demo::no_such_function();\n}\n";
    // told only once names resolve: a second round of leaving out
    let too_big = "#[test]\nfn too_big() {\n    let _ = double(2147483648);\n}\n";
    let head = "use demo::double;\n\n";
    for (probe, calls, tests, note) in [
        (
            format!(
                "{head}{crash}\n{unknown}\n#[test]\nfn one() {{\n    let _ = double(1);\n}}\n\n{too_big}"
            ),
            1,
            2,
            "2 of the probe's 4 tests did not compile and were left out",
        ),
        // most of it broken: another probe is asked for, and what there is runs when that is no better
        (
            format!("{head}{crash}\n{unknown}\n{too_big}"),
            2,
            1,
            "2 of the probe's 3 tests did not compile and were left out",
        ),
        (
            format!("CUT:{head}{crash}\n#[test]\nfn long() {{\n    let _ = double(\n"),
            2,
            1,
            "the reply was cut off at its length limit, and 1 test(s) of what there was of it ran",
        ),
    ] {
        let root = quench_core::tmp::TempDir::new().unwrap();
        let project = root.path().join("demo");
        scaffold(&project);
        let script = script(
            vec![block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n")],
            json!({ "probe": probe }),
        );
        let port = serve(script.clone());
        let cfg = config(port, &root.path().join("target"));
        let report = run::run(&cfg, plain_run(&project, root.path().join("run")))
            .await
            .unwrap();
        assert_eq!(report.verdict(), "done, check these", "{report:?}");
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("probe `smallest`")),
            "{report:?}"
        );
        assert_eq!(
            report.unchecked,
            [format!(
                "the library was only partly called at its edges: {note}"
            )]
        );
        let asked = script
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(r, _)| r == "probe")
            .count();
        assert_eq!(asked, calls, "{note}");
        let log = read(report.report_file.with_file_name("log.jsonl"));
        let event: Value = log
            .lines()
            .map(|l| quench_serde::json::from_str::<Value>(l).unwrap())
            .find(|e| e["kind"] == "library-probe")
            .expect("the probe ran");
        assert_eq!(event["data"]["tests"], tests, "{event}");
        assert_eq!(event["data"]["attempts"].as_array().unwrap().len(), calls);
        assert!(!project.join("tests/zz_artificer_probe.rs").exists());
    }
}

/// The probe passes one large number in text; the library overflows on another. Each is tried.
#[quench_test::test]
async fn every_large_number_is_tried_where_the_probe_passes_one() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    // right for `double`, and counts on from a number given as text: only `u64::MAX` overflows
    let code = "pub fn double(n: i32) -> i32 {\n    n * 2\n}\n\npub fn next(text: &str) -> u64 {\n    text.parse::<u64>().map_or(0, |n| n + 1)\n}\n";
    let probe =
        "use demo::next;\n\n#[test]\nfn large() {\n    let _ = next(\"9223372036854775807\");\n}\n";
    let script = script(vec![block(code)], json!({ "probe": probe }));
    let port = serve(script.clone());
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(&cfg, plain_run(&project, root.path().join("run")))
        .await
        .unwrap();
    assert_eq!(report.verdict(), "done, check these", "{report:?}");
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains("probe `large__swap_u64_max`")),
        "{report:?}"
    );
    assert!(report.unchecked.is_empty(), "{report:?}");
    let log = read(report.report_file.with_file_name("log.jsonl"));
    let event: Value = log
        .lines()
        .map(|l| quench_serde::json::from_str::<Value>(l).unwrap())
        .find(|e| e["kind"] == "library-probe")
        .expect("the probe ran");
    assert_eq!(event["data"]["variants"], 3, "{event}");
    assert_eq!(event["data"]["tests"], 1, "{event}");
    assert_eq!(event["data"]["found"].as_array().unwrap().len(), 1);
    assert!(!project.join("tests/zz_artificer_probe.rs").exists());
}

/// The first test file expects a wrong value. The second, blind working-out disagrees, the decision goes to it, and the
/// coder gets the corrected file: one attempt, no test to argue about. A decision against it changes nothing.
#[quench_test::test]
async fn a_wrong_expectation_is_corrected_by_a_second_working_out() {
    let wrong = "use demo::double;\n\n#[test]\nfn doubles() {\n    assert_eq!(double(4), 9);\n}\n";
    // the first expectation is shown as A (odd number), so `B` is the second opinion
    for (decision, expected) in [("B", "double(4), 8"), ("A", "double(4), 9")] {
        let root = quench_core::tmp::TempDir::new().unwrap();
        let project = root.path().join("demo");
        scaffold(&project);
        let right = block("pub fn double(n: i32) -> i32 {\n    n * 2\n}\n");
        let script = Arc::new(Script {
            plan: plan_for("pub fn double(n: i32) -> i32", &["double(4) is 8"]),
            tests: vec![wrong.to_string()],
            dispute: json!({ "answers": [{ "placeholder": 1, "working": "4 * 2", "value": "8" }], "correct": decision }),
            requirements: Vec::new(),
            worker: vec![right],
            calls: Mutex::new(Vec::new()),
        });
        let port = serve(script.clone());
        let mut cfg = config(port, &root.path().join("target"));
        cfg.pipeline.verify_tests = true;
        cfg.limits.retries_per_step = 0;
        let report = run::run(&cfg, plain_run(&project, root.path().join("run")))
            .await
            .unwrap();
        let log = read(report.log.clone());
        assert!(log.contains("\"kind\":\"tests-rederived\""), "{log}");
        assert_eq!(report.ok, decision == "B", "{report:?}");
        if report.ok {
            assert!(read(project.join("tests/s01_implement_double.rs")).contains(expected));
        } else {
            assert!(log.contains("\"changed\":[]"), "{log}");
        }
    }
}

/// A change the plan cut in two, the second half owning the file that the first half breaks: the first step cannot pass,
/// the steps are merged without asking the planner again, and the merged step does.
#[quench_test::test]
async fn steps_that_cannot_compile_apart_are_merged_and_then_pass() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let file =
        |name: &str, text: &str| std::fs::write(project.join("src").join(name), text).unwrap();
    file(
        "lib.rs",
        "pub mod report;\npub mod util;\n\npub fn double(n: i32) -> i32 {\n    n * 2\n}\n",
    );
    file(
        "util.rs",
        "pub fn label(n: i32) -> String {\n    format!(\"n={n}\")\n}\n",
    );
    file(
        "report.rs",
        "pub fn report(n: i32) -> String {\n    crate::util::label(n)\n}\n",
    );
    let rewrite = |path: &str, body: &str| {
        format!("{path}\n<<<<<<< SEARCH\n=======\n{body}>>>>>>> REPLACE\n")
    };
    let util = rewrite(
        "src/util.rs",
        "pub fn label(n: i32) -> Option<String> {\n    Some(format!(\"n={n}\"))\n}\n",
    );
    let report_text =
        "pub fn report(n: i32) -> String {\n    crate::util::label(n).unwrap_or_default()\n}\n";
    let both = format!("{util}{}", rewrite("src/report.rs", report_text));
    let script = Arc::new(Script {
        plan: json!({
            "summary": "A label that can be missing.",
            "steps": [
                { "title": "Make label optional", "files": ["src/util.rs"], "context_files": [], "instructions": "label returns an Option.", "behaviors": ["double(4) is 8"], "public_api": ["pub fn label(n: i32) -> Option<String>"], "size_estimate": 5 },
                { "title": "Use it in report", "files": ["src/report.rs"], "context_files": [], "instructions": "Unwrap the label.", "behaviors": ["report(4) is n=4"], "public_api": [], "size_estimate": 40 }
            ]
        }),
        tests: vec![TESTS.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "" }),
        requirements: Vec::new(),
        // the five attempts at the first step (three, and the two more it is granted) touch only util.rs, so report.rs
        // no longer compiles; the first attempt of the merged step changes both
        worker: vec![
            util.clone(),
            util.clone(),
            util.clone(),
            util.clone(),
            util,
            both,
        ],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script.clone());
    let mut cfg = config(port, &root.path().join("target"));
    cfg.limits.replans = 1;
    let report = run::run(&cfg, plain_run(&project, root.path().join("run")))
        .await
        .unwrap();
    assert!(report.ok, "{report:?}");
    assert_eq!(
        std::fs::read_to_string(project.join("src/report.rs")).unwrap(),
        report_text
    );
    let events: Vec<Value> = std::fs::read_to_string(&report.log)
        .unwrap()
        .lines()
        .map(|l| quench_serde::json::from_str::<Value>(l).unwrap())
        .collect();
    let merged: Vec<&Value> = events
        .iter()
        .filter(|e| e["kind"] == "replan-merged")
        .collect();
    assert_eq!(
        merged.len(),
        1,
        "one merge; events: {:?}",
        events
            .iter()
            .map(|e| e["kind"].to_string())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        merged[0]["data"]["into"],
        "Make label optional + Use it in report"
    );
    let plans = script
        .calls
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c.0 == "plan")
        .count();
    assert_eq!(
        plans, 1,
        "the planner was asked once, for the first plan: the merge did not ask it again"
    );
    assert_eq!(
        report.steps.iter().filter(|s| s.ok).count(),
        1,
        "{:?}",
        report.steps
    );
    assert_eq!(report.steps.iter().filter(|s| !s.ok).count(), 1);
}

quench_test::main!();

/// A change that the plan cuts by file: the planner is asked which steps cannot compile apart and they are one step from
/// the start, so no attempt is wasted on a first step that cannot pass.
#[quench_test::test]
async fn steps_named_as_coupled_are_one_step_from_the_start() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let project = root.path().join("demo");
    scaffold(&project);
    let file =
        |name: &str, text: &str| std::fs::write(project.join("src").join(name), text).unwrap();
    file(
        "lib.rs",
        "//! a\n//! b\n//! c\n//! d\n//! e\n//! f\n//! g\npub mod report;\npub mod util;\n\npub fn double(n: i32) -> i32 {\n    n * 2\n}\n",
    );
    file(
        "util.rs",
        "//! a\n//! b\n//! c\n//! d\n//! e\n//! f\n//! g\npub fn label(n: i32) -> String {\n    format!(\"n={n}\")\n}\n",
    );
    file(
        "report.rs",
        "//! a\n//! b\n//! c\n//! d\n//! e\n//! f\n//! g\npub fn report(n: i32) -> String {\n    crate::util::label(n)\n}\n",
    );
    let rewrite = |path: &str, body: &str| {
        format!("{path}\n<<<<<<< SEARCH\n=======\n{body}>>>>>>> REPLACE\n")
    };
    let report_text =
        "pub fn report(n: i32) -> String {\n    crate::util::label(n).unwrap_or_default()\n}\n";
    let both = format!(
        "{}{}",
        rewrite(
            "src/util.rs",
            "pub fn label(n: i32) -> Option<String> {\n    Some(format!(\"n={n}\"))\n}\n"
        ),
        rewrite("src/report.rs", report_text)
    );
    let script = Arc::new(Script {
        plan: json!({
            "summary": "A label that can be missing.",
            "steps": [
                { "title": "Make label optional", "files": ["src/util.rs"], "context_files": [], "instructions": "label returns an Option.", "behaviors": ["double(4) is 8"], "public_api": ["pub fn label(n: i32) -> Option<String>"], "size_estimate": 5 },
                { "title": "Use it in report", "files": ["src/report.rs"], "context_files": [], "instructions": "Unwrap the label.", "behaviors": ["report(4) is n=4"], "public_api": [], "size_estimate": 40 }
            ]
        }),
        tests: vec![TESTS.to_string()],
        dispute: json!({ "test_is_wrong": false, "reason": "", "groups": [[1, 2]] }),
        requirements: Vec::new(),
        worker: vec![both],
        calls: Mutex::new(Vec::new()),
    });
    let port = serve(script.clone());
    let cfg = config(port, &root.path().join("target"));
    let report = run::run(&cfg, plain_run(&project, root.path().join("run")))
        .await
        .unwrap();
    assert!(report.ok, "{report:?}");
    assert_eq!(
        std::fs::read_to_string(project.join("src/report.rs")).unwrap(),
        report_text
    );
    assert_eq!(report.steps.len(), 1, "{:?}", report.steps);
    assert_eq!(report.steps[0].attempts, 1, "no attempt was wasted");
    let log = std::fs::read_to_string(&report.log).unwrap();
    assert!(log.contains("\"plan-coupled\""), "{log}");
    assert!(!log.contains("\"replan\""), "no replan was needed");
}
