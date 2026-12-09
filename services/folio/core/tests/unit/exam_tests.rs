use folio_core::content::Kind;
use folio_core::exam::*;
use folio_core::wire::TopicScore;

#[quench_test::test]
fn shuffling_is_a_function_of_the_seed_and_changes_with_it() {
    let order = |seed| {
        let mut v: Vec<u32> = (0..20).collect();
        shuffle(&mut v, &mut Rng::new(seed));
        v
    };
    assert_eq!(order(7), order(7));
    assert_ne!(order(7), order(8));
    let mut sorted = order(7);
    sorted.sort_unstable();
    assert_eq!(
        sorted,
        (0..20).collect::<Vec<u32>>(),
        "nothing lost or doubled"
    );
}

#[quench_test::test]
fn time_is_asked_by_the_kind_of_question() {
    assert_eq!(suggested_minutes(&[Kind::Choice; 10]), 10);
    assert_eq!(suggested_minutes(&[Kind::Short; 4]), 10);
    assert_eq!(suggested_minutes(&[]), 5);
}

#[quench_test::test]
fn topics_are_scored_worst_first() {
    let answers: Vec<(String, bool)> = [
        ("Cells", true),
        ("Cells", true),
        ("DNA", false),
        ("dna", true),
        ("", false),
    ]
    .iter()
    .map(|(t, c)| ((*t).to_string(), *c))
    .collect();
    let scores = topic_scores(&answers);
    let names: Vec<&str> = scores.iter().map(|s| s.topic.as_str()).collect();
    assert_eq!(names, ["General", "DNA", "Cells"]);
    assert_eq!(
        (scores[1].asked, scores[1].correct, scores[1].percent()),
        (2, 1, 50)
    );
    assert_eq!(weak(&scores), ["dna"], "General has one answer only");
    assert_eq!(TopicScore::default().percent(), 0);
    assert_eq!(percent(3, 4), 75);
    assert_eq!(percent(1, 0), 0);
}
