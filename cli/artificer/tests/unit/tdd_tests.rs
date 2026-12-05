//! Tests of `artificer::tdd`.

use artificer::tdd::*;

#[quench_test::test]
fn only_numbered_step_files_count_as_step_tests() {
    assert_eq!(step_number("tests/s03_word_frequencies.rs"), Some(3));
    assert_eq!(step_number(&test_path(12, "x")), Some(12));
    for own in [
        "tests/sanitize.rs",
        "tests/s3_x.rs",
        "tests/smoke_test.rs",
        "tests/s01_dir/x.rs",
        "src/s01_x.rs",
    ] {
        assert_eq!(step_number(own), None, "{own}");
    }
}

#[quench_test::test]
fn a_manifest_without_automatic_tests_gets_a_target_for_a_new_test_file() {
    let manifest = "[package]\nname = \"m\"\nautotests = false\n\n[[test]]\nname = \"unit\"\npath = \"tests/unit.rs\"\nharness = false\n";
    let updated = register_target(manifest, "tests/s01_a.rs").unwrap();
    let table = quench_serde::toml::parse(&updated).unwrap();
    let targets = table["test"].as_array().unwrap();
    assert_eq!(targets.len(), 2);
    assert_eq!(targets[1]["path"].as_str(), Some("tests/s01_a.rs"));
    assert!(
        targets[1].get("harness").is_none(),
        "the step's tests use the normal harness"
    );
    assert_eq!(register_target(&updated, "tests/s01_a.rs"), None);
    assert_eq!(
        register_target("[package]\nname = \"m\"\n", "tests/s01_a.rs"),
        None
    );
}

#[quench_test::test]
fn test_paths_are_short_slugs() {
    assert_eq!(
        test_path(3, "Implement the Word-Frequency counter (v2)!"),
        "tests/s03_implement_the_word_frequency_counter.rs"
    );
    assert_eq!(test_path(1, "???"), "tests/s01_step.rs");
}

#[quench_test::test]
fn extracts_the_first_fenced_block() {
    let reply = "Here:\n```rust\nuse a::b;\n#[test]\nfn t() {}\n```\nnotes\n```\nignored\n```\n";
    assert_eq!(
        extract_code(reply).unwrap(),
        "use a::b;\n#[test]\nfn t() {}\n"
    );
    assert_eq!(
        extract_code("#[test]\nfn t() {}").unwrap(),
        "#[test]\nfn t() {}\n"
    );
    assert!(extract_code("no code here").is_none());
    assert!(extract_code("```rust\n```").is_none());
}

#[quench_test::test]
fn only_codeless_errors_count_as_syntax_errors() {
    let out = "error[E0432]: unresolved import `x`\nerror: expected one of `!` or `::`, found `}`\nerror[E0765]: unterminated double quote string\nerror[E0599]: no method named `f`\nerror: process didn't exit successfully: `rustc --crate-name t` (exit status: 1)\nerror: could not compile `p` (test \"t\") due to 2 previous errors\n";
    assert_eq!(
        syntax_errors(out),
        vec![
            "error: expected one of `!` or `::`, found `}`",
            "error[E0765]: unterminated double quote string"
        ]
    );
}

#[quench_test::test]
fn failed_tests_are_read_from_libtest_output() {
    let output = "running 3 tests\n.FF\nfailures:\n\n---- b stdout ----\n\nthread 'b' panicked\n\n---- inner::c stdout ----\n\nfailures:\n    b\n    inner::c\n";
    assert_eq!(failed_tests(output), ["b", "c"]);
    assert!(failed_tests("test result: ok. 3 passed").is_empty());
}

#[quench_test::test]
fn detects_the_project() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = \"word-stats\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), "").unwrap();
    let info = ProjectInfo::detect(dir.path());
    assert_eq!(
        (info.name.as_str(), info.has_lib, info.has_bin),
        ("word-stats", true, false)
    );
    assert_eq!(info.ident(), "word_stats");
}
