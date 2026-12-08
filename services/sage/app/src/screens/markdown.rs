//! The markdown subset of an answer drawn as elements (see `sage_core::markdown`): text stays text.

use quench_ui::prelude::*;
use sage_core::Source;
use sage_core::highlight::highlight;
use sage_core::markdown::{Block, Inline, parse};

use std::rc::Rc;

use super::Env;
use crate::live::Request;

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

/// Code as lines, for a renderer that collapses white space: a block for each line, its indentation as padding (a run of
/// spaces would be dropped), the spaces inside it made hard ones, scrolling sideways when a line is long.
fn code_lines(lang: &str, code: &str) -> View {
    // Tenths of an em of padding for a column (a tab is four).
    const COLUMN_TENTHS: usize = 6;
    fn line(parts: Vec<View>, indent: usize) -> View {
        let parts = if parts.is_empty() {
            vec![View::text("\u{a0}".to_string())]
        } else {
            parts
        };
        div()
            .class("sg-code-line")
            .attr(
                "style",
                format!(
                    "padding-left:{}.{}em",
                    indent * COLUMN_TENTHS / 10,
                    indent * COLUMN_TENTHS % 10
                ),
            )
            .children(parts)
            .into_view()
    }
    let indent_of = |text: &str| {
        text.chars()
            .take_while(|c| matches!(c, ' ' | '\t'))
            .map(|c| if c == '\t' { 4 } else { 1 })
            .sum::<usize>()
    };
    let indents: Vec<usize> = code.split('\n').map(indent_of).collect();
    let hard = |text: &str| {
        text.replace(' ', "\u{a0}")
            .replace('\t', "\u{a0}\u{a0}\u{a0}\u{a0}")
    };
    let mut lines = Vec::new();
    let mut current: Vec<View> = Vec::new();
    for token in highlight(lang, code) {
        let class = token.kind.class();
        for (at, piece) in token.text.split('\n').enumerate() {
            if at > 0 {
                let indent = indents.get(lines.len()).copied().unwrap_or(0);
                lines.push(line(std::mem::take(&mut current), indent));
            }
            // The start of a line is the padding's.
            let piece = if current.is_empty() {
                piece.trim_start_matches([' ', '\t'])
            } else {
                piece
            };
            if piece.is_empty() {
                continue;
            }
            current.push(class.map_or_else(
                || View::text(hard(piece)),
                |class| span().class(class).text(hard(piece)).into_view(),
            ));
        }
    }
    if !current.is_empty() {
        let indent = indents.get(lines.len()).copied().unwrap_or(0);
        lines.push(line(current, indent));
    }
    div().class("sg-code-lines").children(lines).into_view()
}

/// A fenced block: its language, what the canvas can do with it, and the code.
fn code_block(env: &Env, prefix: &str, index: usize, lang: &str, code: &str) -> View {
    let id = format!("code-{prefix}-{index}");
    div()
        .class("sg-code")
        .child(
            div()
                .class("sg-code-head")
                .child(span().class("sg-code-lang").text(lang.to_string()))
                .child(
                    div()
                        .class("sg-code-actions")
                        .child(open_button(env, lang, code))
                        .child(if env.mobile {
                            // No page script to copy: the share sheet has *Copy* among the apps.
                            let (ask, code) = (Rc::clone(&env.ask), code.to_string());
                            button()
                                .attr("type", "button")
                                .class("sg-copy")
                                .on_click(move || ask(Request::ShareText(code.clone())))
                                .text(env.t.t("ui_share_open"))
                        } else {
                            button()
                                .attr("type", "button")
                                .class("sg-copy")
                                .attr("data-copy-target", id.clone())
                                .text(env.t.t("ui_code_copy"))
                        }),
                ),
        )
        .child(if env.mobile {
            code_lines(lang, code)
        } else {
            pre()
                .child(
                    element("code")
                        .attr("id", id)
                        .children(highlight(lang, code).into_iter().map(|token| {
                            match token.kind.class() {
                                Some(class) => span().class(class).text(token.text).into_view(),
                                None => View::text(token.text),
                            }
                        })),
                )
                .into_view()
        })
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
            for (at, item) in items.iter().enumerate() {
                let mut row = li();
                if env.mobile {
                    // The native renderer draws no list markers: the marker is text.
                    let marker = if *ordered {
                        format!("{}. ", at + 1)
                    } else {
                        "• ".to_string()
                    };
                    row = row.child(span().class("sg-marker").text(marker));
                }
                list = list.child(row.children(inlines(item, cites)));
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
        Block::Code { lang, code } => code_block(env, prefix, index, lang, code),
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
