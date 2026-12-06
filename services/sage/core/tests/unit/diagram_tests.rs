use sage_core::artifact::{
    Kind, PatchError, apply_patch, history, kind_of, latest_change, page_of,
};
use sage_core::diagram::render_svg;

const FLOW: &str = "flowchart TD\n  A[Start] --> B{Is it ready?}\n  B -->|yes| C(Ship it)\n  B -- no --> D[Fix it]\n  D --> B\n  C --> E((Done))";

#[quench_test::test]
fn a_flowchart_is_drawn_with_every_node_and_label() {
    let svg = render_svg(FLOW).unwrap();
    assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
    for text in [
        "Start",
        "Is it ready?",
        "yes",
        "Ship it",
        "no",
        "Fix it",
        "Done",
    ] {
        assert!(svg.contains(&format!(">{text}</tspan>")), "{text}: {svg}");
    }
    assert!(svg.contains("<polygon"), "a decision is a diamond");
    assert!(svg.contains("<ellipse"), "(( )) is a circle");
    assert_eq!(
        svg.matches("marker-end=\"url(#arrow)\"").count(),
        5,
        "one arrow per edge, the cycle (D back to B) included"
    );
}

#[quench_test::test]
fn flowchart_directions_chains_and_odd_input_are_handled() {
    let lr = render_svg("graph LR\nA-->B-->C\nA-.->C\nB==>C").unwrap();
    assert!(lr.contains("stroke-dasharray") && lr.contains("stroke-width=\"3\""));
    // left to right: the viewBox is wider than tall
    let vb: Vec<f64> = lr
        .split("viewBox=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .split(' ')
        .map(|n| n.parse().unwrap())
        .collect();
    assert!(vb[2] > vb[3], "{vb:?}");
    // text in an edge, a quoted label with a line break, comments and styling lines
    let odd = render_svg("flowchart TB\n%% a comment\nA[\"Two<br/>lines\"] -- maybe --> B\nstyle A fill:#f9f\nsubgraph s\nB --> C\nend").unwrap();
    assert!(
        odd.contains(">Two</tspan>")
            && odd.contains(">lines</tspan>")
            && odd.contains(">maybe</tspan>"),
        "{odd}"
    );
    // nothing in the drawing can be markup
    let evil = render_svg("graph TD\nA[\"<script>alert(1)</script>\"] --> B").unwrap();
    assert!(!evil.contains("<script"), "{evil}");
    assert!(evil.contains("&lt;script&gt;"));
}

#[quench_test::test]
fn a_sequence_diagram_and_a_pie_chart_are_drawn() {
    let seq = render_svg("sequenceDiagram\nparticipant A as Alice\nparticipant B as Bob\nA->>B: Hello Bob\nB-->>A: Hi\nNote over A,B: a note\nA->>A: think").unwrap();
    for text in ["Alice", "Bob", "Hello Bob", "Hi", "a note", "think"] {
        assert!(seq.contains(&format!(">{text}</tspan>")), "{text}: {seq}");
    }
    assert!(seq.contains("stroke-dasharray=\"6 4\""), "-->> is dashed");
    let pie = render_svg("pie title Pets\n\"Dogs\" : 386\n\"Cats\" : 85\n\"Rats\" : 15").unwrap();
    assert!(
        pie.contains(">Pets</tspan>") && pie.contains("Dogs (79%)"),
        "{pie}"
    );
    assert_eq!(pie.matches("A110 110").count(), 3);
}

#[quench_test::test]
fn unknown_or_empty_diagrams_say_so() {
    assert!(
        render_svg("gantt\ntitle x")
            .unwrap_err()
            .contains("not drawn yet")
    );
    assert!(render_svg("  \n%% only a comment").is_err());
    assert!(render_svg("graph TD\n").unwrap_err().contains("nothing"));
    assert!(render_svg("pie\nfoo").unwrap_err().contains("no slices"));
    let page = page_of(Kind::Mermaid, "gantt");
    assert!(page.starts_with("<!doctype html>") && page.contains("not drawn yet"));
    assert!(page_of(Kind::Mermaid, "graph TD\nA-->B").contains("<svg"));
    assert_eq!(kind_of("mermaid", "graph TD"), Some(Kind::Mermaid));
}

#[quench_test::test]
fn a_huge_diagram_is_refused_not_drawn() {
    let many = "N1 --> N2\n".repeat(200);
    assert!(
        render_svg(&format!("graph TD\n{many}"))
            .unwrap_err()
            .contains("too large")
    );
}

fn answer(text: &str) -> sage_core::MessageNode {
    sage_core::MessageNode {
        id: "m".into(),
        parent_id: None,
        role: "assistant".into(),
        content: text.into(),
        created_at: "x".into(),
        siblings: vec!["m".into()],
        sources: Vec::new(),
        attachments: Vec::new(),
    }
}

#[quench_test::test]
fn an_edit_block_changes_the_artifact_it_names() {
    let base = "<h1>Hi</h1>\n<p style=\"color:blue\">text</p>\n";
    let patch = "<<<<<<< SEARCH\n<p style=\"color:blue\">text</p>\n=======\n<p style=\"color:red\">text</p>\n>>>>>>> REPLACE";
    assert_eq!(
        apply_patch(base, patch).unwrap(),
        "<h1>Hi</h1>\n<p style=\"color:red\">text</p>\n"
    );
    // indentation and trailing spaces a model got wrong still match
    let indented = "<div>\n    <p>a</p>  \n    <p>b</p>\n</div>";
    let fuzzy = "<<<<<<< SEARCH\n<p>a</p>\n<p>b</p>\n=======\n<p>c</p>\n>>>>>>> REPLACE";
    assert_eq!(
        apply_patch(indented, fuzzy).unwrap(),
        "<div>\n<p>c</p>\n</div>"
    );
    // an exact piece of a line keeps the rest of the line
    let inside = "<<<<<<< SEARCH\n<p>a</p>\n=======\n<p>z</p>\n>>>>>>> REPLACE";
    assert_eq!(
        apply_patch(indented, inside).unwrap(),
        "<div>\n    <p>z</p>  \n    <p>b</p>\n</div>"
    );
    // several parts, applied in order
    let two = "<<<<<<< SEARCH\nHi\n=======\nHello\n>>>>>>> REPLACE\n<<<<<<< SEARCH\ntext\n=======\nmore\n>>>>>>> REPLACE";
    assert_eq!(
        apply_patch(base, two).unwrap(),
        "<h1>Hello</h1>\n<p style=\"color:blue\">more</p>\n"
    );
    assert_eq!(apply_patch(base, "no parts"), Err(PatchError::NoHunks));
    let missing = "<<<<<<< SEARCH\nnot there\n=======\nx\n>>>>>>> REPLACE";
    assert_eq!(apply_patch(base, missing), Err(PatchError::NotFound(1)));
}

#[quench_test::test]
fn versions_follow_whole_blocks_and_edits_and_skip_edits_that_do_not_apply() {
    let msgs = [
        answer("```html\n<p>one</p>\n```"),
        answer(
            "small change:\n\n```edit:html\n<<<<<<< SEARCH\none\n=======\ntwo\n>>>>>>> REPLACE\n```",
        ),
        answer("```edit:html\n<<<<<<< SEARCH\nnowhere\n=======\nx\n>>>>>>> REPLACE\n```"),
        answer("```edit:svg\n<<<<<<< SEARCH\na\n=======\nb\n>>>>>>> REPLACE\n```"),
    ];
    let h = history(&msgs, "html");
    assert_eq!(h.len(), 2);
    assert_eq!(
        (h[0].text.as_str(), h[0].patch.is_none()),
        ("<p>one</p>", true)
    );
    assert_eq!(h[1].text, "<p>two</p>");
    assert!(h[1].patch.as_deref().unwrap().contains("SEARCH"));
    // the newest answer changed nothing that applies
    assert_eq!(latest_change(&msgs), None);
    assert_eq!(latest_change(&msgs[..2]), Some(("html".to_string(), 1)));
    assert_eq!(latest_change(&msgs[..1]), Some(("html".to_string(), 0)));
}

#[quench_test::test]
fn unnamed_blocks_that_are_pages_or_drawings_are_found() {
    use sage_core::artifact::{artifact_of, in_text};
    assert_eq!(kind_of("", "<!DOCTYPE html>\n<html>"), Some(Kind::Html));
    assert_eq!(kind_of("code", "  <html lang=en>"), Some(Kind::Html));
    assert_eq!(kind_of("text", "<svg width=1>"), Some(Kind::Svg));
    assert_eq!(kind_of("code", "just words"), None);
    assert_eq!(artifact_of("code", "<svg/>").unwrap().lang, "svg");
    assert_eq!(in_text("```\n<!doctype html><p>x</p>\n```")[0].lang, "html");
    // an edit block is not itself an artifact
    assert_eq!(kind_of("edit:html", &"x\n".repeat(30)), None);
}
