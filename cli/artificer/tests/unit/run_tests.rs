//! Tests of `artificer::run`.

use artificer::run::*;

#[quench_test::test]
fn the_changed_file_is_shown_whole_and_the_others_at_least_by_their_declarations() {
    let file = |name: &str, lines: usize| {
        let body = "    let x = 1;\n".repeat(lines);
        (
            format!("src/{name}.rs"),
            format!("pub struct {name}_type {{ pub field: u8 }}\npub fn {name}() {{\n{body}}}\n"),
        )
    };
    // in order of name the large file that is only read comes first, as it did when the changed one was left out
    let sources = vec![file("checks", 100), file("edits", 60), file("other", 5)];
    let named =
        |names: &[&str]| -> Vec<String> { names.iter().map(|n| format!("src/{n}.rs")).collect() };
    let shown = shown_code(&sources, &named(&["edits"]), &named(&["checks"]), 1500);
    assert!(shown.len() <= 1500, "{}", shown.len());
    assert!(shown.starts_with("=== src/edits.rs ===\n"), "{shown}");
    assert!(shown.contains("=== src/checks.rs (too long to show whole: its declarations only) ===\npub struct checks_type { pub field: u8 }\npub fn checks()"), "{shown}");
    assert!(shown.contains("=== src/other.rs ===\n"), "{shown}");
    // room for later declarations is kept: a file that is only read does not take all of it
    let tight = shown_code(&sources, &[], &named(&["checks"]), 1900);
    for path in ["checks", "edits", "other"] {
        assert!(
            tight.contains(&format!("pub struct {path}_type")),
            "{tight}"
        );
    }
    // a changed file that cannot fit is still not guessed at
    let small = shown_code(&sources, &named(&["checks"]), &[], 500);
    assert!(
        small.contains("src/checks.rs (too long") && small.contains("checks_type"),
        "{small}"
    );
    // nothing has to give way when all fits
    let all = shown_code(&sources, &[], &[], 100_000);
    assert!(!all.contains("declarations only"), "{all}");
}

#[quench_test::test]
fn changed_files_keep_room_for_each_other_and_a_file_left_out_is_named() {
    let file = |name: &str| {
        let body = "    let x = 1;\n".repeat(60);
        (
            format!("src/{name}.rs"),
            format!("pub struct {name}_type;\npub fn {name}() {{\n{body}}}\n"),
        )
    };
    let sources = vec![file("a"), file("b")];
    let both: Vec<String> = sources.iter().map(|(path, _)| path.clone()).collect();
    // one fits whole, but not beside the declarations of the other changed one
    let shown = shown_code(&sources, &both, &[], 1100);
    assert!(
        shown.contains("b_type") && shown.contains("a_type"),
        "{shown}"
    );
    let none = shown_code(&sources, &both, &[], 20);
    assert_eq!(
        none,
        "=== src/a.rs === (left out: too long)\n=== src/b.rs === (left out: too long)\n"
    );
}

#[quench_test::test]
fn the_files_that_differ_are_those_changed_added_or_removed() {
    let files = |list: &[(&str, &str)]| -> Vec<(String, String)> {
        list.iter()
            .map(|(p, t)| (p.to_string(), t.to_string()))
            .collect()
    };
    let before = files(&[
        ("src/a.rs", "1"),
        ("src/gone.rs", "2"),
        ("src/same.rs", "3"),
    ]);
    let now = files(&[
        ("src/a.rs", "10"),
        ("src/new.rs", "4"),
        ("src/same.rs", "3"),
    ]);
    assert_eq!(
        differing(&before, &now),
        ["src/a.rs", "src/gone.rs", "src/new.rs"]
    );
    assert!(differing(&[], &now).is_empty());
}

#[quench_test::test]
fn a_refusal_is_told_only_for_what_still_stands() {
    let lines = |l: &[&str]| {
        l.iter()
            .map(std::string::ToString::to_string)
            .collect::<Vec<_>>()
    };
    let mut seen = StepNotes::default();
    seen.stood.push(Refusal {
        path: "tests/a.rs".into(),
        removed: lines(&["one", "two"]),
        added: lines(&["uno", "dos"]),
    });
    // the same line in another file says nothing about this one
    seen.replaced("tests/b.rs", &lines(&["one", "two"]));
    seen.replaced("tests/a.rs", &lines(&["one"]));
    let told = seen.warnings("S");
    assert_eq!(told.len(), 1);
    assert!(
        told[0].contains("original: `two` (wanted `uno` and 1 more)"),
        "{told:?}"
    );
    seen.stood.push(Refusal {
        path: "tests/a.rs".into(),
        removed: lines(&["three"]),
        added: lines(&["tres"]),
    });
    seen.replaced("tests/a.rs", &lines(&["three"]));
    assert!(seen.warnings("S").is_empty());
}

#[quench_test::test]
fn a_small_project_is_shown_whole_and_a_large_one_is_not() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::create_dir_all(dir.path().join("src/a")).unwrap();
    let files: Vec<String> = ["src/lib.rs", "src/a/b.rs", "tests/t.rs", "README.md"]
        .map(String::from)
        .to_vec();
    for f in &files[..2] {
        std::fs::write(dir.path().join(f), "x".repeat(100)).unwrap();
    }
    let editable = vec!["src/lib.rs".to_string()];
    assert_eq!(
        whole_if_small(dir.path(), &files, &editable, &[], 200),
        vec!["src/a/b.rs".to_string()]
    );
    assert!(whole_if_small(dir.path(), &files, &editable, &files[1..2], 200).is_empty());
    assert!(whole_if_small(dir.path(), &files, &editable, &[], 199).is_empty());
}

fn issue(quote: &str) -> Issue {
    Issue {
        quote: quote.into(),
        problem: "p".into(),
    }
}

#[quench_test::test]
fn only_complaints_quoting_the_diff_survive() {
    let diff = "--- src/a.rs\n+fn add(a: i32, b: i32) -> i32 {\n+    todo!()\n";
    let kept = grounded_issues(
        vec![
            issue("+    todo!()"),
            issue("fn missing()"),
            issue(""),
            issue("todo!()"),
        ],
        diff,
    );
    assert_eq!(kept.len(), 2);
}

#[quench_test::test]
fn failures_in_the_planners_tests_are_recognised() {
    assert!(failure_is_in_the_tests(
        "thread 't' panicked at tests/s01_x.rs:5:5:\nassertion failed"
    ));
    let in_tests = "error[E0282]: type annotations needed\n  --> tests/s01_x.rs:13:5\n   |\n";
    assert!(failure_is_in_the_tests(in_tests));
    let mixed = "error[E0308]: mismatched types\n  --> src/lib.rs:4:5\nerror[E0282]\n  --> tests/s01_x.rs:13:5\n";
    assert!(
        !failure_is_in_the_tests(mixed),
        "an error in the code is the coder's"
    );
    assert!(!failure_is_in_the_tests(
        "error[E0308]\n  --> src/lib.rs:4:5\n"
    ));
    assert!(!failure_is_in_the_tests("something else failed"));
    // the same in a workspace, where cargo prefixes the crate's place
    assert!(failure_is_in_the_tests(
        "thread 'x' panicked at cli/tool/tests/s06.rs:98:5:\nassertion failed"
    ));
    assert!(failure_is_in_the_tests(
        "error[E0308]\n --> cli/tool/tests/unit/a.rs:1:1\n"
    ));
    assert!(!failure_is_in_the_tests(
        "error[E0308]\n --> cli/tool/src/a.rs:1:1\n"
    ));
}

#[quench_test::test]
fn decorated_paths_map_onto_the_editable_file() {
    let allowed = vec!["src/main.rs".to_string(), "src/calc.rs".to_string()];
    assert_eq!(
        canonical_path("path/to/src/main.rs", &allowed).as_deref(),
        Some("src/main.rs")
    );
    assert_eq!(
        canonical_path("./src/calc.rs", &allowed).as_deref(),
        Some("src/calc.rs")
    );
    assert_eq!(canonical_path("src/main.rs", &allowed), None);
    assert_eq!(canonical_path("src/other.rs", &allowed), None);
}
