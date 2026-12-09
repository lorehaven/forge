use forge_docs::extract::*;

fn zip(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut w = quench_archive::zip::Writer::new();
    for (name, body) in entries {
        w.add(name, body.as_bytes()).unwrap();
    }
    w.finish().unwrap()
}

#[quench_test::test]
fn markdown_splits_at_headings_and_names_them() {
    let segments = extract_segments(
        "text/markdown",
        b"intro\n\n# One\ntext one\n\n## Two\ntext two\n",
    )
    .unwrap();
    let places: Vec<String> = segments.iter().map(Segment::locator).collect();
    assert_eq!(places, ["", "One", "Two"]);
}

#[quench_test::test]
fn html_is_flattened_to_paragraphs_with_its_title() {
    let html = "<html><head><title>Cells</title><style>p{}</style></head><body><h1>Cells</h1><p>Cells <b>divide</b>.</p><script>x()</script></body></html>";
    let segments = extract_segments("text/html", html.as_bytes()).unwrap();
    assert_eq!(segments[0].locator(), "Cells");
    assert!(
        segments[0].text.contains("Cells divide."),
        "{}",
        segments[0].text
    );
    assert!(!segments[0].text.contains("x()"));
}

#[quench_test::test]
fn csv_rows_carry_their_headers() {
    let segments = extract_segments("text/csv", b"term,meaning\nATP,energy\n").unwrap();
    assert!(segments[0].text.contains("term: ATP, meaning: energy"));
}

#[quench_test::test]
fn empty_and_unknown_files_are_refused_with_a_reason() {
    assert!(
        extract_segments("text/plain", b"   ")
            .unwrap_err()
            .contains("No text")
    );
    assert!(
        extract_segments("application/zip", b"x")
            .unwrap_err()
            .contains("Unsupported")
    );
}

#[quench_test::test]
fn a_word_document_is_read_by_paragraph_and_heading() {
    let xml = r#"<?xml version="1.0"?><w:document><w:body>
        <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Cells</w:t></w:r></w:p>
        <w:p><w:r><w:t xml:space="preserve">Cells divide &amp; </w:t></w:r><w:r><w:t>grow.</w:t></w:r></w:p>
        <w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>Energy</w:t></w:r></w:p>
        <w:p><w:r><w:t>Mitochondria make ATP.</w:t></w:r></w:p>
        </w:body></w:document>"#;
    let data = zip(&[("word/document.xml", xml)]);
    let segments = extract_segments(DOCX, &data).unwrap();
    assert_eq!(segments.len(), 2, "{segments:?}");
    assert_eq!(segments[0].locator(), "Cells");
    assert!(
        segments[0].text.contains("Cells divide & grow."),
        "{}",
        segments[0].text
    );
    assert_eq!(segments[1].locator(), "Energy");
}

#[quench_test::test]
fn a_presentation_is_read_by_slide_in_order() {
    let slide = |text: &str| format!(r"<p:sld><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:sld>");
    let data = zip(&[
        ("ppt/slides/slide10.xml", &slide("ten")),
        ("ppt/slides/slide2.xml", &slide("two")),
        ("ppt/slides/slide1.xml", &slide("one")),
        ("ppt/slideLayouts/slideLayout1.xml", &slide("layout")),
    ]);
    let segments = extract_segments(PPTX, &data).unwrap();
    let texts: Vec<(&str, String)> = segments
        .iter()
        .map(|s| (s.text.as_str(), s.locator()))
        .collect();
    assert_eq!(
        texts,
        [
            ("one", "slide 1".to_string()),
            ("two", "slide 2".to_string()),
            ("ten", "slide 10".to_string())
        ]
    );
}

#[quench_test::test]
fn a_file_that_is_not_an_office_document_says_so() {
    assert!(
        extract_segments(DOCX, b"not a zip")
            .unwrap_err()
            .contains("not a readable")
    );
}

#[quench_test::test]
fn names_say_what_a_file_is() {
    assert_eq!(mime_for_name("Notes.PDF"), Some("application/pdf"));
    assert_eq!(mime_for_name("a.docx"), Some(DOCX));
    assert_eq!(mime_for_name("photo.JPG"), Some("image/jpeg"));
    assert_eq!(mime_for_name("archive.zip"), None);
    assert_eq!(mime_for_name("noextension"), None);
    assert!(is_image_mime("image/png") && !is_image_mime("application/pdf"));
    assert!(
        is_readable_mime("text/markdown")
            && is_readable_mime(PPTX)
            && !is_readable_mime("image/png")
    );
}
