//! The markdown subset of an answer drawn as elements (see `sage_core::markdown`): text stays text.

use quench_ui::prelude::*;
use sage_core::Source;
use sage_core::highlight::highlight;
use sage_core::markdown::{Block, Inline, parse};

use std::rc::Rc;

use super::Env;

fn inlines(runs: &[Inline], cites: &[Source]) -> Vec<View> {
    runs.iter().map(|run| inline(run, cites)).collect()
}

fn inline(run: &Inline, cites: &[Source]) -> View {
    match run {
        Inline::Text(t) => View::text(t.clone()),
        Inline::Code(c) => element("code")
            .class("sg-inline-code")
            .text(c.clone())
            .into_view(),
        Inline::Cite(numbers) => citation(numbers, cites),
        Inline::Strong(inner) => element("strong")
            .children(inlines(inner, cites))
            .into_view(),
        Inline::Em(inner) => element("em").children(inlines(inner, cites)).into_view(),
        Inline::Link { href, text } => a()
            .attr("href", href.clone())
            .attr("target", "_blank")
            .attr("rel", "noopener noreferrer")
            .children(inlines(text, cites))
            .into_view(),
    }
}

/// `[1, 2]`: each number a link to its source's page when there is one, plain otherwise.
fn citation(numbers: &[u32], cites: &[Source]) -> View {
    let mut parts: Vec<View> = vec![View::text("[".to_string())];
    for (at, number) in numbers.iter().enumerate() {
        if at > 0 {
            parts.push(View::text(", ".to_string()));
        }
        let source = cites.iter().find(|s| s.number() == Some(*number));
        match source.and_then(|s| s.url().map(|url| (s, url))) {
            Some((source, url)) => parts.push(
                a().class("sg-cite")
                    .attr("href", url.to_string())
                    .attr("target", "_blank")
                    .attr("rel", "noopener noreferrer")
                    .attr("title", source.file_name.clone())
                    .text(number.to_string())
                    .into_view(),
            ),
            None => parts.push(View::text(number.to_string())),
        }
    }
    parts.push(View::text("]".to_string()));
    span().class("sg-cites").children(parts).into_view()
}

/// "Open" on a block the canvas can show (a page, a drawing, a document, long code); nothing on a snippet.
fn open_button(env: &Env, lang: &str, code: &str) -> View {
    let Some(artifact) = sage_core::artifact::artifact_of(lang, code) else {
        return View::Empty;
    };
    let kind = artifact.kind;
    let open = Rc::clone(&env.open);
    button()
        .attr("type", "button")
        .class("sg-copy sg-open")
        .on_click(move || open(artifact.clone()))
        .text(env.t.t(if kind.has_preview() {
            "ui_canvas_open_preview"
        } else {
            "ui_canvas_open"
        }))
        .into_view()
}

fn block(env: &Env, cites: &[Source], prefix: &str, index: usize, b: &Block) -> View {
    match b {
        Block::Paragraph(runs) => p().children(inlines(runs, cites)).into_view(),
        Block::Heading(level, runs) => {
            let tag = format!("h{}", (*level).clamp(1, 6));
            element(&tag).children(inlines(runs, cites)).into_view()
        }
        Block::List { ordered, items } => {
            let mut list = element(if *ordered { "ol" } else { "ul" });
            for item in items {
                list = list.child(li().children(inlines(item, cites)));
            }
            list.into_view()
        }
        Block::Table { head, rows } => {
            let mut header = element("tr");
            for cell in head {
                header = header.child(element("th").children(inlines(cell, cites)));
            }
            let mut body = element("tbody");
            for row in rows {
                let mut tr = element("tr");
                for cell in row {
                    tr = tr.child(element("td").children(inlines(cell, cites)));
                }
                body = body.child(tr);
            }
            div()
                .class("sg-table-wrap")
                .child(
                    element("table")
                        .child(element("thead").child(header))
                        .child(body),
                )
                .into_view()
        }
        Block::Rule => element("hr").into_view(),
        Block::Code { lang, code } => {
            let id = format!("code-{prefix}-{index}");
            div()
                .class("sg-code")
                .child(
                    div()
                        .class("sg-code-head")
                        .child(span().class("sg-code-lang").text(lang.clone()))
                        .child(
                            div()
                                .class("sg-code-actions")
                                .child(open_button(env, lang, code))
                                .child(
                                    button()
                                        .attr("type", "button")
                                        .class("sg-copy")
                                        .attr("data-copy-target", id.clone())
                                        .text(env.t.t("ui_code_copy")),
                                ),
                        ),
                )
                .child(
                    pre().child(
                        element("code").attr("id", id).children(
                            highlight(lang, code).into_iter().map(|token| {
                                match token.kind.class() {
                                    Some(class) => span().class(class).text(token.text).into_view(),
                                    None => View::text(token.text),
                                }
                            }),
                        ),
                    ),
                )
                .into_view()
        }
        Block::Tool {
            name,
            error,
            paragraphs,
        } => {
            let mut body = div().class("sg-tool-body");
            for paragraph in paragraphs {
                body = body.child(p().text(paragraph.clone()));
            }
            div()
                .class(if *error {
                    "sg-tool sg-tool-error"
                } else {
                    "sg-tool"
                })
                .child(div().class("sg-tool-name").text(name.clone()))
                .child(body)
                .into_view()
        }
    }
}

/// The message text as blocks. `prefix` keeps the ids of its code blocks apart from other messages'.
///
/// A citation (`[2]`) links to the page of the source with that number, when the message has one.
pub fn render(env: &Env, cites: &[Source], prefix: &str, text: &str) -> Vec<View> {
    parse(text)
        .iter()
        .enumerate()
        .map(|(i, b)| block(env, cites, prefix, i, b))
        .collect()
}
