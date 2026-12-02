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
