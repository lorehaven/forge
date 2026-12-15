use sage_core::markdown::{Block, Inline, inline, parse, plain_text};

fn text(s: &str) -> Inline {
    Inline::Text(s.into())
}

#[quench_test::test]
fn paragraph_lines_join_and_blank_lines_separate() {
    assert_eq!(
        parse("one\ntwo\n\nthree"),
        vec![
            Block::Paragraph(vec![text("one two")]),
            Block::Paragraph(vec![text("three")])
        ]
    );
}

#[quench_test::test]
fn headings_from_one_to_six() {
    for level in 1..=6_u8 {
        let blocks = parse(&format!("{} Title", "#".repeat(level as usize)));
        assert_eq!(blocks, vec![Block::Heading(level, vec![text("Title")])]);
    }
    assert!(matches!(parse("####### no")[0], Block::Paragraph(_)));
    assert!(matches!(parse("#nospace")[0], Block::Paragraph(_)));
}

#[quench_test::test]
fn lists_group_even_across_blank_lines() {
    let blocks = parse("- **a**: x\n\n- b\n1. one\n2. two");
    assert_eq!(
        blocks,
        vec![
            Block::List {
                ordered: false,
                items: vec![
                    vec![Inline::Strong(vec![text("a")]), text(": x")],
                    vec![text("b")]
                ]
            },
            Block::List {
                ordered: true,
                items: vec![vec![text("one")], vec![text("two")]]
            },
        ]
    );
}

#[quench_test::test]
fn a_rule_is_three_or_more_of_one_mark() {
    assert_eq!(parse("---"), vec![Block::Rule]);
    assert_eq!(parse("*****"), vec![Block::Rule]);
    assert!(matches!(parse("--")[0], Block::Paragraph(_)));
    assert!(matches!(parse("-*-")[0], Block::Paragraph(_)));
}

#[quench_test::test]
fn a_table_has_a_head_and_rows_without_the_divider() {
    let blocks = parse("| a | **b** |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |");
    assert_eq!(
        blocks,
        vec![Block::Table {
            head: vec![vec![text("a")], vec![Inline::Strong(vec![text("b")])]],
            rows: vec![
                vec![vec![text("1")], vec![text("2")]],
                vec![vec![text("3")], vec![text("4")]]
            ],
        }]
    );
    // A single row is only text.
    assert!(matches!(parse("| a |")[0], Block::Paragraph(_)));
}

#[quench_test::test]
fn fences_carry_their_language_and_code_is_kept_as_written() {
    let blocks = parse("before\n```rust\nfn main() {}\n  <b>x</b>\n```\nafter");
    assert_eq!(
        blocks,
        vec![
            Block::Paragraph(vec![text("before")]),
            Block::Code {
                lang: "rust".into(),
                code: "fn main() {}\n  <b>x</b>".into()
            },
            Block::Paragraph(vec![text("after")]),
        ]
    );
    // No language: the header says "code"; a first line with spaces is code, not a language.
    assert_eq!(
        parse("```\nplain\n```"),
        vec![Block::Code {
            lang: "code".into(),
            code: "plain".into()
        }]
    );
    assert_eq!(
        parse("```let a = 1\nb```"),
        vec![Block::Code {
            lang: "code".into(),
            code: "let a = 1\nb".into()
        }]
    );
}

#[quench_test::test]
fn a_fence_still_arriving_is_a_code_block_so_far() {
    let blocks = parse("text\n```py\nprint(1)");
    assert_eq!(blocks.len(), 2);
    assert_eq!(
        blocks[1],
        Block::Code {
            lang: "py".into(),
            code: "print(1)".into()
        }
    );
}

#[quench_test::test]
fn inline_marks() {
    assert_eq!(
        inline("a **b** and *c* and `d` e"),
        vec![
            text("a "),
            Inline::Strong(vec![text("b")]),
            text(" and "),
            Inline::Em(vec![text("c")]),
            text(" and "),
            Inline::Code("d".into()),
            text(" e"),
        ]
    );
    assert_eq!(
        inline("__b__ and _i_"),
        vec![
            Inline::Strong(vec![text("b")]),
            text(" and "),
            Inline::Em(vec![text("i")])
        ]
    );
    // Code keeps its marks.
    assert_eq!(inline("`**x**`"), vec![Inline::Code("**x**".into())]);
}

#[quench_test::test]
fn underscores_inside_words_are_not_emphasis() {
    assert_eq!(inline("snake_case_name"), vec![text("snake_case_name")]);
    assert_eq!(inline("a * b"), vec![text("a * b")]);
    assert_eq!(inline("unclosed **bold"), vec![text("unclosed **bold")]);
    assert_eq!(inline("2 * 3 * 4"), vec![text("2 * 3 * 4")]);
}

#[quench_test::test]
fn links_are_clickable_only_for_safe_addresses() {
    assert_eq!(
        inline("see [the docs](https://example.com/a?b=1) now"),
        vec![
            text("see "),
            Inline::Link {
                href: "https://example.com/a?b=1".into(),
                text: vec![text("the docs")]
            },
            text(" now"),
        ]
    );
    assert_eq!(inline("[x](javascript:alert(1))"), vec![text("x)")]);
    assert_eq!(
        inline("[mail](mailto:a@b.c)"),
        vec![Inline::Link {
            href: "mailto:a@b.c".into(),
            text: vec![text("mail")]
        }]
    );
}

#[quench_test::test]
fn markup_in_text_stays_text() {
    let blocks = parse("<script>alert(1)</script> & <b>x</b>");
    assert_eq!(
        blocks,
        vec![Block::Paragraph(vec![text(
            "<script>alert(1)</script> & <b>x</b>"
        )])]
    );
}

#[quench_test::test]
fn a_tool_result_card_becomes_a_tool_block() {
    let card = "<div class=\"tool-result tool-success\"><div class=\"tool-header\"><span class=\"tool-icon\">🔍</span>\
<span class=\"tool-name\">web_search \"rust &amp; wasm\"</span></div><div class=\"tool-content\"><p>First &lt;result&gt;</p>\n<ul><li>one</li><li>two</li></ul></div></div>";
    let blocks = parse(&format!("Intro\n\n{card}\n\nOutro"));
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0], Block::Paragraph(vec![text("Intro")]));
    let Block::Tool {
        name,
        error,
        paragraphs,
    } = &blocks[1]
    else {
        panic!("{blocks:?}");
    };
    assert_eq!(name, "web_search \"rust & wasm\"");
    assert!(!error);
    assert_eq!(paragraphs.len(), 2, "{paragraphs:?}");
    assert_eq!(paragraphs[0], "First <result>");
    assert!(paragraphs[1].contains("- one") && paragraphs[1].contains("- two"));
    assert_eq!(blocks[2], Block::Paragraph(vec![text("Outro")]));
}

#[quench_test::test]
fn a_failed_tool_is_marked_and_an_open_card_is_text() {
    let failed = "<div class=\"tool-result tool-error\"><div class=\"tool-header\"><span class=\"tool-name\">calculator</span></div><div class=\"tool-content\"><p>division by zero</p></div></div>";
    let Block::Tool { error, name, .. } = &parse(failed)[0] else {
        panic!()
    };
    assert!(error);
    assert_eq!(name, "calculator");
    let open = "<div class=\"tool-result tool-success\"><div class=\"tool-header\">";
    assert!(matches!(parse(open)[0], Block::Paragraph(_)));
}

#[quench_test::test]
fn plain_text_drops_the_marks() {
    assert_eq!(
        plain_text(&inline("a **b** [c](https://x.y) `d`")),
        "a b c d"
    );
}

fn kinds(lang: &str, code: &str) -> Vec<(sage_core::highlight::Kind, String)> {
    sage_core::highlight::highlight(lang, code)
        .into_iter()
        .map(|t| (t.kind, t.text))
        .collect()
}

#[quench_test::test]
fn code_is_split_into_keywords_strings_comments_and_numbers() {
    use sage_core::highlight::Kind::{Comment, Function, Keyword, Number, Plain, String, Type};
    let got = kinds(
        "rust",
        "fn main() { let x = 42; // go\n    Vec::new(\"a\\\"b\") }",
    );
    let find = |text: &str| got.iter().find(|(_, t)| t.contains(text)).map(|(k, _)| *k);
    assert_eq!(find("fn"), Some(Keyword));
    assert_eq!(find("main"), Some(Function));
    assert_eq!(find("let"), Some(Keyword));
    assert_eq!(find("42"), Some(Number));
    assert_eq!(find("// go"), Some(Comment));
    assert_eq!(find("Vec"), Some(Type));
    assert_eq!(
        find("\"a\\\"b\""),
        Some(String),
        "an escaped quote does not end the string"
    );
    assert_eq!(find("="), Some(Plain));
}

#[quench_test::test]
fn highlighting_never_loses_or_reorders_the_code() {
    for (lang, code) in [
        (
            "python",
            "def f(x):\n    \"\"\"doc\n    more\"\"\"\n    return x  # done\n",
        ),
        ("javascript", "const s = `a\nb ${c}`; /* open"),
        ("sql", "SELECT name FROM t WHERE id = 'unterminated"),
        ("bash", "echo \"héllo wörld\" # ✓ ok"),
        ("json", "{\"a\": [1, 2.5e3, null]}"),
        ("html", "<p class=\"x\"><!-- c --></p>"),
        ("klingon", "qapla'!"),
        ("rust", ""),
        ("rust", "\"open string"),
    ] {
        let joined: String = sage_core::highlight::highlight(lang, code)
            .into_iter()
            .map(|t| t.text)
            .collect();
        assert_eq!(joined, code, "{lang}");
    }
}

#[quench_test::test]
fn a_language_is_matched_by_any_of_its_names_and_an_unknown_one_stays_plain() {
    use sage_core::highlight::Kind;
    assert_eq!(kinds("RS", "fn")[0].0, Kind::Keyword);
    assert_eq!(kinds("py", "def")[0].0, Kind::Keyword);
    assert_eq!(
        kinds("SQL", "select")[0].0,
        Kind::Keyword,
        "SQL keywords ignore case"
    );
    assert_eq!(
        kinds("code", "fn main"),
        vec![(Kind::Plain, "fn main".to_string())]
    );
    assert_eq!(kinds("python", "\"\"\"a\nb\"\"\"")[0].0, Kind::String);
}

#[quench_test::test]
fn citations_are_read_but_links_and_other_brackets_are_not() {
    use sage_core::markdown::{Inline, inline};
    assert_eq!(
        inline("a [1] b [2, 3]."),
        vec![
            Inline::Text("a ".into()),
            Inline::Cite(vec![1]),
            Inline::Text(" b ".into()),
            Inline::Cite(vec![2, 3]),
            Inline::Text(".".into()),
        ]
    );
    // a link whose text is a number, a bracket of words, an open or a huge number stay as they were
    assert!(matches!(
        inline("[1](https://x.example)")[0],
        Inline::Link { .. }
    ));
    assert_eq!(
        inline("[note] [1, a] [12345] [1"),
        vec![Inline::Text("[note] [1, a] [12345] [1".into())]
    );
    assert_eq!(
        sage_core::markdown::plain_text(&inline("x [1,2]")),
        "x [1, 2]"
    );
}

#[quench_test::test]
fn a_web_source_knows_its_number_and_page() {
    use sage_core::Source;
    let web = Source {
        file_name: "[12] example.com".into(),
        chunk_index: None,
        detail: Some("https://example.com/a".into()),
        similarity: None,
    };
    assert_eq!(web.number(), Some(12));
    assert_eq!(web.url(), Some("https://example.com/a"));
    let file = Source {
        file_name: "notes.txt".into(),
        chunk_index: Some(1),
        detail: Some("not a page".into()),
        similarity: Some(0.5),
    };
    assert_eq!((file.number(), file.url()), (None, None));
}

fn export_labels() -> sage_core::export::Labels {
    sage_core::export::Labels {
        you: "You".into(),
        sage: "Sage".into(),
        sources: "Sources".into(),
        attached: "Attached".into(),
        exported: "Exported".into(),
    }
}

fn export_node(role: &str, content: &str) -> sage_core::MessageNode {
    sage_core::MessageNode {
        id: "m".into(),
        parent_id: None,
        role: role.into(),
        content: content.into(),
        created_at: "2026-12-06T10:00:00Z".into(),
        siblings: vec!["m".into()],
        sources: Vec::new(),
        attachments: Vec::new(),
    }
}

#[quench_test::test]
fn a_conversation_exports_as_markdown_with_its_sources() {
    let mut answer = export_node(
        "assistant",
        "# Heading\n\nThe tower is **330 m** [1], see `a|b`.\n\n- one\n- two\n\n| a | b |\n|---|---|\n| 1 | x |\n\n```rust\nfn main() {}\n```",
    );
    answer.sources = vec![
        sage_core::Source {
            file_name: "[1] example.com".into(),
            chunk_index: None,
            detail: Some("https://example.com/a".into()),
            similarity: None,
        },
        sage_core::Source {
            file_name: "notes.txt".into(),
            chunk_index: Some(3),
            detail: None,
            similarity: Some(0.8),
        },
    ];
    let mut question = export_node("user", "How *tall*?");
    question.attachments = vec![sage_core::FileInfo {
        id: "f".into(),
        file_name: "photo.png".into(),
        mime_type: "image/png".into(),
        file_size: 1,
        conversation_id: None,
        project_id: None,
        message_id: None,
        status: "ready".into(),
        error_message: None,
    }];
    let md = sage_core::export::markdown(
        "Eiffel",
        "2026-12-06",
        &[question, answer],
        &export_labels(),
    );
    assert!(
        md.starts_with("# Eiffel\n\n*Exported 2026-12-06*\n\n## You\n\nHow *tall*?"),
        "{md}"
    );
    assert!(md.contains("*Attached: photo.png*"), "{md}");
    assert!(
        md.contains("## Sage\n\n### Heading"),
        "headings sit under the message's: {md}"
    );
    assert!(
        md.contains("**330 m** [\\[1\\]](https://example.com/a)"),
        "{md}"
    );
    assert!(md.contains("- one\n- two"), "{md}");
    assert!(md.contains("| a | b |\n| --- | --- |\n| 1 | x |"), "{md}");
    assert!(md.contains("```rust\nfn main() {}\n```"), "{md}");
    assert!(
        md.contains("**Sources**\n\n1. [example.com](https://example.com/a)\n- notes.txt (#3)"),
        "{md}"
    );
    assert!(md.ends_with('\n'));
}

#[quench_test::test]
fn exported_text_escapes_what_would_become_markup() {
    let md = sage_core::export::markdown(
        "",
        "2026-12-06",
        &[export_node("assistant", "Use `x` here, and 2 * 3 = 6.")],
        &export_labels(),
    );
    assert!(md.starts_with("# Sage\n"), "{md}");
    assert!(md.contains("Use `x` here, and 2 \\* 3 = 6."), "{md}");
}

#[quench_test::test]
fn files_are_named_after_the_chat_and_the_day() {
    use sage_core::export::file_name;
    assert_eq!(
        file_name("Dysk SSD: 2 TB?", "2026-12-06", "md"),
        "Dysk-SSD-2-TB-2026-12-06.md"
    );
    assert_eq!(
        file_name("  ", "2026-12-06", "md"),
        "sage-chat-2026-12-06.md"
    );
    assert_eq!(
        file_name("../../etc/passwd", "2026-12-06", "md"),
        "etc-passwd-2026-12-06.md"
    );
    assert_eq!(sage_core::date_of(1_796_558_400_000), "2026-12-06");
    assert_eq!(sage_core::date_of(0), "1970-01-01");
    assert_eq!(sage_core::date_of(951_782_400_000), "2000-02-29");
}

#[quench_test::test]
fn pages_drawings_documents_and_long_code_are_artifacts_but_snippets_are_not() {
    use sage_core::artifact::{Kind, in_text, kind_of, versions};
    assert_eq!(kind_of("html", "<p>"), Some(Kind::Html));
    assert_eq!(kind_of("SVG", "<svg/>"), Some(Kind::Svg));
    assert_eq!(kind_of("md", "# x"), Some(Kind::Markdown));
    assert_eq!(kind_of("rust", "fn main() {}"), None);
    assert_eq!(
        kind_of("rust", &"let x = 1;\n".repeat(12)),
        Some(Kind::Code)
    );
    assert_eq!(
        kind_of("code", &"x\n".repeat(50)),
        None,
        "an unnamed block is not worth a panel"
    );
    assert!(Kind::Html.has_preview() && !Kind::Code.has_preview());

    let two = in_text(
        "a\n\n```html\n<p>1</p>\n```\n\ntext\n\n```python\nprint(1)\n```\n\n```html\n<p>2</p>\n```",
    );
    assert_eq!(two.len(), 2);
    assert_eq!(
        (two[0].lang.as_str(), two[0].code.as_str()),
        ("html", "<p>1</p>")
    );

    let msgs = [
        export_node("user", "make a page ```html\nnot mine\n```"),
        export_node("assistant", "```html\n<p>1</p>\n```"),
        export_node("assistant", "better:\n\n```html\n<p>2</p>\n```"),
    ];
    assert_eq!(
        versions(&msgs, "HTML"),
        vec!["<p>1</p>".to_string(), "<p>2</p>".to_string()]
    );
}

#[quench_test::test]
fn a_drawing_runs_on_a_plain_page_and_files_are_named_by_kind() {
    use sage_core::artifact::{Kind, file_name, page_of};
    assert!(page_of(Kind::Svg, "<svg></svg>").ends_with("<svg></svg>"));
    assert!(page_of(Kind::Svg, "<svg></svg>").starts_with("<!doctype html>"));
    assert_eq!(page_of(Kind::Html, "<p>x</p>"), "<p>x</p>");
    assert_eq!(file_name("html", Kind::Html), "artifact.html");
    assert_eq!(file_name("Rust", Kind::Code), "artifact.rs");
    assert_eq!(file_name("zig", Kind::Code), "artifact.txt");
}

#[quench_test::test]
fn a_shared_page_has_the_messages_as_safe_script_free_html() {
    use sage_core::html::{escape, page};
    use sage_core::{SharedChat, SharedMessage};
    assert_eq!(
        escape("<a href=\"x\">&'"),
        "&lt;a href=&quot;x&quot;&gt;&amp;&#39;"
    );
    let chat = SharedChat {
        title: "<b>Title</b>".into(),
        shared_at: "2026-12-06T10:00:00Z".into(),
        messages: vec![
            SharedMessage {
                role: "user".into(),
                content: "hi <img src=x onerror=alert(1)>".into(),
            },
            SharedMessage {
                role: "assistant".into(),
                content: "# Head\n\n**bold** `code` [1]\n\n- a\n- b\n\n```rust\nlet x = \"<script>\";\n```\n\n[bad](javascript:alert(1)) [ok](https://example.com)\n\n| a | b |\n|---|---|\n| 1 | 2 |".into(),
            },
        ],
    };
    let html = page(&chat, ["You", "Sage", "footer", "Shared on"]);
    assert!(
        html.contains("<title>&lt;b&gt;Title&lt;/b&gt;</title>"),
        "{html}"
    );
    assert!(html.contains("Shared on 2026-12-06"));
    for needle in [
        "<h1>Head</h1>",
        "<strong>bold</strong>",
        "<code>code</code>",
        "<li>a</li>",
        "<th>a</th>",
        "<td>2</td>",
        "<figcaption>rust</figcaption>",
        "href=\"https://example.com\"",
        "rel=\"noopener noreferrer nofollow\"",
        "&lt;script&gt;",
        "&lt;img src=x onerror=alert(1)&gt;",
    ] {
        assert!(html.contains(needle), "{needle}: {html}");
    }
    // no live tag from the content, no script, no javascript: address
    assert!(
        !html.contains("<img") && !html.contains("<script") && !html.contains("javascript:"),
        "{html}"
    );
    assert!(html.contains("noindex"));
}

#[quench_test::test]
fn a_conversation_exports_as_json_without_what_only_means_something_inside_sage() {
    let mut answer = export_node("assistant", "It is **330 m** [1].");
    answer.sources = vec![sage_core::Source {
        file_name: "[1] example.com".into(),
        chunk_index: None,
        detail: Some("https://example.com/a".into()),
        similarity: None,
    }];
    let question = export_node("user", "How \"tall\"?");

    let text = sage_core::export::json(" Eiffel ", "2026-12-06", &[question, answer]);

    let value: quench_serde::Value = quench_serde::json::from_str(&text).unwrap();
    assert_eq!(value["title"].as_str(), Some("Eiffel"));
    assert_eq!(value["exported"].as_str(), Some("2026-12-06"));
    let messages = value["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["role"].as_str(), Some("user"));
    assert_eq!(messages[0]["content"].as_str(), Some("How \"tall\"?"));
    assert_eq!(
        messages[1]["sources"][0]["detail"].as_str(),
        Some("https://example.com/a")
    );
    assert!(
        !text.contains("\"id\"") && !text.contains("siblings"),
        "{text}"
    );
    assert!(text.ends_with('\n'));
}
