//! Tests of `artificer::mixed`.

use artificer::mixed::*;

#[quench_test::test]
fn bodies_go_and_signatures_stay() {
    let source = "use std::fmt;\n/// has { in a comment\npub struct S<'a> { pub a: &'a str }\nimpl S<'_> {\n    pub fn f(&self, x: [u8; 2]) -> char {\n        let s = \"}\\\"}\"; let c = '}'; let q = '\\''; let r = r#\"}\"#; /* } /* { */ */ '{'\n    }\n}\npub trait T { fn g(&self); }\npub fn h() -> u8 { 1 }\n#[cfg(test)]\nmod tests { fn t() {} }\n";
    assert_eq!(
        without_bodies(source),
        "use std::fmt;\n/// has { in a comment\npub struct S<'a> { pub a: &'a str }\nimpl S<'_> {\n    pub fn f(&self, x: [u8; 2]) -> char { /* .. */ }\n}\npub trait T { fn g(&self); }\npub fn h() -> u8 { /* .. */ }"
    );
    // broken text ends somewhere, without a panic
    for text in ["fn f() {", "\"", "/*", "'\\", "r#\"", "fn"] {
        let _ = without_bodies(text);
    }
}

#[quench_test::test]
fn failed_tests_are_read_with_what_was_said() {
    let out = "running 3 tests\n.FF\nfailures:\n\n---- c03_b stdout ----\n\nthread 'c03_b' (8) panicked at tests/zz_artificer_mixed.rs:9:5:\ncalled `Result::unwrap()` on an `Err` value: Os { code: 2, kind: NotFound }\n\n---- c02_a stdout ----\n\nthread 'c02_a' (7) panicked at tests/zz_artificer_mixed.rs:4:5:\nassertion `left == right` failed\n  left: 1\n right: 2\nnote: run with `RUST_BACKTRACE=1`\n\n\nfailures:\n    c02_a\n    c03_b\n\ntest result: FAILED. 1 passed; 2 failed\n";
    let found = failures(out);
    assert_eq!(
        found.iter().map(|f| f.test.as_str()).collect::<Vec<_>>(),
        ["c02_a", "c03_b"]
    );
    assert_eq!(
        found[0].line(),
        "`c02_a`: assertion `left == right` failed; left: 1; right: 2"
    );
    assert!(!found[0].own_fault() && found[1].own_fault());
    assert!(!found[1].said.contains("c02_a"));
    assert!(failures("test result: ok. 3 passed\n").is_empty());
    let shown = found[0].shown();
    assert!(shown.starts_with("thread 'c02_a'") && shown.ends_with("right: 2"));
    let long = Failure {
        test: "t".into(),
        said: "é".repeat(400),
    };
    assert_eq!(long.line().chars().count(), "`t`: ...".len() + 300);
}

#[quench_test::test]
fn one_test_is_judged_beside_the_files_helpers() {
    let file = "use demo::f;\n\nfn helper() -> u8 {\n    1\n}\n\n#[test]\nfn a() {\n    f(helper());\n}\n\n#[test]\nfn ab() { f(2) }\n";
    assert_eq!(
        function(file, "a").unwrap(),
        "fn a() {\n    f(helper());\n}"
    );
    assert_eq!(function(file, "m::ab").unwrap(), "fn ab() { f(2) }");
    assert_eq!(function(file, "b"), None);
    let rest = without_tests(file);
    assert!(rest.contains("fn helper") && rest.contains("use demo::f;"));
    assert!(!rest.contains("fn a(") && !rest.contains("#[test]"));
}
