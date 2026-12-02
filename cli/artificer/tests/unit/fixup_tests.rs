//! Tests of `artificer::fixup`.

use artificer::config::Gate;
use quench_serde::Value;

use artificer::fixup::*;

fn message(code: &str, children: Value) -> String {
    quench_serde::json!({ "reason": "compiler-message", "message": { "level": "error", "code": { "code": code }, "message": "x", "children": children } }).to_string()
}

fn help(file: &str, at: u64, replacement: &str) -> Value {
    quench_serde::json!({ "level": "help", "message": "consider importing", "spans": [{ "file_name": file, "byte_start": at, "byte_end": at, "suggested_replacement": replacement, "suggestion_applicability": "MaybeIncorrect" }] })
}

#[quench_test::test]
fn unambiguous_imports_are_taken_and_duplicates_collapse() {
    let out = [
        message("E0425", quench_serde::json!([help("src/lib.rs", 0, "use std::path::PathBuf;\n\n")])),
        message("E0425", quench_serde::json!([help("src/lib.rs", 0, "use std::path::PathBuf;\n\n")])), // the same error for the test target
        message("E0599", quench_serde::json!([help("tests/a.rs", 12, "use std::io::Write;\n")])),
        // a method rename suggestion is not an import
        message("E0599", quench_serde::json!([{ "level": "help", "message": "similar name", "spans": [{ "file_name": "src/lib.rs", "byte_start": 5, "byte_end": 9, "suggested_replacement": "write", "suggestion_applicability": "MaybeIncorrect" }] }])),
        "{\"reason\":\"build-finished\",\"success\":false}".to_string(),
        "not json at all".to_string(),
    ]
    .join("\n");
    let got = import_suggestions(&out);
    assert_eq!(
        got,
        vec![
            Insertion {
                file: "src/lib.rs".into(),
                at: 0,
                line: "use std::path::PathBuf;".into()
            },
            Insertion {
                file: "tests/a.rs".into(),
                at: 12,
                line: "use std::io::Write;".into()
            },
        ]
    );
}

#[quench_test::test]
fn an_ambiguous_name_is_left_to_the_model_unless_one_candidate_is_from_std() {
    let two_crates = message(
        "E0433",
        quench_serde::json!([{ "level": "help", "message": "one of these", "spans": [
            { "file_name": "src/lib.rs", "byte_start": 0, "byte_end": 0, "suggested_replacement": "use foo::Rng;\n" },
            { "file_name": "src/lib.rs", "byte_start": 0, "byte_end": 0, "suggested_replacement": "use bar::Rng;\n" } ] }]),
    );
    assert!(import_suggestions(&two_crates).is_empty());
    let with_std = message(
        "E0412",
        quench_serde::json!([{ "level": "help", "message": "one of these", "spans": [
            { "file_name": "src/lib.rs", "byte_start": 0, "byte_end": 0, "suggested_replacement": "use foo::Result;\n" },
            { "file_name": "src/lib.rs", "byte_start": 0, "byte_end": 0, "suggested_replacement": "use std::io::Result;\n" } ] }]),
    );
    assert_eq!(
        import_suggestions(&with_std)[0].line,
        "use std::io::Result;"
    );
}

#[quench_test::test]
fn only_suggestions_rustc_is_sure_of_are_applied_and_never_inside_an_assertion() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::create_dir_all(dir.path().join("tests")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), "fn f() { let v = 1; }\n").unwrap();
    std::fs::write(dir.path().join("tests/a.rs"), "assert_eq!(f(x), 1);\n").unwrap();
    let span = |file: &str, start: u64, end: u64, text: &str, how: &str| quench_serde::json!({ "file_name": file, "byte_start": start, "byte_end": end, "suggested_replacement": text, "suggestion_applicability": how, "expansion": null });
    let child = |s: Value| quench_serde::json!([{ "level": "help", "message": "m", "spans": [s] }]);
    let out = [
        message(
            "E0596",
            child(span("src/lib.rs", 13, 13, "mut ", "MachineApplicable")),
        ),
        message(
            "E0596",
            child(span("src/lib.rs", 13, 13, "mut ", "MachineApplicable")),
        ),
        message(
            "E0308",
            child(span("src/lib.rs", 17, 18, "2", "MaybeIncorrect")),
        ),
        message(
            "E0308",
            child(span("tests/a.rs", 13, 14, "&x", "MachineApplicable")),
        ),
        message(
            "E0308",
            child(span("../out.rs", 0, 0, "x", "MachineApplicable")),
        ),
    ]
    .join("\n");
    let applied = apply_suggestions(dir.path(), &machine_suggestions(&out)).unwrap();
    assert_eq!(applied.len(), 1, "{applied:?}");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("src/lib.rs")).unwrap(),
        "fn f() { let mut v = 1; }\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("tests/a.rs")).unwrap(),
        "assert_eq!(f(x), 1);\n"
    );
}

#[quench_test::test]
fn insertions_go_in_from_the_back_and_stay_inside_the_project() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), "pub fn f() {}\n").unwrap();
    let ins = |at, line: &str| Insertion {
        file: "src/lib.rs".into(),
        at,
        line: line.into(),
    };
    let applied = apply(
        dir.path(),
        &[
            ins(0, "use std::path::PathBuf;"),
            ins(0, "use std::io::Write;"),
            Insertion {
                file: "../escape.rs".into(),
                at: 0,
                line: "use x;".into(),
            },
            ins(9999, "use never;"),
        ],
    )
    .unwrap();
    assert_eq!(applied.len(), 2);
    let text = std::fs::read_to_string(dir.path().join("src/lib.rs")).unwrap();
    assert_eq!(
        text,
        "use std::io::Write;\nuse std::path::PathBuf;\n\npub fn f() {}\n"
    );
    assert!(!dir.path().parent().unwrap().join("escape.rs").exists());
}

#[quench_test::test]
async fn a_real_missing_import_is_fixed_by_the_compiler_s_own_suggestion() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = \"imp\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("src/lib.rs"),
        "pub fn f(p: PathBuf) -> usize {\n    let mut out = std::io::stdout().lock();\n    out.write_all(b\"x\").unwrap();\n    p.as_os_str().len()\n}\n",
    )
    .unwrap();
    let target = quench_core::tmp::TempDir::new().unwrap();
    let gate = Gate {
        commands: vec![vec!["cargo".into(), "check".into()]],
        timeout_secs: 120,
        target_dir: Some(target.path().display().to_string()),
        memory_mb: 0,
        ..Gate::default()
    };
    // each round reveals what the previous one hid (a trait import appears once the type exists)
    let mut all = Vec::new();
    for _ in 0..3 {
        match auto_fix(&gate, dir.path(), true).await.unwrap() {
            Fixed::Nothing => break,
            Fixed::Imports(a) | Fixed::Suggestions(a) => all.extend(a),
        }
    }
    assert!(
        all.iter().any(|a| a.contains("use std::path::PathBuf;"))
            && all.iter().any(|a| a.contains("use std::io::Write;")),
        "{all:?}"
    );
    let ok = std::process::Command::new("cargo")
        .args(["check", "--quiet"])
        .current_dir(dir.path())
        .env("CARGO_TARGET_DIR", target.path())
        .status()
        .unwrap();
    assert!(
        ok.success(),
        "the project compiles after the imports were added"
    );
}

/// Which common slips the compiler is sure enough about: run on real code, so a toolchain change shows up here.
#[quench_test::test]
async fn a_real_machine_applicable_suggestion_is_applied() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = \"fix\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("src/lib.rs"),
        "pub fn f() -> Vec<u8> {\n    let v = Vec::new();\n    v.push(1);\n    v\n}\n",
    )
    .unwrap();
    let target = quench_core::tmp::TempDir::new().unwrap();
    let gate = Gate {
        commands: vec![vec!["cargo".into(), "check".into()]],
        timeout_secs: 120,
        target_dir: Some(target.path().display().to_string()),
        memory_mb: 0,
        ..Gate::default()
    };
    let Fixed::Suggestions(applied) = auto_fix(&gate, dir.path(), true).await.unwrap() else {
        panic!("a missing `mut` is machine applicable");
    };
    assert!(applied[0].contains("mut"), "{applied:?}");
    assert!(
        std::fs::read_to_string(dir.path().join("src/lib.rs"))
            .unwrap()
            .contains("let mut v")
    );
}
