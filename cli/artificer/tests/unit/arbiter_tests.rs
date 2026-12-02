//! Tests of `artificer::arbiter`.

use quench_serde::{Value, json};

use artificer::arbiter::*;

#[quench_test::test]
fn one_wrong_assertion_among_right_ones_refuses_the_change() {
    let added = vec!["a".to_string(), "b".to_string()];
    let check = |i: u64, v: &str| json!({ "assertion": i, "reason": "because", "verdict": v });
    let all = combine(
        &json!({ "checks": [check(1, "new"), check(2, "new")] }),
        &added,
    );
    assert!(all.accept && all.verdict == "new");
    let mixed = combine(
        &json!({ "checks": [check(1, "new"), check(2, "old")] }),
        &added,
    );
    assert!(!mixed.accept && mixed.verdict == "old", "{mixed:?}");
    assert!(mixed.reason.contains("`b`: because") && !mixed.reason.contains("`a`"));
    let reply = json!({ "checks": [check(1, "new"), check(2, "old")] });
    assert_eq!(refused(&reply, &added), vec!["b".to_string()]);
    assert_eq!(refused(&Value::Null, &added), added);
    // a skipped assertion, an unreadable reply and a pure removal are not approvals
    assert!(
        !combine(
            &json!({ "checks": [check(1, "new"), check(1, "new")] }),
            &added
        )
        .accept
    );
    assert!(!combine(&Value::Null, &added).accept);
    assert!(!combine(&json!({ "checks": [] }), &[]).accept);
}

#[quench_test::test]
fn a_vote_goes_to_the_majority_of_all_votes() {
    let reply = |a: &str, b: &str| {
        json!({ "checks": [
            { "assertion": 1, "verdict": a, "reason": format!("{a}1") },
            { "assertion": 2, "verdict": b, "reason": format!("{b}2") }
        ] })
    };
    let added = vec!["a".to_string(), "b".to_string()];
    let two = [reply("new", "old"), reply("new", "new")];
    assert!(!settled(&two, 2, 3), "the second assertion is still open");
    let all = [
        reply("new", "old"),
        reply("new", "new"),
        reply("old", "neither"),
    ];
    let ruled = combine(&majority(&all, 2, 3), &added);
    assert!(!ruled.accept && ruled.verdict == "old", "{ruled:?}");
    assert!(ruled.reason.contains("old2") && !ruled.reason.contains("`a`"));
    let agreed = [reply("new", "new"), reply("new", "new")];
    assert!(settled(&agreed, 2, 3));
    assert!(combine(&majority(&agreed, 2, 3), &added).accept);
    // one approval out of three, the other rulings unreadable
    let lonely = [reply("new", "new"), Value::Null];
    assert!(!combine(&majority(&lonely, 2, 3), &added).accept);
}

#[quench_test::test]
fn excerpts_show_what_the_assertions_refer_to() {
    let filler: String = (0..200)
        .map(|i| format!("pub fn filler{i}() -> u32 {{ {i} }}\n"))
        .collect();
    let code = format!(
        "use x::y;\n{filler}pub struct Bag;\nimpl Bag {{\n    pub fn other(&self) {{}}\n    pub fn weigh(&self) -> u32 {{ 42 }}\n}}\n"
    );
    let asked = vec!["assert_eq!(Bag.weigh(),42)".to_string()];
    let shown = code_excerpt(&code, &asked, 600);
    assert!(
        shown.contains("{ 42 }") && shown.contains("pub struct Bag"),
        "{shown}"
    );
    assert!(!shown.contains("filler7()") && shown.len() < 900);

    let tests = format!(
        "use demo::Bag;\nfn helper() -> u32 {{ 1 }}\n{}#[test]\nfn weighs() {{\n    assert_eq!( Bag.weigh(), 42 );\n}}\n",
        (0..100)
            .map(|i| format!("#[test]\nfn t{i}() {{\n    assert_eq!({i}, {i});\n}}\n"))
            .collect::<String>()
    );
    let shown = test_excerpt(&tests, &asked, 600);
    assert!(
        shown.contains("fn weighs")
            && shown.contains("fn helper")
            && shown.contains("use demo::Bag")
    );
    assert!(!shown.contains("fn t42"), "{shown}");
}
