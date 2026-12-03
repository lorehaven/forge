//! Tests of `artificer::probe`.

use std::collections::BTreeSet;

use artificer::probe::*;

fn texts(output: &str) -> Vec<String> {
    findings(output).into_iter().map(|f| f.text).collect()
}

#[quench_test::test]
fn only_crashes_in_the_librarys_own_code_count() {
    let out = "running 2 tests\n\n---- empty stdout ----\n\nthread 'empty' (41) panicked at src/lib.rs:7:19:\nindex out of bounds: the len is 0 but the index is 0\n\n---- bad_probe stdout ----\nthread 'bad_probe' (42) panicked at tests/zz_artificer_probe.rs:3:5:\ncalled `Result::unwrap()` on an `Err` value\nthread 'again' (43) panicked at src/lib.rs:7:3:\nsame place\n";
    assert_eq!(
        texts(out),
        vec![
            "panics at src/lib.rs:7:19 index out of bounds: the len is 0 but the index is 0 (probe `empty`)"
        ]
    );
    assert_eq!(findings(out)[0].at, Some(("src/lib.rs".to_string(), 7)));
    assert!(texts("test result: ok. 3 passed").is_empty());
    assert_eq!(
        texts("thread 'x' has overflowed its stack\nfatal runtime error"),
        vec!["overflows the stack in a call"]
    );
    let hungry = "memory allocation of 103079215080 bytes failed\n";
    assert!(texts(hungry).is_empty() && ran_out_of_memory(hungry));
    assert!(!ran_out_of_memory("test result: ok. 3 passed"));
}

#[quench_test::test]
fn broken_and_unfinished_tests_are_left_out() {
    let file = "use demo::{\n    double,\n    half,\n};\n\nconst BIG: &str =\n    \"9\";\n\nfn helper() -> i32 {\n    1\n}\n\n// the first\n#[test]\nfn one() {\n    let _ = double(helper());\n}\n\n#[test] fn two() { let _ = half(2); }\n\n#[test]\n#[allow(unused)]\nfn three() {\n    let _ = double(3);\n}\n";
    assert_eq!(tests(file), 3);
    assert_eq!(items(file).len(), 6);
    assert!(items(file).iter().all(|item| item.finished));
    assert!(
        without(file, &BTreeSet::new()).is_none(),
        "nothing to leave out"
    );
    // a line in the first test takes that test and its comment, and nothing else
    let rest = without(file, &BTreeSet::from([16])).unwrap();
    assert!(
        !rest.contains("fn one") && !rest.contains("the first"),
        "{rest}"
    );
    assert!(rest.contains("fn helper") && rest.contains("fn two") && rest.contains("fn three"));
    assert_eq!(tests(&rest), 2);
    // the one-line test and the one with two attributes
    let rest = without(file, &BTreeSet::from([19, 25])).unwrap();
    assert_eq!(tests(&rest), 1, "{rest}");
    assert!(!rest.contains("allow(unused)"), "{rest}");
    assert!(
        without(file, &BTreeSet::from([16, 19, 25])).is_none(),
        "no test left"
    );
    // cut off inside a string, after an attribute, and in the middle of a file
    for tail in [
        "#[test]\nfn long() {\n    let _ = half(\"MMMM\n",
        "#[test]\n",
    ] {
        let cut = format!("{file}\n{tail}");
        assert_eq!(tests(&cut), 4);
        let rest = without(&cut, &BTreeSet::new()).unwrap();
        assert_eq!(tests(&rest), 3, "{rest}");
        assert!(!rest.contains("long"));
    }
    let open = "#[test]\nfn open() {\n    {\n\n#[test]\nfn fine() {\n}\n";
    assert_eq!(
        without(open, &BTreeSet::new()).unwrap(),
        "#[test]\nfn fine() {\n}\n"
    );
}

#[quench_test::test]
fn large_numbers_are_swapped_in_strings_only() {
    let code = r##"let c = '"'; let e = '\''; // "4294967295
/* "2147483647" */ fn f<'a>(x: &'a str) { g("a 4294967295 b 42949672950 -2147483647", 4294967295u64);
g("say \"9223372036854775807\"", r#"x "2147483647" y"#, br"4294967295"); }"##;
    let swapped = swap_in_strings(code, "7");
    assert_eq!(
        swapped,
        r##"let c = '"'; let e = '\''; // "4294967295
/* "2147483647" */ fn f<'a>(x: &'a str) { g("a 7 b 42949672950 -7", 4294967295u64);
g("say \"7\"", r#"x "7" y"#, br"7"); }"##
    );
    assert_eq!(
        swap_in_strings("g(\"é 1 'é'\", 'é')", "7"),
        "g(\"é 1 'é'\", 'é')"
    );
    assert_eq!(swap_in_strings("g(\"4294967295", "7"), "g(\"7");
}

#[quench_test::test]
fn each_large_number_gets_a_test_unless_the_probe_has_it() {
    let file = "use demo::next;\n\n#[test]\nfn big() {\n    let _ = next(\"9223372036854775807\");\n}\n\n// the same with another number\n#[test]\nfn other() {\n    let _ = next(\"4294967295\");\n}\n\n#[test]\nfn plain() {\n    let _ = next(\"7\");\n    let _ = u32::MAX;\n}\n";
    let (added, count) = variants(file);
    assert_eq!(count, 2, "{added}");
    assert!(
        added.contains("fn big__swap_u64_max() {\n    let _ = next(\"18446744073709551615\");")
    );
    assert!(added.contains("fn big__swap_i32_max()"), "{added}");
    assert!(
        !added.contains("plain") && !added.contains("fn other"),
        "{added}"
    );
    assert_eq!(tests(&format!("{file}{added}")), 5);
    assert_eq!(variants("#[test]\nfn t() {}\n"), (String::new(), 0));
    let many: String = (0..40)
        .map(|n| format!("#[test]\nfn t{n}() {{\n    f({n}, \"4294967295\");\n}}\n"))
        .collect();
    assert_eq!(variants(&many).1, MOST_VARIANTS);
}

#[quench_test::test]
fn further_findings_are_added_once() {
    let mut found = findings("thread 'a' panicked at src/lib.rs:1:1:\nboom\n");
    add_findings(
        &mut found,
        "thread 'b' panicked at src/lib.rs:1:9:\nsame line\nthread 'c' panicked at src/lib.rs:2:1:\nnew\nthread 'd' has overflowed its stack\n",
    );
    add_findings(&mut found, "thread 'e' has overflowed its stack\n");
    assert_eq!(found.len(), 3);
}

#[quench_test::test]
fn a_stopped_probe_names_its_slow_tests_and_keeps_what_it_found() {
    let out = "thread 'boom' (7) panicked at src/lib.rs:2:5:\nattempt to multiply with overflow\n\nrunning 6 tests\n.test stuck has been running for over 60 seconds\n..test other::slow has been running for over 60 seconds\n";
    assert_eq!(findings(out).len(), 1);
    assert_eq!(
        stopped(out, 120).text,
        "was still busy when the probe was stopped after 120s; slow: probe `stuck` (over 60 seconds), `other::slow` (over 60 seconds)"
    );
    assert_eq!(
        stopped("running 1 test\n", 5).text,
        "was still busy when the probe was stopped after 5s"
    );
    // a full list of panics does not push out what has no place
    let many: String = (1..=MOST + 2)
        .map(|n| format!("thread 'a' panicked at src/lib.rs:{n}:1:\nboom\n"))
        .collect();
    let mut found = findings(&many);
    found.push(stopped("", 120));
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let (new, _) = by_age(found, dir.path(), &[]);
    assert_eq!(new.len(), MOST + 1);
    assert!(new[MOST].starts_with("was still busy"), "{new:?}");
}

#[quench_test::test]
fn the_test_that_overflowed_is_named() {
    let out = "running 2 tests\n.\nthread 't02_deep' (4711) has overflowed its stack\nfatal runtime error: stack overflow, aborting\n";
    assert_eq!(overflowed(out).as_deref(), Some("t02_deep"));
    assert_eq!(overflowed("thread 'a' panicked at src/lib.rs:1:1:\n"), None);
    let mut found = findings(out);
    name_overflows(&mut found, &[]);
    assert_eq!(found[0].text, "overflows the stack in a call");
    let tests: Vec<String> = (1..=4).map(|n| format!("t{n}")).collect();
    name_overflows(&mut found, &tests);
    assert_eq!(
        found[0].text,
        "overflows the stack in a call (probe `t1`, `t2`, `t3`)"
    );
}

#[quench_test::test]
fn only_the_first_place_of_an_error_counts() {
    let out = "warning: unused import\n --> tests/zz_artificer_probe.rs:1:5\n\nerror[E0308]: arguments to this function are incorrect\n   --> tests/zz_artificer_probe.rs:121:30\n    |\nnote: function defined here\n   --> tests/zz_artificer_probe.rs:13:4\n\nerror[E0277]: the trait bound `f64: Hash` is not satisfied\n   --> tests/zz_artificer_probe.rs:335:16\n   --> src/lib.rs:6:8\n\nerror: something in the library\n --> src/lib.rs:2:1\n\nerror: could not compile `demo` due to 3 previous errors\n";
    assert_eq!(error_lines(out), BTreeSet::from([121, 335]));
}

#[quench_test::test]
fn lines_are_new_when_the_run_wrote_them() {
    let old = "a\nb\nc\nd\n";
    assert!(changed_lines(old, old).is_empty());
    assert_eq!(
        changed_lines(old, "a\nX\nb\nc\nD\n"),
        BTreeSet::from([2, 5])
    );
    assert_eq!(changed_lines(old, "c\nd\n"), BTreeSet::new());
    // a second copy of an old line is new
    assert_eq!(changed_lines("x\ny\n", "x\ny\nx\n"), BTreeSet::from([3]));
    assert_eq!(changed_lines("", "a\n"), BTreeSet::from([1]));
}

#[quench_test::test]
fn crashes_in_untouched_lines_are_told_apart() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), "old();\nnew();\n").unwrap();
    std::fs::write(dir.path().join("src/new.rs"), "old();\n").unwrap();
    let before = vec![("src/lib.rs".to_string(), "old();\n".to_string())];
    let mut out = String::new();
    for place in ["src/lib.rs:1", "src/lib.rs:2", "src/new.rs:1"] {
        out.push_str(&format!("thread 't' panicked at {place}:1:\nboom\n"));
    }
    out.push_str("thread 'u' has overflowed its stack\n");
    let (new, older) = by_age(findings(&out), dir.path(), &before);
    assert_eq!(older.len(), 1, "{older:?}");
    assert!(older[0].contains("src/lib.rs:1:1"));
    assert_eq!(new.len(), 3, "{new:?}");
    // without knowledge of the earlier code everything counts for the run
    assert!(by_age(findings(&out), dir.path(), &[]).1.is_empty());
}

#[quench_test::test]
fn a_panic_in_a_crate_of_a_workspace_is_a_finding_and_one_in_a_dependency_is_not() {
    let own = findings("thread 'a' panicked at cli/tool/src/lib.rs:7:5:\nboom\n");
    assert_eq!(own[0].at, Some(("src/lib.rs".to_string(), 7)));
    assert!(
        findings(
            "thread 'a' panicked at /home/u/.cargo/registry/src/x/dep/src/lib.rs:7:5:\nboom\n"
        )
        .is_empty()
    );
}
