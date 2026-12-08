//! The phone's small icons, drawn as pictures: the native renderer has no icon font and few symbols in its font, but it
//! draws a drawing (SVG) given as a `data:` address.

use std::fmt::Write;

use quench_ui::prelude::*;

/// What an icon shows.
#[derive(Debug, Clone, Copy)]
pub enum Icon {
    Camera,
    /// A globe: where the web search goes.
    Search,
    /// A chip: the model that answers.
    Model,
    /// Two letters: the language.
    Language,
}

const fn shapes(icon: Icon) -> &'static str {
    match icon {
        Icon::Camera => r#"<path d="M3 8h4l2-3h6l2 3h4v11H3z"/><circle cx="12" cy="13" r="3.5"/>"#,
        Icon::Search => {
            r#"<circle cx="12" cy="12" r="9"/><ellipse cx="12" cy="12" rx="4" ry="9"/><path d="M3 12h18"/>"#
        }
        Icon::Language => {
            r#"<path d="M3 5h10M8 3v2M5 5c1 4 4 7 7 8M11 5c-1 4-4 7-7 8"/><path d="M13 21l4-10 4 10M14.5 17h5"/>"#
        }
        Icon::Model => {
            r#"<rect x="7" y="7" width="10" height="10" rx="2"/><path d="M10 3v4M14 3v4M10 17v4M14 17v4M3 10h4M3 14h4M17 10h4M17 14h4"/>"#
        }
    }
}

/// The icon as a picture, in the secondary text colour of both themes.
#[must_use]
pub fn icon(icon: Icon) -> Element {
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#9a9ca3" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">{}</svg>"##,
        shapes(icon)
    );
    let mut url = String::from("data:image/svg+xml;charset=utf-8,");
    for b in svg.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            url.push(char::from(b));
        } else {
            let _ = write!(url, "%{b:02X}");
        }
    }
    img()
        .attr("src", url)
        .attr("alt", "")
        .attr("style", "width:22px;height:22px")
}
