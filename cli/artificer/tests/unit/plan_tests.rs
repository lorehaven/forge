//! Tests of `artificer::plan`.

use artificer::config::Limits;

use artificer::plan::*;

fn step(files: &[&str]) -> Step {
    Step {
        title: "t".into(),
        files: files.iter().map(std::string::ToString::to_string).collect(),
        context_files: vec![],
        instructions: "i".into(),
        behaviors: vec![],
        public_api: vec![],
        size_estimate: 50,
    }
}

#[quench_test::test]
fn only_the_word_marks_a_step_as_testing_work() {
    for yes in ["Add unit tests", "Testing the parser", "Write a test"] {
        assert!(about_tests(yes), "{yes}");
    }
    for no in [
        "Keep the latest entry",
        "Add `test_connection`",
        "Handle attestation",
    ] {
        assert!(!about_tests(no), "{no}");
    }
}

#[quench_test::test]
fn a_small_main_only_step_after_the_first_is_refused() {
    let limits = Limits::default();
    let mut wiring = step(&["src/main.rs"]);
    wiring.title = "u".into();
    wiring.size_estimate = 15;
    let mut lib = step(&["src/lib.rs"]);
    lib.title = "lib".into();
    let plan = Plan {
        summary: "s".into(),
        steps: vec![lib, wiring],
        folded: Vec::new(),
    };
    assert!(validate(&plan, &limits).is_ok(), "buildable as it is");
    assert!(
        badly_cut(&plan, &limits)
            .unwrap()
            .contains("fold the wiring")
    );
}

#[quench_test::test]
fn validation_catches_empty_unsafe_and_test_files_and_flags_large_steps() {
    let limits = Limits {
        max_steps: 2,
        max_step_lines: 100,
        ..Limits::default()
    };
    let plan = |steps| Plan {
        summary: "s".into(),
        steps,
        folded: Vec::new(),
    };
    assert!(validate(&plan(vec![]), &limits).is_err());
    assert!(
        validate(
            &plan(vec![step(&["a"]), step(&["b"]), step(&["c"])]),
            &limits
        )
        .is_err()
    );
    assert!(validate(&plan(vec![step(&[])]), &limits).is_err());
    assert!(validate(&plan(vec![step(&["../x"])]), &limits).is_err());
    assert!(validate(&plan(vec![step(&["tests/a.rs"])]), &limits).is_err());
    let mut big = step(&["src/a.rs"]);
    big.size_estimate = 300;
    let big = plan(vec![big]);
    assert!(validate(&big, &limits).is_ok());
    assert!(badly_cut(&big, &limits).unwrap().contains("split"));
    let fine = plan(vec![step(&["src/a.rs"])]);
    assert!(validate(&fine, &limits).is_ok() && badly_cut(&fine, &limits).is_none());
    let mut tests_step = step(&["src/a.rs"]);
    tests_step.title = "Add unit tests".into();
    assert!(
        validate(&plan(vec![tests_step]), &limits)
            .unwrap_err()
            .to_string()
            .contains("written separately")
    );
}

#[quench_test::test]
fn a_step_about_tests_is_folded_into_its_neighbour_with_its_behaviours() {
    let limits = Limits::default();
    let named = |title: &str, file: &str, behavior: &str| {
        let mut s = step(&[file]);
        s.title = title.into();
        s.instructions = format!("do {title}");
        s.behaviors = vec![behavior.into()];
        s.size_estimate = 10;
        s
    };
    let plan = |steps| Plan {
        summary: "s".into(),
        steps,
        folded: Vec::new(),
    };
    let parse = named("Parse", "src/lib.rs", "reads a line");
    let errors = named("Add error tests", "src/error.rs", "a bad line is an error");
    let folded = fold_test_steps(&plan(vec![parse.clone(), errors.clone()]), &limits).unwrap();
    assert_eq!(folded.steps.len(), 1);
    assert_eq!(folded.folded, ["Add error tests"]);
    let one = &folded.steps[0];
    assert_eq!(one.title, "Parse");
    assert_eq!(one.files, ["src/lib.rs", "src/error.rs"]);
    assert_eq!(one.behaviors, ["reads a line", "a bad line is an error"]);
    assert_eq!(one.instructions, "do Parse\ndo Add error tests");
    assert_eq!(one.size_estimate, 20);
    // a first step goes into the one after it
    let first = fold_test_steps(&plan(vec![errors.clone(), parse.clone()]), &limits).unwrap();
    assert_eq!(first.steps[0].title, "Parse");
    assert_eq!(first.steps[0].instructions, "do Add error tests\ndo Parse");
    // nothing to take it, nothing to fold, or another fault
    assert!(fold_test_steps(&plan(vec![errors]), &limits).is_none());
    assert!(fold_test_steps(&plan(vec![parse.clone()]), &limits).is_none());
    let in_tests = named("Add tests", "tests/a.rs", "x");
    assert!(fold_test_steps(&plan(vec![parse, in_tests]), &limits).is_none());
}

#[quench_test::test]
fn a_step_that_repeats_an_earlier_one_is_rejected() {
    let limits = Limits::default();
    let mut a = step(&["src/lib.rs"]);
    a.title = "Add format function".into();
    a.public_api = vec!["pub fn format_counts() -> String".into()];
    let mut b = a.clone();
    b.title = "ADD FORMAT FUNCTION".into();
    let plan = |steps| Plan {
        summary: "s".into(),
        steps,
        folded: Vec::new(),
    };
    assert!(
        validate(&plan(vec![a.clone(), b]), &limits)
            .unwrap_err()
            .to_string()
            .contains("repeats step 1")
    );
    let mut c = step(&["src/lib.rs"]);
    c.title = "Something else".into();
    c.public_api.clone_from(&a.public_api);
    assert!(
        validate(&plan(vec![a.clone(), c]), &limits).is_err(),
        "same API under another title"
    );
    let mut extends = step(&["src/lib.rs"]);
    extends.title = "Add lists".into();
    extends.public_api.clone_from(&a.public_api);
    extends.behaviors = vec!["a run of '- ' lines is one list".into()];
    assert!(
        validate(&plan(vec![a.clone(), extends.clone()]), &limits).is_ok(),
        "the same function with a new behaviour is the next step, not a repeat"
    );
    let mut again = extends.clone();
    again.title = "Lists once more".into();
    assert!(validate(&plan(vec![a.clone(), extends, again]), &limits).is_err());
    let mut d = step(&["src/lib.rs"]);
    d.title = "Parse".into();
    d.public_api = vec!["pub fn parse() {}".into()];
    assert!(validate(&plan(vec![a, d]), &limits).is_ok());
}

#[quench_test::test]
fn steps_from_older_plans_without_the_new_fields_still_parse() {
    let step: Step = quench_serde::json::from_str(
        r#"{"title":"t","files":["a"],"context_files":[],"instructions":"i"}"#,
    )
    .unwrap();
    assert!(step.behaviors.is_empty() && step.size_estimate == 0);
}

fn titled(title: &str, files: &[&str], size: u32) -> Step {
    Step {
        title: title.into(),
        files: files.iter().map(|f| (*f).to_string()).collect(),
        context_files: vec!["src/lib.rs".into()],
        instructions: format!("do {title}"),
        behaviors: vec![format!("{title} works")],
        public_api: Vec::new(),
        size_estimate: size,
    }
}

const BROKEN_CALLER: &str = "`cargo check --all-targets --quiet` fails:\nerror[E0609]: no field `root` on type `FileStorageInfo`\n  --> src/application.rs:650:35\n   |\n650 |         println!(\"{}\", s.root);\nerror[E0609]: no field `root`\n  --> src/application.rs:700:9\nerror: could not compile\n  --> tests/cli.rs:4:1\n";

#[quench_test::test]
fn the_files_a_build_error_names_are_listed_once_in_order() {
    assert_eq!(
        error_files(BROKEN_CALLER),
        ["src/application.rs", "tests/cli.rs"]
    );
    assert!(
        error_files("error: could not compile\n  --> /rustc/x/library/core.rs:1:1\n").is_empty()
    );
    assert!(error_files("no diagnostics here").is_empty());
}

#[quench_test::test]
fn a_step_that_broke_a_file_of_a_later_step_is_merged_with_it() {
    let plan = Plan {
        summary: "s".into(),
        steps: vec![
            titled("types and api", &["src/api/files_api.rs"], 80),
            titled("cli", &["src/cli.rs"], 30),
            titled("handlers", &["src/application.rs", "src/cli.rs"], 90),
            titled("tests", &["tests/cli.rs"], 20),
        ],
        folded: Vec::new(),
    };
    let merged = merge_for_compile(&plan, 0, BROKEN_CALLER).expect("merged");
    // the failed step takes the owners of the two files that its errors are in, the step it has nothing to do with stays
    assert_eq!(
        merged.steps.len(),
        2,
        "{:?}",
        merged.steps.iter().map(|s| &s.title).collect::<Vec<_>>()
    );
    let first = &merged.steps[0];
    assert_eq!(first.title, "types and api + handlers + tests");
    assert_eq!(
        first.files,
        [
            "src/api/files_api.rs",
            "src/application.rs",
            "src/cli.rs",
            "tests/cli.rs"
        ]
    );
    assert_eq!(
        first.size_estimate, 190,
        "the sum, and not sent back to be split"
    );
    assert_eq!(first.behaviors.len(), 3);
    assert!(first.instructions.contains("do handlers"));
    assert!(
        !first.context_files.iter().any(|f| first.files.contains(f)),
        "{:?}",
        first.context_files
    );
    assert_eq!(merged.steps[1].title, "cli");
    // steps before the failed one are not part of what remains
    let later = merge_for_compile(&plan, 1, "  --> src/application.rs:1:1\n").unwrap();
    assert_eq!(later.steps[0].title, "cli + handlers");
    assert_eq!(later.steps.len(), 2);
}

#[quench_test::test]
fn a_failure_with_another_cause_is_not_merged() {
    let plan = Plan {
        summary: "s".into(),
        steps: vec![
            titled("a", &["src/a.rs"], 10),
            titled("b", &["src/b.rs"], 10),
        ],
        folded: Vec::new(),
    };
    // the error is in the step's own file
    assert!(merge_for_compile(&plan, 0, "  --> src/a.rs:3:1\n").is_none());
    // in the file of a step that is finished
    assert!(merge_for_compile(&plan, 1, "  --> src/a.rs:3:1\n").is_none());
    // no file at all, or a step that does not exist
    assert!(merge_for_compile(&plan, 0, "assertion failed: left == right").is_none());
    assert!(merge_for_compile(&plan, 5, "  --> src/b.rs:3:1\n").is_none());
    // a merge needs a later step: the last step cannot be merged forward
    assert!(merge_for_compile(&plan, 1, "  --> src/a.rs:3:1\n").is_none());
}

#[quench_test::test]
fn a_file_that_no_step_owns_goes_into_the_merged_step() {
    let plan = Plan {
        summary: "s".into(),
        steps: vec![
            titled("api", &["src/api.rs"], 40),
            titled("handlers", &["src/app.rs"], 30),
            titled("later", &["src/later.rs"], 10),
        ],
        folded: Vec::new(),
    };
    // the old tests of the project fail to build with the new signatures, and no step names them
    let output =
        "error[E0061]\n  --> src/app.rs:5:1\nerror[E0061]\n  --> tests/unit/api_tests.rs:124:23\n";
    let merged = merge_for_compile(&plan, 0, output).expect("merged");
    assert_eq!(merged.steps.len(), 2);
    assert_eq!(merged.steps[0].title, "api + handlers");
    assert_eq!(
        merged.steps[0].files,
        ["src/api.rs", "tests/unit/api_tests.rs", "src/app.rs"]
    );
    // alone, the unowned file is reason enough: the step takes it and no step is merged
    let alone = merge_for_compile(&plan, 0, "  --> tests/unit/api_tests.rs:1:1\n").expect("merged");
    assert_eq!(alone.steps[0].title, "api");
    assert!(
        alone.steps[0]
            .files
            .contains(&"tests/unit/api_tests.rs".to_string())
    );
    assert_eq!(alone.steps.len(), 3);
}

#[quench_test::test]
fn paths_in_the_output_are_made_relative_to_the_project() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/app.rs"), "").unwrap();
    let output = "error[E0061]\n  --> cli/tool/src/app.rs:5:1\n   |\n  --> cli/tool/src/gone.rs:1:1\n  --> src/app.rs:2:2\n";
    let fixed = project_relative(output, dir.path());
    assert_eq!(error_files(&fixed), ["src/app.rs"], "{fixed}");
    assert!(fixed.contains("  --> src/app.rs:5:1"), "{fixed}");
}

#[quench_test::test]
fn a_failed_test_target_names_its_file() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::create_dir_all(dir.path().join("tests")).unwrap();
    std::fs::write(dir.path().join("tests/network.rs"), "").unwrap();
    let output = "error: test failed, to rerun pass `--test network`\nerror: test failed, to rerun pass `--test gone`\n";
    assert_eq!(
        error_files(&project_relative(output, dir.path())),
        ["tests/network.rs"]
    );
}

#[quench_test::test]
fn steps_that_cannot_compile_apart_become_one_step_and_the_rest_stay() {
    let plan = Plan {
        summary: "s".into(),
        steps: vec![
            titled("api", &["src/api.rs"], 80),
            titled("cli", &["src/cli.rs"], 30),
            titled("handlers", &["src/app.rs", "src/cli.rs"], 90),
            titled("docs", &["README.md"], 5),
        ],
        folded: Vec::new(),
    };
    // the groups of the planner: one real one, one with a step that does not exist, one with a step already taken
    let merged = merge_coupled(&plan, &[vec![3, 1], vec![2, 9], vec![1, 4]]);
    assert_eq!(
        merged
            .steps
            .iter()
            .map(|s| s.title.as_str())
            .collect::<Vec<_>>(),
        ["api + handlers", "cli", "docs"]
    );
    assert_eq!(merged.steps[0].size_estimate, 170, "the sum, not cut again");
    assert_eq!(
        merged.steps[0].files,
        ["src/api.rs", "src/app.rs", "src/cli.rs"]
    );
    // no group, or a group of one: the plan is as it was
    assert_eq!(merge_coupled(&plan, &[]).steps.len(), 4);
    assert_eq!(merge_coupled(&plan, &[vec![2], vec![]]).steps.len(), 4);
}
