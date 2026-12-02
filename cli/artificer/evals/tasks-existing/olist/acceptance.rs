use mail_html::sanitize::to_text;

/// The lines of the text, with a marker that stands alone joined to what follows it: an item that begins with a block
/// (a paragraph, a list) puts its marker on a line of its own, for unordered lists already before this change.
fn lines(html: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in to_text(html).lines().filter(|l| !l.is_empty()) {
        let marker = |s: &str| {
            s == "-" || s.strip_suffix('.').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        };
        match out.last_mut() {
            // a marker followed by another marker keeps its own line
            Some(last) if marker(last) && !line.starts_with("- ") && !line.split(' ').next().is_some_and(marker) => {
                last.push(' ');
                last.push_str(line);
            }
            _ => out.push(line.to_string()),
        }
    }
    out
}

#[test]
fn ordered_items_are_numbered_and_each_list_starts_again() {
    assert_eq!(lines("<ol><li>a</li><li>b</li><li>c</li></ol>"), ["1. a", "2. b", "3. c"]);
    assert_eq!(lines("<ol><li>a</li></ol><ol><li>b</li></ol>"), ["1. a", "1. b"]);
    assert_eq!(
        lines("<ol><li><a href=\"https://e.com/\">here</a></li></ol>"),
        ["1. here (https://e.com/)"]
    );
}

#[test]
fn start_sets_the_first_number_and_an_invalid_one_means_one() {
    assert_eq!(lines("<ol start=\"5\"><li>a</li><li>b</li></ol>"), ["5. a", "6. b"]);
    for bad in ["", "x", "2.5", "five"] {
        assert_eq!(
            lines(&format!("<ol start=\"{bad}\"><li>a</li><li>b</li></ol>")),
            ["1. a", "2. b"],
            "start={bad:?}"
        );
    }
}

#[test]
fn extreme_starts_do_not_crash() {
    for start in ["0", "-1", "4294967295", "18446744073709551615", "99999999999999999999", "9223372036854775807"] {
        let html = format!("<ol start=\"{start}\"><li>a</li><li>b</li><li>c</li></ol>");
        let text = to_text(&html);
        assert_eq!(text.lines().count(), 3, "start={start}: {text:?}");
        assert!(text.ends_with('c'), "start={start}: {text:?}");
    }
}

#[test]
fn nested_lists_count_for_themselves() {
    assert_eq!(
        lines("<ol><li>a<ol><li>x</li><li>y</li></ol></li><li>b</li></ol>"),
        ["1. a", "1. x", "2. y", "2. b"]
    );
    assert_eq!(
        lines("<ol><li>a<ul><li>x</li></ul></li><li>b</li></ol>"),
        ["1. a", "- x", "2. b"]
    );
    assert_eq!(
        lines("<ul><li>a<ol start=\"3\"><li>x</li></ol></li><li>b</li></ul>"),
        ["- a", "3. x", "- b"]
    );
    assert_eq!(
        lines("<ol><li>a</li><ul><li>x</li></ul><li>b</li></ol>"),
        ["1. a", "- x", "2. b"]
    );
}

#[test]
fn items_that_begin_with_a_block_keep_their_number() {
    assert_eq!(lines("<ol><li><p>a</p></li><li><p>b</p></li></ol>"), ["1. a", "2. b"]);
    assert_eq!(
        to_text("<ol><li><ul><li>x</li></ul></li><li>b</li></ol>")
            .lines()
            .map(str::trim)
            .collect::<Vec<_>>(),
        ["1.", "- x", "2. b"]
    );
}

#[test]
fn everything_else_is_as_before() {
    assert_eq!(to_text("<ul><li>one</li><li>two</li></ul>"), "- one\n- two");
    assert_eq!(to_text("<ul><li>a<ul><li>x</li></ul></li></ul>"), "- a\n- x");
    assert_eq!(to_text("<li>alone</li>"), "- alone");
    assert_eq!(to_text("<p>a<br>b</p>"), "a\nb");
}
