//! Tests of `artificer::edits`.

use artificer::edits::*;

fn block(path: &str, search: &str, replace: &str) -> String {
    format!("{path}\n<<<<<<< SEARCH\n{search}=======\n{replace}>>>>>>> REPLACE\n")
}

#[quench_test::test]
fn parses_plain_and_fenced_blocks() {
    let text = format!(
        "Here you go:\n\n```rust\n{}```\n\n**src/b.rs**\n```\n<<<<<<< SEARCH\n=======\nfn b() {{}}\n>>>>>>> REPLACE\n```\n",
        block("src/a.rs", "let x = 1;\n", "let x = 2;\n")
    );
    let edits = parse(&text);
    assert_eq!(edits.len(), 2);
    assert_eq!(edits[0].path, "src/a.rs");
    assert_eq!(edits[0].search, vec!["let x = 1;"]);
    assert_eq!(edits[0].replace, vec!["let x = 2;"]);
    assert_eq!(edits[1].path, "src/b.rs");
    assert!(edits[1].search.is_empty());
}

#[quench_test::test]
fn decorated_file_names_are_reduced_to_the_path() {
    for (line, want) in [
        ("<file src/tokenizer.rs>", "src/tokenizer.rs"),
        ("<file path>src/tokenizer.rs>", "src/tokenizer.rs"),
        ("**src/a.rs**", "src/a.rs"),
        ("File: `src/a.rs`:", "src/a.rs"),
        ("Cargo.toml", "Cargo.toml"),
        ("./src/a.rs", "./src/a.rs"),
    ] {
        assert_eq!(clean_path(line), want, "{line}");
    }
}

#[quench_test::test]
fn ignores_an_unterminated_block() {
    assert!(parse("a.rs\n<<<<<<< SEARCH\nfoo\n=======\nbar\n").is_empty());
}

#[quench_test::test]
fn replaces_exactly_and_keeps_the_rest() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(dir.path().join("a.rs"), "fn a() {\n    1\n}\nfn b() {}\n").unwrap();
    let edits = parse(&block("a.rs", "    1\n", "    2\n"));
    let changed = apply(dir.path(), &edits, None).unwrap();
    assert_eq!(changed, vec!["a.rs"]);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("a.rs")).unwrap(),
        "fn a() {\n    2\n}\nfn b() {}\n"
    );
}

#[quench_test::test]
fn tolerates_wrong_indentation_when_unambiguous() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(dir.path().join("a.rs"), "fn a() {\n    let x = 1;\n}\n").unwrap();
    let edits = parse(&block("a.rs", "let x = 1;\n", "let x = 2;\n"));
    apply(dir.path(), &edits, None).unwrap();
    assert!(
        std::fs::read_to_string(dir.path().join("a.rs"))
            .unwrap()
            .contains("let x = 2;")
    );
}

#[quench_test::test]
fn a_missing_file_is_created_even_if_search_has_text() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let edits = parse(&block(
        "src/new.rs",
        "=== src/new.rs === (does not exist yet)\n",
        "pub fn n() {}\n",
    ));
    apply(dir.path(), &edits, None).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("src/new.rs")).unwrap(),
        "pub fn n() {}\n"
    );
}

#[quench_test::test]
fn creates_a_file_with_an_empty_search() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let edits = parse(&block("src/new.rs", "", "pub fn n() {}\n"));
    apply(dir.path(), &edits, None).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("src/new.rs")).unwrap(),
        "pub fn n() {}\n"
    );
}

#[quench_test::test]
fn an_empty_search_rewrites_an_existing_file_unless_it_truncates() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(dir.path().join("a.rs"), "x\n").unwrap();
    apply(dir.path(), &parse(&block("a.rs", "", "y\nz\n")), None).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("a.rs")).unwrap(),
        "y\nz\n"
    );

    let long: String = (0..20).map(|i| format!("line {i}\n")).collect();
    std::fs::write(dir.path().join("b.rs"), &long).unwrap();
    let errs = apply(dir.path(), &parse(&block("b.rs", "", "only\n")), None).unwrap_err();
    assert!(errs[0].contains("truncation"));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("b.rs")).unwrap(),
        long
    );
}

#[quench_test::test]
fn an_empty_block_changes_nothing_in_a_file_that_exists() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let long: String = (0..20).map(|i| format!("line {i}\n")).collect();
    for (name, text) in [("long.rs", long.as_str()), ("short.rs", "x")] {
        std::fs::write(dir.path().join(name), text).unwrap();
        let edits = parse(&block(name, "", ""));
        assert_eq!(edits.len(), 1);
        let allowed = ["other.rs".to_string()];
        assert!(
            apply(dir.path(), &edits, Some(&allowed))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join(name)).unwrap(),
            text
        );
    }
    // a file that is not there yet is still created
    apply(dir.path(), &parse(&block("new.rs", "", "")), None).unwrap();
    assert!(dir.path().join("new.rs").is_file());
}

#[quench_test::test]
fn rejects_ambiguous_and_missing_matches_and_writes_nothing() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(dir.path().join("a.rs"), "x\nx\ny\n").unwrap();
    let text = format!(
        "{}{}",
        block("a.rs", "x\n", "z\n"),
        block("a.rs", "nope\n", "z\n")
    );
    let errs = apply(dir.path(), &parse(&text), None).unwrap_err();
    assert_eq!(errs.len(), 2);
    assert!(errs[0].contains("matches 2 places"));
    assert!(errs[1].contains("does not match"));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("a.rs")).unwrap(),
        "x\nx\ny\n"
    );
}

#[quench_test::test]
fn a_block_under_the_wrong_name_is_told_where_its_lines_are() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    for (name, text) in [
        ("a.rs", "x\nx\n"),
        ("t.rs", "    assert_one();\nboth\n"),
        ("u.rs", "both\n"),
        ("closed.rs", "hidden\n"),
    ] {
        std::fs::write(dir.path().join(name), text).unwrap();
    }
    let allowed = ["a.rs", "t.rs", "u.rs", "gone.rs"].map(String::from);
    let refused = |text: &str| {
        let errs = apply(dir.path(), &parse(text), Some(&allowed)).unwrap_err();
        errs.last().unwrap().clone()
    };
    let told = refused(&block("a.rs", "assert_one();\n", "assert_two();\n"));
    assert!(
        told.starts_with("block 1 (a.rs): the SEARCH section"),
        "{told}"
    );
    assert!(told.contains("These lines are in `t.rs`"), "{told}");
    // in two other files, in none, only in one the step may not edit, or twice in its own: nothing to point at
    for (search, file) in [
        ("both\n", "a.rs"),
        ("nowhere\n", "a.rs"),
        ("hidden\n", "a.rs"),
        ("x\n", "a.rs"),
    ] {
        let told = refused(&block(file, search, "y\n"));
        assert!(!told.contains("These lines are in"), "{told}");
    }
    // lines an earlier block of the reply took away are no longer there
    let text = format!(
        "{}{}",
        block("t.rs", "assert_one();\n", "gone();\n"),
        block("a.rs", "assert_one();\n", "y\n")
    );
    assert!(!refused(&text).contains("These lines are in"));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("t.rs")).unwrap(),
        "    assert_one();\nboth\n"
    );
}

#[quench_test::test]
fn rejects_paths_outside_the_tree_or_the_step() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    for bad in ["../x.rs", "/etc/passwd", ".git/config", "a/../../x"] {
        let errs = apply(dir.path(), &parse(&block(bad, "", "x\n")), None).unwrap_err();
        assert_eq!(errs.len(), 1, "{bad}");
    }
    let allowed = vec!["a.rs".to_string()];
    let errs = apply(
        dir.path(),
        &parse(&block("b.rs", "", "x\n")),
        Some(&allowed),
    )
    .unwrap_err();
    assert!(errs[0].contains("you may only edit: a.rs"));
    assert!(!dir.path().join("b.rs").exists());
}

#[quench_test::test]
fn a_file_without_a_final_newline_keeps_that() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(dir.path().join("a.txt"), "one\ntwo").unwrap();
    apply(
        dir.path(),
        &parse(&block("a.txt", "two\n", "three\n")),
        None,
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "one\nthree"
    );
}
