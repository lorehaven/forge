//! Tests of `artificer::replay`.

use std::path::Path;

use artificer::replay::*;

#[quench_test::test]
fn scores_each_side() {
    let ruling = |expected, accepted| Ruling {
        round: 1,
        name: "x".into(),
        expected,
        accepted,
        seconds: 0.0,
        reason: String::new(),
    };
    let all = [
        ruling(true, true),
        ruling(true, false),
        ruling(false, false),
    ];
    assert_eq!(
        score(&all),
        "2 of 3 right (to accept: 1 of 2, to refuse: 1 of 1)"
    );
}

#[quench_test::test]
fn the_shipped_cases_load_and_ask_for_both_answers() {
    let cases =
        load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("evals/judge/cases.json")).unwrap();
    assert!(cases.len() >= 23);
    assert!(cases.iter().any(|c| c.accept) && cases.iter().any(|c| !c.accept));
    for c in &cases {
        assert!(
            !c.added.is_empty() && !c.task.is_empty() && !c.file.is_empty(),
            "{}",
            c.name
        );
    }
}
