use folio_core::content::*;

fn excerpts() -> Vec<Excerpt> {
    vec![
        Excerpt {
            chunk: 11,
            locator: "p. 1".into(),
            text: "Mitochondria produce ATP through oxidative phosphorylation. They have an inner and an outer membrane.".into(),
        },
        Excerpt {
            chunk: 12,
            locator: "p. 2".into(),
            text: "Ribosomes assemble proteins from amino acids, following the sequence carried by messenger RNA.".into(),
        },
    ]
}

#[quench_test::test]
fn cards_keep_what_the_source_backs_and_name_where_it_came_from() {
    let raw = r#"Here you go: {"cards":[
        {"front":"What do mitochondria make?","back":"They produce ATP through oxidative phosphorylation.","ref":1},
        {"front":"What do ribosomes do?","back":"They assemble proteins from amino acids.","ref":2},
        {"front":"Who discovered the Krebs cycle?","back":"Hans Krebs in 1937.","ref":1},
        {"front":"No ref","back":"They produce ATP.","ref":9},
        {"front":"","back":"They produce ATP.","ref":1},
        {"front":"WHAT do mitochondria make","back":"They produce ATP through oxidative phosphorylation.","ref":"1"}
    ]}"#;
    let parsed = parse_flashcards(raw, &excerpts()).unwrap();
    assert_eq!(parsed.items.len(), 2, "{parsed:?}");
    assert_eq!(parsed.dropped, 4);
    assert_eq!(
        (parsed.items[0].chunk, parsed.items[0].locator.as_str()),
        (11, "p. 1")
    );
    assert_eq!(parsed.items[1].chunk, 12);
}

#[quench_test::test]
fn a_wrong_excerpt_number_is_forgiven_when_another_excerpt_of_the_window_backs_the_answer() {
    let raw = r#"{"cards":[
        {"front":"What do ribosomes do?","back":"They assemble proteins from amino acids.","ref":1},
        {"front":"Who discovered the Krebs cycle?","back":"Hans Krebs in 1937.","ref":1}
    ]}"#;
    let parsed = parse_flashcards(raw, &excerpts()).unwrap();
    assert_eq!(parsed.items.len(), 1, "{parsed:?}");
    assert_eq!(
        parsed.items[0].chunk, 12,
        "it is tied to the excerpt that backs it, not the one named"
    );
    assert_eq!(parsed.dropped, 1, "what no excerpt backs is still dropped");

    let raw = r#"{"questions":[
        {"kind":"short","question":"What do ribosomes assemble?","answer":"Proteins from amino acids.","explanation":"","topic":"Cells","ref":1}
    ]}"#;
    let parsed = parse_questions(raw, &excerpts()).unwrap();
    assert_eq!(
        (parsed.items.len(), parsed.items[0].chunk),
        (1, 12),
        "{parsed:?}"
    );
}

#[quench_test::test]
fn a_true_false_answer_given_as_a_number_is_read_by_its_choices() {
    let raw = r#"{"questions":[
        {"kind":"true_false","question":"Do mitochondria produce ATP?","choices":["true","false"],"answer":0,"explanation":"Mitochondria produce ATP through oxidative phosphorylation.","topic":"t","ref":1},
        {"kind":"true_false","question":"Do ribosomes make lipids?","choices":["true","false"],"answer":1,"explanation":"Ribosomes assemble proteins from amino acids.","topic":"t","ref":2},
        {"kind":"true_false","question":"Do ribosomes assemble proteins?","answer":1,"explanation":"Ribosomes assemble proteins from amino acids.","topic":"t","ref":2}
    ]}"#;
    let parsed = parse_questions(raw, &excerpts()).unwrap();
    let answers: Vec<&str> = parsed.items.iter().map(|q| q.answer.as_str()).collect();
    assert_eq!(answers, ["true", "false", "true"], "{parsed:?}");
}

#[quench_test::test]
fn the_marks_of_a_cited_excerpt_are_taken_out_of_what_a_student_reads() {
    let raw = r#"{"cards":[
        {"front":"What do mitochondria make [1]?","back":"They produce ATP through oxidative phosphorylation [1].","ref":1},
        {"front":"What are [brackets] for?","back":"Ribosomes assemble proteins from amino acids [2] and more.","ref":2}
    ]}"#;
    let parsed = parse_flashcards(raw, &excerpts()).unwrap();
    assert_eq!(parsed.items[0].front, "What do mitochondria make?");
    assert_eq!(
        parsed.items[0].back,
        "They produce ATP through oxidative phosphorylation."
    );
    assert_eq!(parsed.items[1].front, "What are [brackets] for?");
    assert_eq!(
        parsed.items[1].back,
        "Ribosomes assemble proteins from amino acids and more."
    );
}

#[quench_test::test]
fn a_card_with_the_right_words_and_a_wrong_figure_is_dropped() {
    let ex = vec![Excerpt {
        chunk: 1,
        locator: String::new(),
        text:
            "The study of 7,1% of children in Norway found that anxiety rose after age 12 in boys."
                .into(),
    }];
    let raw = r#"{"cards":[
        {"front":"What share of children had anxiety?","back":"The study of 7,1% of children in Norway found anxiety.","ref":1},
        {"front":"What share was it in Norway?","back":"The study of 17,1% of children in Norway found anxiety.","ref":1}
    ]}"#;
    let parsed = parse_flashcards(raw, &ex).unwrap();
    assert_eq!((parsed.items.len(), parsed.dropped), (1, 1), "{parsed:?}");
}

#[quench_test::test]
fn an_answer_that_is_not_json_is_an_error_that_says_so() {
    assert!(
        parse_flashcards("I cannot do that", &excerpts())
            .unwrap_err()
            .contains("no JSON")
    );
    assert!(parse_flashcards("{\"cards\": [", &excerpts()).is_err());
    assert!(parse_summary("{}").unwrap_err().contains("overview"));
}

#[quench_test::test]
fn terms_are_checked_like_cards() {
    let raw = r#"{"terms":[
        {"term":"Ribosome","definition":"Assembles proteins from amino acids.","ref":2},
        {"term":"Ribosome","definition":"Assembles proteins from amino acids.","ref":2},
        {"term":"Nucleus","definition":"Holds the genome of the cell.","ref":1}
    ]}"#;
    let parsed = parse_terms(raw, &excerpts()).unwrap();
    assert_eq!(parsed.items.len(), 1);
    assert_eq!(parsed.dropped, 2);
}

#[quench_test::test]
fn questions_of_each_kind_are_read_and_the_bad_ones_dropped() {
    let raw = r#"{"questions":[
        {"kind":"choice","question":"What do mitochondria produce?","choices":["ATP","Proteins","Lipids","Glucose"],"answer":0,"explanation":"They produce ATP.","topic":"Organelles","ref":1},
        {"kind":"true_false","question":"Ribosomes assemble proteins.","choices":[],"answer":true,"explanation":"They do.","topic":"Organelles","ref":2},
        {"kind":"short","question":"What carries the sequence for a ribosome?","choices":[],"answer":"Messenger RNA carries the sequence.","explanation":"","topic":"Translation","ref":2},
        {"kind":"choice","question":"Two the same?","choices":["ATP","atp","Lipids"],"answer":0,"explanation":"","topic":"","ref":1},
        {"kind":"choice","question":"Answer out of range?","choices":["ATP","Proteins","Lipids"],"answer":7,"explanation":"","topic":"","ref":1},
        {"kind":"short","question":"Unbacked?","choices":[],"answer":"Quantum chromodynamics explains it.","explanation":"","topic":"","ref":1},
        {"kind":"essay","question":"Unknown kind","choices":[],"answer":"x","explanation":"","topic":"","ref":1}
    ]}"#;
    let parsed = parse_questions(raw, &excerpts()).unwrap();
    assert_eq!(parsed.items.len(), 3, "{parsed:?}");
    assert_eq!(parsed.dropped, 4);
    let choice = &parsed.items[0];
    assert_eq!(choice.kind, Kind::Choice);
    assert_eq!(
        choice.answer_text(),
        "ATP",
        "the answer follows the choices when they are rotated"
    );
    assert_eq!(choice.is_correct(&choice.answer), Some(true));
    assert_eq!(choice.is_correct("9"), Some(false));
    let tf = &parsed.items[1];
    assert_eq!(
        (tf.kind, tf.answer.as_str(), tf.answer_text().as_str()),
        (Kind::TrueFalse, "true", "True")
    );
    assert_eq!(tf.is_correct("TRUE"), Some(true));
    let short = &parsed.items[2];
    assert_eq!(
        short.is_correct("anything"),
        None,
        "a short answer is marked by the person"
    );
}

#[quench_test::test]
fn a_choice_answer_may_be_a_letter_a_digit_string_or_the_text() {
    for answer in ["\"A\"", "\"0\"", "\"ATP\""] {
        let raw = format!(
            r#"{{"questions":[{{"kind":"choice","question":"What do mitochondria produce?","choices":["ATP","Proteins","Lipids"],"answer":{answer},"explanation":"","topic":"","ref":1}}]}}"#
        );
        let parsed = parse_questions(&raw, &excerpts()).unwrap();
        assert_eq!(parsed.items.len(), 1, "{answer}");
        assert_eq!(parsed.items[0].answer_text(), "ATP", "{answer}");
    }
}

#[quench_test::test]
fn rotation_spreads_the_right_answers_over_positions() {
    let mut positions = std::collections::BTreeSet::new();
    for i in 0..12 {
        let raw = format!(
            r#"{{"questions":[{{"kind":"choice","question":"What do mitochondria produce, number {i}?","choices":["ATP","Proteins","Lipids","Sugar"],"answer":0,"explanation":"","topic":"","ref":1}}]}}"#
        );
        let q = parse_questions(&raw, &excerpts()).unwrap().items.remove(0);
        assert_eq!(q.answer_text(), "ATP");
        positions.insert(q.answer);
    }
    assert!(positions.len() >= 3, "{positions:?}");
}

#[quench_test::test]
fn summary_and_notes() {
    let s = parse_summary(
        r#"{"overview":"Cells have organelles.","points":["Mitochondria make ATP","  ",""]}"#,
    )
    .unwrap();
    assert_eq!(s.points, ["Mitochondria make ATP"]);
    let n = parse_notes(
        r#"{"sections":[{"heading":"Organelles","points":["a","b"]},{"heading":"","points":["lost"]},{"heading":"Empty","points":[]}]}"#,
    )
    .unwrap();
    assert_eq!(n.sections.len(), 1);
    assert!(parse_notes(r#"{"sections":[]}"#).is_err());
}

#[quench_test::test]
fn the_mind_map_is_trimmed_to_a_size_a_page_can_draw() {
    let leaves: String = (0..9)
        .map(|i| format!(r#"{{"label":"leaf {i}"}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let branches: String = (0..12)
        .map(|i| format!(r#"{{"label":"branch {i}","children":[{{"label":"mid","children":[{{"label":"low","children":[{{"label":"too deep"}}]}}]}},{leaves}]}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let map = parse_mindmap(&format!(r#"{{"title":"Cells","children":[{branches}]}}"#)).unwrap();
    assert_eq!(map.label, "Cells");
    assert_eq!(map.children.len(), 8);
    assert_eq!(map.children[0].children.len(), 4);
    assert_eq!(map.depth(), 4, "the root and three levels");
    assert!(parse_mindmap(r#"{"title":"x","children":[]}"#).is_err());
    assert_eq!(
        parse_mindmap(r#"{"children":[{"label":"a"}]}"#)
            .unwrap()
            .label,
        "Topic"
    );
}

#[quench_test::test]
fn windows_of_one_source_merge_without_repeats_and_each_has_a_place() {
    let card = |f: &str| Flashcard {
        front: f.into(),
        back: "b".into(),
        ..Flashcard::default()
    };
    let merged = merge_cards(
        vec![
            vec![card("a1"), card("a2"), card("a3")],
            vec![card("b1"), card("A1")],
            vec![card("c1")],
        ],
        5,
    );
    let fronts: Vec<&str> = merged.iter().map(|c| c.front.as_str()).collect();
    assert_eq!(
        fronts,
        ["a1", "b1", "c1", "a2", "a3"],
        "taken in turn, and `A1` repeats `a1`"
    );
}

#[quench_test::test]
fn the_outline_of_a_map_is_indented() {
    let map = MindNode {
        label: "Cells".into(),
        children: vec![MindNode {
            label: "Organelles".into(),
            children: vec![MindNode {
                label: "Mitochondria".into(),
                children: vec![],
            }],
        }],
    };
    assert_eq!(
        outline(&map),
        "- Cells\n  - Organelles\n    - Mitochondria\n"
    );
    assert_eq!((map.count(), map.depth()), (3, 3));
}

#[quench_test::test]
fn a_mark_is_right_only_when_the_verdict_says_correct() {
    let right = parse_mark(r#"{"verdict":"correct","feedback":"Yes [1]."}"#).unwrap();
    assert!(right.right);
    assert_eq!(right.feedback, "Yes.");
    assert!(
        !parse_mark(r#"{"verdict":"partial","feedback":"Half."}"#)
            .unwrap()
            .right
    );
    assert!(
        !parse_mark(r#"Sure: {"verdict":"Wrong","feedback":"No."}"#)
            .unwrap()
            .right
    );
    assert!(parse_mark(r#"{"verdict":"maybe","feedback":""}"#).is_err());
    assert!(parse_mark("no idea").is_err());
}

#[quench_test::test]
fn a_check_gives_one_verdict_for_each_claim() {
    assert_eq!(
        parse_verdicts(r#"{"supported":[true,false]}"#, 2).unwrap(),
        [true, false]
    );
    assert!(parse_verdicts(r#"{"supported":[true]}"#, 2).is_err());
    assert!(parse_verdicts("nothing", 1).is_err());
}
