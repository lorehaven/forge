//! A page or a drawing of the canvas drawn by the program itself, for a host with no browser frame (the phone).
//!
//! A drawing (SVG, or a diagram made into one) is a picture. A page is read with the HTML parser and rebuilt as views: its
//! `<style>` rules are applied to the elements they match (in source order, without the cascade's weighing of selectors),
//! the page's own `style` attributes come last. Scripts do not run, and nothing is fetched: only pictures that carry their
//! data (`data:`) are shown. The point is to see what was made, not to run it; the browser has the real preview.

use std::fmt::Write;

use quench_html::dom::{Document, Node, NodeKind};
use quench_html::selector::Selector;
use quench_ui::prelude::*;

/// The width a drawing is given, in CSS pixels: about the width of a phone's screen.
const WIDTH: f32 = 340.0;

/// What a drawing says of its proportions: its `viewBox`, or else its `width` and `height`.
fn shape(svg: &str) -> (f32, f32) {
    let tag = svg.find("<svg").map_or("", |at| {
        &svg[at..svg[at..].find('>').map_or(svg.len(), |end| at + end)]
    });
    let value = |name: &str| {
        let key = format!("{name}=\"");
        let from = tag.find(&key)? + key.len();
        Some(&tag[from..from + tag[from..].find('"')?])
    };
    let number = |text: &str| {
        text.trim()
            .trim_end_matches("px")
            .parse::<f32>()
            .ok()
            .filter(|n| *n > 0.0)
    };
    if let Some(parts) = value("viewBox") {
        let parts: Vec<f32> = parts
            .split([' ', ','])
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse().ok())
            .collect();
        if let [_, _, w, h] = parts[..]
            && w > 0.0
            && h > 0.0
        {
            return (w, h);
        }
    }
    match (
        value("width").and_then(number),
        value("height").and_then(number),
    ) {
        (Some(w), Some(h)) => (w, h),
        _ => (4.0, 3.0),
    }
}

/// A drawing as a picture that fills the width.
#[must_use]
pub fn drawing(svg: &str) -> Element {
    let mut url = String::from("data:image/svg+xml;charset=utf-8,");
    for b in svg.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            url.push(char::from(b));
        } else {
            let _ = write!(url, "%{b:02X}");
        }
    }
    // The picture is given both sides, in the proportions of the drawing: the renderer has no aspect ratio to keep.
    let (width, height) = shape(svg);
    img().attr("src", url).attr("alt", "").attr(
        "style",
        format!(
            "width:{WIDTH}px;height:{:.0}px;max-width:100%",
            WIDTH * height / width
        ),
    )
}

/// What the `<style>` elements of the page say: a selector and its declarations, in order.
fn rules(doc: &Document) -> Vec<(Selector, String)> {
    let Ok(styles) = Selector::parse("style") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for sheet in doc.select(&styles) {
        let text = strip_comments(&sheet.text());
        let (mut depth, mut head, mut body) = (0usize, String::new(), String::new());
        for c in text.chars() {
            match c {
                '{' => {
                    depth += 1;
                    if depth > 1 {
                        body.push(c);
                    }
                }
                '}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        // An at-rule (`@media`, `@keyframes`) has rules inside it: left out.
                        if !head.trim_start().starts_with('@') && !body.contains('{') {
                            for one in head.split(',') {
                                if let Ok(selector) = Selector::parse(one.trim()) {
                                    out.push((selector, body.trim().to_string()));
                                }
                            }
                        }
                        head.clear();
                        body.clear();
                    } else {
                        body.push(c);
                    }
                }
                _ if depth == 0 => head.push(c),
                _ => body.push(c),
            }
        }
    }
    out
}

fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = rest[start..]
            .find("*/")
            .map_or("", |end| &rest[start + end + 2..]);
    }
    out.push_str(rest);
    out
}

/// The tags that draw nothing, or that would run or fetch something.
const SKIPPED: [&str; 11] = [
    "head", "script", "style", "title", "meta", "link", "template", "noscript", "iframe", "object",
    "embed",
];

fn build<'a>(node: Node<'a>, styles: &[(Node<'a>, String)]) -> Option<View> {
    match node.kind() {
        NodeKind::Text => {
            let text = node.as_text().unwrap_or_default();
            (!text.trim().is_empty()).then(|| View::text(text.to_string()))
        }
        NodeKind::Element => {
            let tag = node.name()?;
            if SKIPPED.contains(&tag) {
                return None;
            }
            let mut style = styles
                .iter()
                .filter(|(n, _)| *n == node)
                .map(|(_, css)| css.as_str())
                .collect::<Vec<_>>()
                .join(";");
            if let Some(inline) = node.attr("style") {
                style.push(';');
                style.push_str(inline);
            }
            let mut out = element(tag);
            for (name, value) in node.attrs() {
                let safe = match name {
                    "style" | "href" => false,
                    "src" => value.starts_with("data:"),
                    n => !n.starts_with("on"),
                };
                if safe {
                    out = out.attr(name, value.to_string());
                }
            }
            if !style.is_empty() {
                out = out.attr("style", style);
            }
            // The renderer draws no list markers.
            if tag == "li" {
                out = out.child(View::text("• "));
            }
            for child in node.children() {
                if let Some(view) = build(child, styles) {
                    out = out.child(view);
                }
            }
            Some(out.into_view())
        }
        _ => None,
    }
}

/// A page as views: the body, with the page's own rules applied.
#[must_use]
pub fn page(html: &str) -> Element {
    let doc = Document::parse(html);
    let rules = rules(&doc);
    let mut styles = Vec::new();
    for (selector, css) in &rules {
        for node in doc.select(selector) {
            styles.push((node, css.clone()));
        }
    }
    let body = Selector::parse("body")
        .ok()
        .and_then(|s| doc.select(&s).next())
        .unwrap_or_else(|| doc.root_element());
    let mut holder = div().class("sg-page");
    if let Some(view) = build(body, &styles) {
        holder = holder.child(view);
    }
    holder
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use quench_ui::mount;
    use quench_ui::prelude::*;

    use super::{drawing, page};

    fn html_of(view: impl IntoView) -> String {
        let r = Rc::new(TestRenderer::new());
        let _mount = mount(&r, &r.root(), view.into_view());
        r.html()
    }

    #[test]
    fn a_page_is_drawn_with_its_rules_and_without_its_scripts() {
        let html = html_of(page(
            "<!doctype html><title>t</title><style>/* c */ h1, .x { color: red } @media print { h1 { color: blue } }</style>\
             <script>alert(1)</script><body><h1 style=\"margin:0\">Hi</h1><p class=\"x\" onclick=\"bad()\">there \
             <a href=\"https://example.org\">link</a></p></body>",
        ));
        assert!(html.contains("Hi") && html.contains("there"), "{html}");
        assert!(
            html.contains("color: red") || html.contains("color:red"),
            "{html}"
        );
        assert!(html.contains("margin:0"), "{html}");
        assert!(
            !html.contains("alert") && !html.contains("onclick") && !html.contains("blue"),
            "{html}"
        );
        assert!(
            !html.contains("href"),
            "nothing is fetched or followed: {html}"
        );
    }

    #[test]
    fn only_pictures_that_carry_their_data_are_shown() {
        let html = html_of(page(
            "<img src=\"https://example.org/a.png\"><img src=\"data:image/png;base64,AAAA\">",
        ));
        assert!(!html.contains("example.org"), "{html}");
        assert!(html.contains("data:image/png"), "{html}");
    }

    #[test]
    fn a_drawing_is_a_picture_with_its_bytes_in_the_address() {
        let html = html_of(drawing("<svg width=\"2\" height=\"2\"><rect/></svg>"));
        assert!(html.contains("data:image/svg+xml"), "{html}");
        assert!(html.contains("%3Csvg"), "{html}");
    }
}
