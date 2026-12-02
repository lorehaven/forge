//! Tests of `artificer::finalize`.

use artificer::finalize::*;

#[quench_test::test]
fn requirements_about_the_work_itself_are_left_out() {
    for noise in [
        "The crate includes unit tests.",
        "Add unit tests.",
        "The tokenizer module must include unit tests.",
        "Tests are added for every function.",
        "Existing tests must continue to pass.",
        "The existing tests must continue to work.",
        "Existing behavior of the `inventory` crate must remain unchanged.",
        "The existing behaviour of the inventory library must remain working.",
        "The public API of the `mean` function must remain unchanged.",
    ] {
        assert!(is_process_fact(noise), "{noise}");
    }
    for real in [
        "The `test` subcommand prints the number of tests found.",
        "If N is not a valid task number, the command exits with code 1.",
        "Items whose quantity drops to 0 must remain in the inventory.",
        "The output keeps the existing order of the input lines.",
        "`add` appends to an existing file and creates a missing one.",
    ] {
        assert!(!is_process_fact(real), "{real}");
    }
}

#[quench_test::test]
fn a_readme_keeps_its_own_code_blocks() {
    let inner =
        "# demo\n\n## Build\n\n```bash\ncargo build\n```\n\n## Use\n\n```\ndemo 1\n```\n\nDone.";
    let fenced = readme_text(&format!("Here it is:\n```markdown\n{inner}\n```\n")).unwrap();
    assert_eq!(fenced, format!("{inner}\n\n{README_MARKER}\n"));
    assert_eq!(readme_text(&format!("```\n{inner}\n```")).unwrap(), fenced);
    assert_eq!(readme_text(inner).unwrap(), fenced, "no outer fence");
    assert_eq!(readme_text("```markdown\n```"), None);
}

#[quench_test::test]
fn layout_facts_are_not_requirements() {
    assert!(is_layout_fact(
        "A Cargo.toml file must be included with appropriate metadata."
    ));
    assert!(is_layout_fact(
        "A main.rs file must implement the counting logic."
    ));
    assert!(is_layout_fact("The crate must be named wordcount."));
    assert!(!is_layout_fact(
        "The program must print a total line when multiple files are given."
    ));
}

/// The model writes an answer key by key in the order the schema sends: what a verdict rests on must come first.
#[quench_test::test]
fn the_reviewer_writes_its_evidence_before_its_verdict() {
    let sent = quench_serde::json::to_string(&artificer::llm::sorted(
        &checklist_schema()["properties"]["checks"]["items"]["properties"],
    ));
    let at = |key: &str| sent.find(&format!("\"{key}\"")).unwrap();
    assert!(at("requirement") < at("shown_by"), "{sent}");
    assert!(at("shown_by") < at("unshown"), "{sent}");
    assert!(at("unshown") < at("verdict"), "{sent}");
}

#[quench_test::test]
fn evidence_must_name_something_that_exists() {
    let outline = "src/lib.rs:\n  pub fn to_html(md: &str) -> String\n  fn inline(s: &str) -> String\n  pub fn \
                   run(name: &'static str)\n  #[derive(Debug, Clone)] pub struct Page { pub task: u32 }\n";
    let code = "=== tests/s01_blocks.rs ===\n#[test]\nfn headings() {\n    let page = render(\"# a\");\n    \
                assert_eq!(\n        page,\n        \"<h1>a</h1>\",\n    );\n    let n = Stats {\n        \
                added: 1,\n    };\n}\n";
    let tests = vec![
        "tests/s01_blocks.rs::headings".to_string(),
        "tests/s01_blocks.rs::lists".to_string(),
    ];
    let real = |evidence: &str| evidence_is_real(evidence, outline, code, &tests);
    for evidence in [
        "to_html",
        "`fn inline`",
        "Page",
        "The code outline shows `run` taking the name",
        "calls run(\"x\") from main",
        "tests/s01_blocks.rs::lists",
        "headings",
        // a line of a test file, also one that is no assertion, and one written over several lines
        "let page = render(\"# a\");",
        "assert_eq!(page, \"<h1>a</h1>\"",
        "Test: assert_eq!( page, ... )  and let page = render(\"# a\")",
        "#[derive(Debug, Clone)]",
        "pub task: u32",
        // a short line, quoted whole
        "added: 1,",
        // a file that holds tests
        "Multiple tests in tests/s01_blocks.rs",
        // a source file named on its own
        "src/lib.rs",
        "`src/lib.rs`",
    ] {
        assert!(real(evidence), "{evidence}");
    }
    for evidence in [
        "",
        // names that are nowhere in the project
        "escape_html",
        "tests/s09_none.rs::no_such_test",
        // words, also words that happen to name something
        "tests",
        // a source file that is not there, or one only mentioned
        "src/parser.rs",
        "The program is in src/lib.rs",
        "lib.rs",
        "Real runs of the built program: all 4 example runs matched the task",
        "No test or code evidence shows this; the page is not checked.",
        "The program can run and prints the inline text",
        // part of a short line
        "ed: 1",
        // how a statement opens
        "assert_eq!(",
        "assert_eq!(\n        other,\n        1\n    );",
        // an assertion that is not there, also one that calls what is
        "assert_eq!(page, \"<h2>a</h2>\");",
        "`assert_eq!(to_html(\"x\"), \"y\")`",
        // what a lifetime is followed by is not a declared name
        "str",
    ] {
        assert!(!real(evidence), "{evidence}");
    }
}
