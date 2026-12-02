//! Tests of `artificer::checks`.

use artificer::checks::*;

#[quench_test::test]
fn sources_split_into_their_items() {
    let code = "use a::{b, c};\n\n// doubles\n#[inline]\npub fn d(x: [u8; 2]) -> u8 {\n    let s = \"}\";\n    x[0]\n}\nconst N: u8 = 1;\nimpl S {\n    fn f() {}\n}\n// tail";
    let found = items(code);
    assert_eq!(found.len(), 5, "{found:#?}");
    assert_eq!(found[0], "use a::{b, c};");
    assert!(found[1].starts_with("// doubles") && found[1].ends_with("x[0]\n}"));
    assert_eq!(found[3], "impl S {\n    fn f() {}\n}");
    assert_eq!(
        without_layout("assert_eq!( f(1, ),\n \"a b\" )"),
        "assert_eq!(f(1),\"a b\")"
    );
}

#[quench_test::test]
fn declarations_keep_what_a_caller_needs_and_no_bodies() {
    let source = r#"use std::fmt;
/// A cache. {not a body}
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Cache<K>
where
K: std::hash::Hash + Eq,
{
pub name: String, // shown
keys: Vec<K>,
}
pub struct Id(pub u32);
#[derive(Debug)]
pub enum Shape { Rect(f64, f64), Circle { r: f64 } }
struct Hidden { x: u8 }
impl<K> Cache<K>
where
K: std::hash::Hash + Eq,
{
pub const LIMIT: usize = 4;
pub fn new(sizes: [u8; 2]) -> Self {
    let brace = "{";
    todo!()
}
pub(crate) fn inside(&self) {}
fn private(&self) {}
}
impl fmt::Display for Id {
fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { Ok(()) }
}
pub trait Area {
fn area(&self) -> f64;
fn twice(&self) -> f64 { 2.0 * self.area() }
}
pub async fn load(
path: &str,
) -> Result<(), String> { Ok(()) }
pub const fn zero() -> u8 { 0 }
pub const SEP: &str = ", ";
pub use inner::{a, b};
mod inner { pub fn a() {} pub fn b() {} }
fn helper() {}
#[cfg(test)]
mod tests { pub fn not_shown() {} }
"#;
    assert_eq!(
        declarations(source),
        vec![
            "#[derive(Debug, Clone)] pub struct Cache<K> where K: std::hash::Hash + Eq, { pub name: String, keys: Vec<K>, }",
            "pub struct Id(pub u32)",
            "#[derive(Debug)] pub enum Shape { Rect(f64, f64), Circle { r: f64 } }",
            "impl<K> Cache<K> where K: std::hash::Hash + Eq,",
            "pub const LIMIT: usize = 4",
            "pub fn new(sizes: [u8; 2]) -> Self",
            "impl fmt::Display for Id",
            "pub trait Area",
            "fn area(&self) -> f64",
            "fn twice(&self) -> f64",
            "pub async fn load( path: &str, ) -> Result<(), String>",
            "pub const fn zero() -> u8",
            "pub const SEP: &str = \", \"",
            "pub use inner::{a, b}",
            "mod inner",
            "pub fn a()",
            "pub fn b()",
        ]
    );
}

#[quench_test::test]
fn every_assertion_is_read_whole_and_on_one_line() {
    let source = r#"
// assert!(commented_out);
fn assert_close(a: f64, b: f64) {
assert!((a - b).abs() < 1e-9, "{a}  is not {b}");
}
#[test]
fn t() {
let text = "assert!(inside_a_string);";
assert_eq!(
    preview(&root, &[edit]).unwrap(),
    vec![Change {
        path: "a.txt".into(), // the only file
        warnings: vec![]
    }],
);
assert!(a); assert!(
    b
);
assert_eq!(
    render("x"),
    "one
two"
);
assert_close(
    area(2.0),
    4.0,
);
result
    .unwrap_or_else(|e| panic!("assert failed: {e}"));
}
"#;
    assert_eq!(
        assertions(source),
        [
            "fn assert_close(a: f64, b: f64) {",
            r#"assert!((a - b).abs() < 1e-9, "{a}  is not {b}");"#,
            r#"assert_eq!(preview(&root, &[edit]).unwrap(), vec![Change { path: "a.txt".into(), warnings: vec![] }]);"#,
            "assert!(a);",
            "assert!(b);",
            r#"assert_eq!(render("x"), "one\ntwo");"#,
            "assert_close(area(2.0), 4.0);",
        ]
    );
    assert_eq!(assertions("assert!(never closed"), ["assert!(never closed"]);
}

#[quench_test::test]
fn named_tests_are_removed_with_their_attributes() {
    let code = "use demo::f;\n\n#[test]\nfn keeps() {\n    assert_eq!(f(), 1);\n}\n\n// wrong\n#[test]\n#[should_panic]\nfn drops() {\n    assert_eq!(\"}\", f());\n}\n\n#[test]\nfn also_keeps() {}\n";
    assert_eq!(
        without_tests(code, &["drops".to_string(), "absent".to_string()]),
        "use demo::f;\n\n#[test]\nfn keeps() {\n    assert_eq!(f(), 1);\n}\n\n#[test]\nfn also_keeps() {}\n"
    );
}

#[quench_test::test]
fn test_modules_a_coder_added_are_cut_out_and_older_ones_stay() {
    let old = "pub fn f() {}\n\n#[cfg(test)]\nmod old {\n    #[test]\n    fn kept() {}\n}\n";
    let new = "pub fn f() -> &'static str {\n    \"#[cfg(test)] mod no {\"\n}\n\n#[cfg(test)]\nmod old {\n    #[test]\n    fn kept() {}\n}\n\n#[cfg(test)]\n#[allow(unused)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn t() {\n        assert_eq!(f(), \"}\");\n        let _ = '}';\n    }\n}\n";
    assert_eq!(
        strip_added_test_modules(old, new).unwrap(),
        "pub fn f() -> &'static str {\n    \"#[cfg(test)] mod no {\"\n}\n\n#[cfg(test)]\nmod old {\n    #[test]\n    fn kept() {}\n}\n"
    );
    // nothing to cut: no module, a module file, a helper module without tests, an unclosed one
    for same in [
        "pub fn f() {}\n",
        "#[cfg(test)]\nmod tests;\n",
        "#[cfg(test)]\nmod helpers {\n    pub fn h() {}\n}\n",
        "#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n",
    ] {
        assert_eq!(strip_added_test_modules("", same), None, "{same}");
    }
}

#[quench_test::test]
fn flags_placeholders_ignored_and_removed_tests() {
    let diff = "--- src/a.rs\n+fn a() { todo!() }\n+    // ... rest of the function unchanged\n+#[ignore]\n-#[test]\n-fn old() {}\n";
    let problems = check_diff(diff, false);
    assert!(problems.iter().any(|p| p.contains("todo!")));
    assert!(problems.iter().any(|p| p.contains("placeholder comment")));
    assert!(problems.iter().any(|p| p.contains("ignore")));
    assert!(problems.iter().any(|p| p.contains("removed")));
}

#[quench_test::test]
fn files_under_tests_are_not_the_workers_work() {
    let plain =
        "--- tests/s01_a.rs (new file)\n+#[test]\n+fn t() {}\n--- src/lib.rs\n+pub fn f() {}\n";
    assert!(check_diff(plain, true).is_empty());
    let git = "diff --git a/tests/s01_a.rs b/tests/s01_a.rs\nnew file mode 100644\n--- /dev/null\n+++ b/tests/s01_a.rs\n+#[test]\n+fn t() {}\ndiff --git a/src/lib.rs b/src/lib.rs\n--- a/src/lib.rs\n+++ b/src/lib.rs\n+#[test]\n+fn mine() {}\n";
    let problems = check_diff(git, true);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].starts_with("1 new #[test]"));
}

#[quench_test::test]
fn new_tests_are_refused_only_when_tests_are_provided() {
    let diff = "--- src/a.rs\n+#[test]\n+fn mine() {}\n";
    assert!(check_diff(diff, false).is_empty());
    assert!(
        check_diff(diff, true)
            .iter()
            .any(|p| p.contains("do not write tests"))
    );
}

#[quench_test::test]
fn rewriting_an_existing_test_is_not_adding_or_removing_one() {
    // a seed project's own unit test is renamed while the file is rewritten
    let diff = "--- src/lib.rs\n-#[test]\n-fn areas() {}\n+#[test]\n+fn areas_work() {}\n";
    assert!(check_diff(diff, true).is_empty());
    assert!(check_diff(diff, false).is_empty());
}

#[quench_test::test]
fn changed_expected_values_are_seen_whatever_their_layout() {
    let old = "fn a() {\n    let expected = \"a\\n)\";\n    assert_eq!(f(\"(\"), 9);\n    assert!(g(')'), \"no ) here\");\n}\n";
    // reformatting, comments and added assertions are not changes
    let same = "fn a() {\n    // assert_eq!(1, 2);\n    let expected = \"a\\n)\";\n    assert_eq!(\n        f(\"(\"),\n        9,\n    );\n    assert!(g(')'), \"no ) here\");\n    assert!(h());\n}\n";
    assert!(
        changed_expectations(old, same).0.is_empty(),
        "{:?}",
        changed_expectations(old, same)
    );
    let (gone, added) = changed_expectations(old, &old.replace("9);", "8);"));
    assert_eq!((gone.len(), added.len()), (1, 1), "{gone:?} {added:?}");
    assert!(gone[0].ends_with("9)") && added[0].ends_with("8)"));
    // the spaces inside an expected string are part of what is expected
    let padded = "fn a() { assert_eq!(out, \"1 2\\n\"); }";
    let (gone, added) = changed_expectations(padded, &padded.replace("1 2", "      1       2"));
    assert_eq!((gone.len(), added.len()), (1, 1), "{gone:?} {added:?}");
    assert!(added[0].contains("      1       2"), "{added:?}");
    // an expected value kept in a variable counts too
    assert_eq!(
        changed_expectations(old, &old.replace("a\\n)", "b"))
            .0
            .len(),
        1
    );
}

#[quench_test::test]
fn borrows_added_to_make_a_test_compile_change_no_expectation() {
    let old = "fn a() {\n    assert_eq!(c.get(\"a\"), Some(&1));\n    assert_eq!(median([2.0]), None);\n    assert!(x == y);\n}\n";
    let new = "fn a() {\n    assert_eq!(c.get(&\"a\"), Some(&1));\n    assert_eq!(median(&[2.0]), None);\n    assert!(&x == &&y);\n}\n";
    assert_eq!(changed_expectations(old, new), (vec![], vec![]));
    // a borrow next to a changed value does not hide it
    let (gone, added) = changed_expectations(old, &new.replace("None", "Some(2.0)"));
    assert_eq!((gone.len(), added.len()), (1, 1), "{gone:?} {added:?}");
    // an `&` that combines two values, or stands in an expected string, is part of what is expected
    for (old, new) in [
        ("assert_eq!(f(), 6 & 3);", "assert_eq!(f(), 63);"),
        ("assert_eq!(f(), g(1) & 3);", "assert_eq!(f(), g(1) 3);"),
        ("assert_eq!(f(), \"a&b\");", "assert_eq!(f(), \"ab\");"),
        ("assert_eq!(f(), '&');", "assert_eq!(f(), ' ');"),
        ("assert!(a && b);", "assert!(a & b);"),
    ] {
        assert_eq!(changed_expectations(old, new).0.len(), 1, "{old} -> {new}");
    }
}

#[quench_test::test]
fn fixing_a_test_is_allowed_weakening_it_is_not() {
    let old = "#[test]\nfn a() {\n    assert_eq!(f(4), 9);\n    assert!(g());\n}\n#[test]\nfn b() {\n    assert_eq!(f(0), 0);\n}\n";
    // correcting an expected value keeps the shape
    assert!(check_test_edit(old, &old.replace("9)", "8)")).is_empty());
    // dropping an assertion, a whole test, ignoring, or asserting nothing is refused
    assert!(
        check_test_edit(old, &old.replace("    assert!(g());\n", ""))
            .iter()
            .any(|p| p.contains("assertion"))
    );
    assert!(
        check_test_edit(
            old,
            "#[test]\nfn a() {\n    assert_eq!(f(4), 8);\n    assert!(g());\n}\n"
        )
        .iter()
        .any(|p| p.contains("deleted"))
    );
    assert!(
        check_test_edit(old, &format!("#[ignore]\n{old}"))
            .iter()
            .any(|p| p.contains("ignore"))
    );
    assert!(
        check_test_edit(old, &old.replace("assert!(g());", "assert!(true);"))
            .iter()
            .any(|p| p.contains("tests nothing"))
    );
    // adding tests and assertions is fine
    assert!(
        check_test_edit(
            old,
            &format!("{old}#[test]\nfn c() {{\n    assert_eq!(f(1), 1);\n}}\n")
        )
        .is_empty()
    );
}

#[quench_test::test]
fn clean_diffs_pass_and_rewritten_tests_are_not_removals() {
    let diff =
        "--- src/a.rs\n-#[test]\n-fn old() {}\n+#[test]\n+fn new() {}\n+fn f() -> u32 { 1 }\n";
    assert!(check_diff(diff, false).is_empty());
    let git = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-let a = 1;\n+let a = 2;\n";
    assert!(check_diff(git, true).is_empty());
}
