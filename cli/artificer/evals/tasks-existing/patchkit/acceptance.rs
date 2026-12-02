use patchkit::edits::{Change, Edit, apply, preview};
use std::path::Path;

fn edit(path: &str, search: &[&str], replace: &[&str]) -> Edit {
    Edit {
        path: path.to_string(),
        search: search.iter().map(|s| s.to_string()).collect(),
        replace: replace.iter().map(|s| s.to_string()).collect(),
    }
}

fn project(files: &[(&str, &str)]) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "patchkit-acceptance-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    for (path, text) in files {
        let full = dir.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn read(dir: &Path, path: &str) -> Option<String> {
    std::fs::read_to_string(dir.join(path)).ok()
}

fn plain(path: &str, added: usize, removed: usize) -> Change {
    Change { path: path.to_string(), added, removed, warnings: Vec::new() }
}

#[test]
fn counts_changes_per_file_sorted_and_writes_nothing() {
    let dir = project(&[("src/b.rs", "one\ntwo\nthree\n"), ("src/a.rs", "x\nx\ny\n")]);
    let edits = [
        edit("src/b.rs", &["two"], &["TWO", "extra"]),
        edit("src/a.rs", &["x", "x"], &["x"]),
        edit("src/new.rs", &[], &["n1", "n2"]),
    ];
    let found = preview(&dir, &edits).unwrap();
    assert_eq!(
        found,
        vec![plain("src/a.rs", 0, 1), plain("src/b.rs", 2, 1), plain("src/new.rs", 2, 0)]
    );
    assert_eq!(read(&dir, "src/b.rs").unwrap(), "one\ntwo\nthree\n");
    assert_eq!(read(&dir, "src/a.rs").unwrap(), "x\nx\ny\n");
    assert_eq!(read(&dir, "src/new.rs"), None);
}

#[test]
fn several_blocks_for_one_file_give_one_change_and_no_change_is_left_out() {
    let dir = project(&[("src/a.rs", "a\nb\nc\n"), ("src/same.rs", "s\n")]);
    let edits = [
        edit("src/a.rs", &["a"], &["A"]),
        edit("src/a.rs", &["c"], &["C"]),
        edit("src/same.rs", &["s"], &["s"]),
    ];
    assert_eq!(preview(&dir, &edits).unwrap(), vec![plain("src/a.rs", 2, 2)]);
}

#[test]
fn a_block_that_is_undone_by_a_later_one_changes_nothing() {
    let dir = project(&[("src/a.rs", "a\n")]);
    let edits = [edit("src/a.rs", &["a"], &["b"]), edit("src/a.rs", &["b"], &["a"])];
    assert_eq!(preview(&dir, &edits).unwrap(), Vec::<Change>::new());
}

#[test]
fn errors_are_those_of_apply() {
    let dir = project(&[("src/a.rs", "a\n")]);
    let edits = [
        edit("src/a.rs", &["nope"], &["b"]),
        edit("../out.rs", &[], &["x"]),
        edit("src/a.rs", &["a"], &["z"]),
    ];
    let previewed = preview(&dir, &edits).unwrap_err();
    assert_eq!(previewed.len(), 2, "{previewed:?}");
    assert_eq!(apply(&dir, &edits, None).unwrap_err(), previewed);
    assert_eq!(read(&dir, "src/a.rs").unwrap(), "a\n");
}

#[test]
fn existing_tests_are_checked_for_weakening_and_new_ones_are_not() {
    let test = "#[test]\nfn a() {\n    assert_eq!(1, 1);\n}\n#[test]\nfn b() {\n    assert!(true == true);\n}\n";
    let dir = project(&[("tests/t.rs", test), ("src/lib.rs", test)]);
    let weaker = edit("tests/t.rs", &[], &["#[test]", "fn a() {}"]);
    let found = preview(&dir, std::slice::from_ref(&weaker)).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].warnings,
        patchkit::checks::check_test_edit(test, "#[test]\nfn a() {}\n")
    );
    assert!(!found[0].warnings.is_empty());
    let elsewhere = edit("src/lib.rs", &[], &["#[test]", "fn a() {}"]);
    assert!(preview(&dir, &[elsewhere]).unwrap()[0].warnings.is_empty());
    let fresh = edit("tests/new.rs", &[], &["fn helper() {}"]);
    assert_eq!(preview(&dir, &[fresh]).unwrap(), vec![plain("tests/new.rs", 1, 0)]);
}

#[test]
fn preview_matches_what_apply_then_does() {
    let dir = project(&[("src/a.rs", "keep\nold\nkeep\n")]);
    let edits = [edit("src/a.rs", &["old"], &["new", "keep"])];
    assert_eq!(preview(&dir, &edits).unwrap(), vec![plain("src/a.rs", 2, 1)]);
    assert_eq!(apply(&dir, &edits, None).unwrap(), vec!["src/a.rs".to_string()]);
    assert_eq!(read(&dir, "src/a.rs").unwrap(), "keep\nnew\nkeep\nkeep\n");
}
