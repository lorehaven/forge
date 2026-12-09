use forge_docs::chunk::*;
use forge_docs::extract::Segment;
use quench_serde::Value;

const fn small() -> Config {
    Config {
        max_tokens: 20,
        overlap_tokens: 5,
    }
}

#[quench_test::test]
fn a_short_text_is_one_chunk() {
    assert_eq!(chunk_text("one\n\ntwo", small()), ["one\n\ntwo"]);
    assert_eq!(chunk_text("   \n\n  ", small()), Vec::<String>::new());
}

#[quench_test::test]
fn paragraphs_are_kept_whole_and_neighbours_overlap() {
    let a = "alpha ".repeat(10);
    let b = "bravo ".repeat(10);
    let text = format!("{}\n\n{}", a.trim(), b.trim());
    let chunks = chunk_text(&text, small());
    assert_eq!(chunks.len(), 2, "{chunks:?}");
    assert!(chunks[0].starts_with("alpha"));
    assert!(chunks[1].contains("bravo"));
    assert!(
        chunks[1].starts_with("alpha"),
        "the second starts with the tail of the first: {chunks:?}"
    );
}

#[quench_test::test]
fn a_paragraph_over_the_size_is_cut_at_words() {
    let text = "word ".repeat(100);
    let chunks = chunk_text(
        text.trim(),
        Config {
            max_tokens: 20,
            overlap_tokens: 0,
        },
    );
    assert!(chunks.len() >= 5);
    assert!(
        chunks
            .iter()
            .all(|c| tokens(c) <= 21 && !c.starts_with(' ') && !c.ends_with(' '))
    );
}

#[quench_test::test]
fn a_chunk_keeps_the_place_of_its_segment() {
    let segments = vec![
        Segment::with("first page text", "page", Value::from(1)),
        Segment::with("second page text", "page", Value::from(2)),
    ];
    let chunks = chunk_segments(&segments, small());
    let places: Vec<&str> = chunks.iter().map(|c| c.locator.as_str()).collect();
    assert_eq!(places, ["p. 1", "p. 2"]);
}

#[quench_test::test]
fn tokens_are_a_quarter_of_the_characters_rounded_up() {
    assert_eq!((tokens(""), tokens("abcd"), tokens("abcde")), (0, 1, 2));
}
