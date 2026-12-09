use folio_core::content::Excerpt;
use folio_core::prompts::*;

fn ex(text: &str, locator: &str) -> Excerpt {
    Excerpt {
        chunk: 1,
        locator: locator.into(),
        text: text.into(),
    }
}

#[quench_test::test]
fn excerpts_are_numbered_from_one_with_their_place() {
    let text = numbered(&[ex("first", "p. 1"), ex("second", "")]);
    assert_eq!(text, "[1] (p. 1) first\n\n[2] second\n\n");
}

#[quench_test::test]
fn windows_group_neighbours_up_to_the_budget() {
    assert_eq!(windows(&[3000, 3000, 3000, 3000], 7000), vec![0..2, 2..4]);
    assert_eq!(
        windows(&[9000], 7000),
        vec![0..1],
        "one that is too big still gets a window"
    );
    assert_eq!(windows(&[100, 100], 7000), vec![0..2]);
    assert_eq!(windows(&[], 7000), Vec::<std::ops::Range<usize>>::new());
}

#[quench_test::test]
fn each_window_is_asked_for_its_share_of_the_items() {
    assert_eq!(share(20, 4), 5);
    assert_eq!(share(20, 1), 20);
    assert_eq!(share(3, 10), 2);
    assert_eq!(share(5, 0), 5);
}

#[quench_test::test]
fn a_prompt_has_the_task_the_excerpts_and_the_shape() {
    let (system, user) = flashcards(&[ex("Cells divide.", "")], 8);
    assert!(system.contains("only what the excerpts say"));
    assert!(user.contains("[1] Cells divide."));
    assert!(user.contains("8 flashcards"));
    assert!(user.contains("\"cards\""));
    let (_, q) = questions(&[ex("x", "")], 6);
    assert!(q.contains("6 quiz questions") && q.contains("0-based"));
}

#[quench_test::test]
fn a_long_source_is_written_from_its_condensed_points() {
    let (_, short) = summary(&[ex("Cells divide.", "")], &[]);
    assert!(short.contains("Excerpts:") && short.contains("Cells divide."));
    let (_, long) = summary(&[], &["Cells divide".to_string()]);
    assert!(long.contains("Points of the document") && long.contains("- Cells divide"));
}

#[quench_test::test]
fn a_repair_says_what_was_wrong() {
    let (_, user) = repair("s", "the task", "the answer has no JSON object");
    assert!(user.starts_with("the task") && user.contains("no JSON object"));
}

#[quench_test::test]
fn chat_turns_carry_the_excerpts_and_the_question() {
    let user = chat_turn(&[ex("Cells divide.", "p. 2")], "What do cells do?");
    assert!(
        user.contains("[1] (p. 2) Cells divide.") && user.ends_with("Question: What do cells do?")
    );
    let alone = standalone(
        &[("user".into(), "Tell me about ATP".into())],
        "and where is it made?",
    );
    assert!(alone.contains("user: Tell me about ATP") && alone.contains("and where is it made?"));
}

#[quench_test::test]
fn schemas_forbid_extra_fields_and_name_what_is_required() {
    for schema in [
        flashcards_schema(),
        terms_schema(),
        questions_schema(),
        summary_schema(),
        notes_schema(),
        mindmap_schema(),
        condense_schema(),
        standalone_schema(),
    ] {
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["additionalProperties"], false);
        assert!(schema["required"].as_array().is_some_and(|r| !r.is_empty()));
    }
}

#[quench_test::test]
fn a_long_document_is_read_at_an_even_sample_of_its_windows() {
    assert_eq!(spread(3, 40, 0), vec![0, 1, 2]);
    assert_eq!(spread(0, 40, 7), Vec::<usize>::new());
    let picked = spread(300, 40, 0);
    assert_eq!(picked.len(), 40);
    assert_eq!(picked[0], 0);
    assert!(
        picked.windows(2).all(|w| w[0] < w[1]),
        "in order, no repeats"
    );
    assert!(
        *picked.last().unwrap() >= 250,
        "reaches the end of the document: {picked:?}"
    );
    assert_eq!(spread(5, 0, 0), vec![0], "never none");
    let other = spread(300, 40, 3);
    assert!(
        other.iter().zip(&picked).all(|(a, b)| a != b),
        "a shift reads other windows"
    );
    assert!(*other.last().unwrap() < 300);
    assert_eq!(
        spread(300, 40, 7),
        spread(300, 40, 0),
        "the shift wraps within one step"
    );
}
