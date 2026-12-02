//! Tests of `artificer::repo`.

use std::path::Path;

mod tests {
    use super::*;
    use artificer::repo::*;

    #[quench_test::test]
    async fn sources_are_shown_whole_when_only_the_other_files_are_too_large() {
        let dir = quench_core::tmp::TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::create_dir_all(dir.path().join("tests")).unwrap();
        std::fs::write(dir.path().join("src/lib.rs"), "pub fn a() -> u8 { 41 }\n").unwrap();
        std::fs::write(dir.path().join("tests/big.rs"), "// x\n".repeat(100)).unwrap();

        let shown = repo_context(dir.path(), 200).await.unwrap();
        assert!(
            shown.contains("{ 41 }") && !shown.contains("// x"),
            "{shown}"
        );
        let outlined = repo_context(dir.path(), 10).await.unwrap();
        assert!(
            outlined.contains("pub fn a() -> u8") && !outlined.contains("41"),
            "{outlined}"
        );
    }

    fn read(dir: &Path, path: &str) -> Option<String> {
        std::fs::read_to_string(dir.join(path)).ok()
    }

    fn project() -> (quench_core::tmp::TempDir, Worktree) {
        let dir = quench_core::tmp::TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/a.rs"), "one\ntwo\nthree\n").unwrap();
        let wt = Worktree::plain(dir.path()).unwrap();
        (dir, wt)
    }

    #[quench_test::test]
    async fn plain_worktree_reverts_and_diffs_what_the_run_wrote() {
        let (dir, wt) = project();
        wt.write("src/a.rs", "one\nTWO\nthree\n").unwrap();
        wt.write("src/b.rs", "new\n").unwrap();
        let diff = wt.diff().await.unwrap();
        assert!(
            diff.contains("-two") && diff.contains("+TWO") && diff.contains("src/b.rs (new file)"),
            "{diff}"
        );
        assert!(wt.reset().await.unwrap().is_empty());
        assert_eq!(read(dir.path(), "src/a.rs").unwrap(), "one\ntwo\nthree\n");
        assert_eq!(read(dir.path(), "src/b.rs"), None);

        wt.write("src/a.rs", "kept\n").unwrap();
        wt.commit("step").await.unwrap();
        wt.write("src/a.rs", "again\n").unwrap();
        wt.remove("src/a.rs").unwrap();
        wt.reset().await.unwrap();
        assert_eq!(read(dir.path(), "src/a.rs").unwrap(), "kept\n");
    }

    #[quench_test::test]
    async fn what_someone_else_writes_survives_a_reset() {
        let (dir, wt) = project();
        wt.write("src/b.rs", "the run's\n").unwrap();
        // a person works in the same directory
        std::fs::write(dir.path().join("notes.txt"), "mine\n").unwrap();
        std::fs::write(dir.path().join("src/a.rs"), "edited by hand\n").unwrap();
        assert!(!wt.diff().await.unwrap().contains("by hand"));
        assert!(wt.reset().await.unwrap().is_empty());
        assert_eq!(read(dir.path(), "notes.txt").unwrap(), "mine\n");
        assert_eq!(read(dir.path(), "src/a.rs").unwrap(), "edited by hand\n");
        assert_eq!(read(dir.path(), "src/b.rs"), None);

        // a file both wrote to stays as the person left it, and the version from before the run is handed back
        wt.write("src/a.rs", "the run's\n").unwrap();
        std::fs::write(dir.path().join("src/a.rs"), "the person's\n").unwrap();
        let kept = wt.reset().await.unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].before.as_deref(), Some(&b"edited by hand\n"[..]));
        assert_eq!(read(dir.path(), "src/a.rs").unwrap(), "the person's\n");
    }

    #[quench_test::test]
    async fn a_file_changed_under_the_runs_hands_is_not_overwritten() {
        let (dir, wt) = project();
        let a = vec!["src/a.rs".to_string()];
        // changed after the run read it, before it wrote
        wt.look(&a).unwrap();
        std::fs::write(dir.path().join("src/a.rs"), "meanwhile\n").unwrap();
        let error = wt.write("src/a.rs", "overwrite\n").unwrap_err();
        assert_eq!(error.downcast_ref::<Foreign>(), Some(&Foreign(a.clone())));
        assert_eq!(read(dir.path(), "src/a.rs").unwrap(), "meanwhile\n");
        // looking again takes the new version as the basis
        wt.look(&a).unwrap();
        wt.write("src/a.rs", "built on it\n").unwrap();
        // changed after the run wrote it
        std::fs::write(dir.path().join("src/a.rs"), "and again\n").unwrap();
        assert!(wt.look(&a).is_err());
        assert!(wt.write("src/a.rs", "no\n").is_err());
        assert_eq!(read(dir.path(), "src/a.rs").unwrap(), "and again\n");
    }

    #[quench_test::test]
    async fn tools_may_not_rewrite_other_peoples_files() {
        let (dir, wt) = project();
        wt.write("src/b.rs", "run\n").unwrap();
        let before = wt.before_tool();
        std::fs::write(dir.path().join("src/a.rs"), "reformatted\n").unwrap();
        std::fs::write(dir.path().join("src/b.rs"), "run, formatted\n").unwrap();
        wt.after_tool(before, Others::Restore).unwrap();
        assert_eq!(read(dir.path(), "src/a.rs").unwrap(), "one\ntwo\nthree\n");
        assert_eq!(read(dir.path(), "src/b.rs").unwrap(), "run, formatted\n");

        // a fix the compiler asked for becomes the run's change, and is undone with it
        let before = wt.before_tool();
        std::fs::write(dir.path().join("src/a.rs"), "fixed\n").unwrap();
        wt.after_tool(before, Others::Adopt).unwrap();
        wt.reset().await.unwrap();
        assert_eq!(read(dir.path(), "src/a.rs").unwrap(), "one\ntwo\nthree\n");
        assert_eq!(read(dir.path(), "src/b.rs"), None);
    }

    #[quench_test::test]
    async fn a_stop_while_a_tool_works_does_not_blame_someone_else() {
        let (dir, wt) = project();
        wt.write("src/a.rs", "unformatted\n").unwrap();
        let _stopped_before_accounting = wt.before_tool();
        std::fs::write(dir.path().join("src/a.rs"), "formatted\n").unwrap();
        assert!(wt.reset().await.unwrap().is_empty());
        assert_eq!(read(dir.path(), "src/a.rs").unwrap(), "one\ntwo\nthree\n");
    }

    #[quench_test::test]
    async fn run_directories_inside_a_project_are_not_part_of_it() {
        let (dir, _) = project();
        for path in [
            ".artificer/runs/r1/log.jsonl",
            "run/runs/r2/log.jsonl",
            "run/.artificer-run-dir",
        ] {
            let full = dir.path().join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, "x").unwrap();
        }
        assert_eq!(walk_files(dir.path()), vec!["src/a.rs"]);
    }
}

mod git_tests {
    use artificer::repo::*;

    /// Makes real commits in a temporary repository, so it is not part of the default run: `cargo test -- --ignored`.
    #[quench_test::test]
    #[ignore = "creates git commits in a temp repository; run explicitly with --ignored"]
    async fn git_worktree_isolates_commits_and_reverts() {
        let root = quench_core::tmp::TempDir::new().unwrap();
        let repo = root.path().join("repo");
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::write(repo.join("src/lib.rs"), "pub fn a() {}\n").unwrap();
        git(&repo, &["init", "-q"]).await.unwrap();
        git(&repo, &["add", "-A"]).await.unwrap();
        git(&repo, &["commit", "-q", "-m", "init"]).await.unwrap();

        let wt = Worktree::create(&repo, &root.path().join("wts"), "r1")
            .await
            .unwrap();
        assert_eq!(wt.branch, "artificer/r1");
        assert!(wt.dir.join("src/lib.rs").exists());

        std::fs::write(wt.dir.join("src/lib.rs"), "pub fn a() {}\npub fn b() {}\n").unwrap();
        std::fs::write(wt.dir.join("Cargo.lock"), "generated\n").unwrap();
        let diff = wt.diff().await.unwrap();
        assert!(
            diff.contains("+pub fn b() {}") && !diff.contains("Cargo.lock"),
            "{diff}"
        );

        wt.reset().await.unwrap();
        assert_eq!(
            std::fs::read_to_string(wt.dir.join("src/lib.rs")).unwrap(),
            "pub fn a() {}\n"
        );
        assert!(!wt.dir.join("Cargo.lock").exists());

        std::fs::write(wt.dir.join("src/lib.rs"), "pub fn a() {}\npub fn c() {}\n").unwrap();
        wt.commit("step one").await.unwrap();
        assert!(
            git(&wt.dir, &["log", "--oneline"])
                .await
                .unwrap()
                .contains("step one")
        );
        // the source repository's own checkout and branch are untouched
        assert_eq!(
            std::fs::read_to_string(repo.join("src/lib.rs")).unwrap(),
            "pub fn a() {}\n"
        );
        assert!(
            !git(&repo, &["log", "--oneline"])
                .await
                .unwrap()
                .contains("step one")
        );
        assert_eq!(project_files(&wt.dir).await, vec!["src/lib.rs"]);
    }
}

mod git_switch_tests {
    use artificer::repo::*;

    /// This test turns the process-wide switch off for good, which is what the chat does; it must be the only test that does.
    #[quench_test::test]
    async fn with_git_forbidden_nothing_runs_and_listings_fall_back_to_walking() {
        let dir = quench_core::tmp::TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join(".git")).unwrap(); // looks like a repository
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/lib.rs"), "pub fn a() {}\n").unwrap();
        forbid_git();
        let err = git(dir.path(), &["status"]).await.unwrap_err().to_string();
        assert!(err.contains("git is disabled"), "{err}");
        assert_eq!(project_files(dir.path()).await, vec!["src/lib.rs"]);
        let context = repo_context(dir.path(), 10_000).await.unwrap();
        assert!(context.contains("src/lib.rs"), "{context}");
    }
}

mod outline_tests {
    use artificer::repo::*;

    #[quench_test::test]
    fn outline_lists_public_items_without_bodies() {
        let src = "use std::fmt;\n\npub struct Matrix {\n    data: Vec<f64>,\n}\n\nimpl Matrix {\n    pub fn new(r: usize, c: usize) -> Result<Matrix, String> {\n        todo!()\n    }\n    fn private(&self) {}\n}\n\npub fn free(x: u32) -> u32 { x }\nmod inner;\n";
        assert_eq!(
            rust_outline(src),
            vec![
                "pub struct Matrix",
                "impl Matrix",
                "pub fn new(r: usize, c: usize) -> Result<Matrix, String>",
                "pub fn free(x: u32) -> u32",
                "mod inner"
            ]
        );
    }
}

mod assertion_line_tests {
    use artificer::repo::*;

    #[quench_test::test]
    fn assertions_that_do_not_fit_are_counted_not_dropped_silently() {
        let dir = quench_core::tmp::TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join("tests")).unwrap();
        std::fs::write(
            dir.path().join("tests/a.rs"),
            "fn t() {\n    assert!(first);\n    assert!(a_much_longer_second_one);\n    assert!(third);\n}\n",
        )
        .unwrap();
        let files = ["tests/a.rs".to_string(), "src/lib.rs".to_string()];
        assert_eq!(assertion_lines(dir.path(), &files, 1000).len(), 3);
        assert_eq!(
            assertion_lines(dir.path(), &files, 30),
            [
                "assert!(first);",
                "assert!(third);",
                "(1 more assertions are not shown)"
            ]
        );
    }
}

mod review_tests_tests {
    use artificer::repo::*;

    #[quench_test::test]
    fn tests_are_shown_whole_newest_first_and_the_rest_by_their_assertions() {
        let dir = quench_core::tmp::TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join("tests")).unwrap();
        let test = |input: &str| {
            let setup = "    let unused_setup_line = 1;\n".repeat(6);
            format!(
                "// about {input}\n#[test]\nfn t() {{\n{setup}    let result = parse(\"{input}\");\n    assert!(result.is_err());\n}}\n"
            )
        };
        std::fs::write(dir.path().join("tests/s01.rs"), test("older")).unwrap();
        std::fs::write(dir.path().join("tests/s02.rs"), test("newer")).unwrap();
        let files = [
            "tests/s01.rs".to_string(),
            "tests/s02.rs".to_string(),
            "src/lib.rs".to_string(),
        ];
        let all = review_tests(dir.path(), &files, 10_000);
        assert!(all.contains("parse(\"older\")") && all.contains("parse(\"newer\")"));
        assert!(!all.contains("about"), "comments are left out");

        let some = review_tests(dir.path(), &files, 450);
        assert!(some.len() <= 450, "{}", some);
        assert!(some.contains("parse(\"newer\")") && !some.contains("parse(\"older\")"));
        assert!(some.contains("tests/s01.rs (too long to show whole: its assertions only) ===\nassert!(result.is_err());"), "{}", some);

        let few = review_tests(dir.path(), &files, 30);
        assert_eq!(
            few,
            "assert!(result.is_err());\n(1 more assertions are not shown)"
        );
    }
}

mod review_outline_tests {
    use artificer::repo::*;

    #[quench_test::test]
    fn a_review_sees_bounds_derives_and_fields_unless_they_do_not_fit() {
        let dir = quench_core::tmp::TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::write(
            dir.path().join("src/lib.rs"),
            "#[derive(Debug)]\npub struct Cache<K>\nwhere\n    K: std::hash::Hash,\n{\n    pub size: usize,\n    keys: Vec<K>,\n}\n",
        )
        .unwrap();
        let files = vec!["src/lib.rs".to_string()];
        let full = review_outline(dir.path(), &files, 12_000);
        for part in ["derive(Debug)", "K: std::hash::Hash", "pub size: usize"] {
            assert!(full.contains(part), "{part}: {full}");
        }
        // too small for that, large enough for the plain one: the plain one, not a cut one
        let plain = outline(dir.path(), &files, 80);
        assert!(!plain.contains("cut"), "{plain}");
        assert_eq!(review_outline(dir.path(), &files, 80), plain);
    }
}
