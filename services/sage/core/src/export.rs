//! A conversation as a file: what "Export as Markdown" and "Export as JSON" save.
//!
//! The answers are read with the same parser the page draws them with and written back out, so a tool's result card (stored as
//! HTML) comes out as a quotation and nothing in the file is markup the page did not already treat as text.

use quench_serde::Serialize;

use crate::markdown::{Block, Inline, parse};
use crate::model::{MessageNode, Source};

/// The words the file uses, in the person's language.
#[derive(Debug, Clone)]
pub struct Labels {
    pub you: String,
    pub sage: String,
    pub sources: String,
    pub attached: String,
    pub exported: String,
}

/// Escapes what would turn plain text into markup.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '*' | '`') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn inlines(runs: &[Inline], sources: &[Source]) -> String {
    runs.iter().map(|run| inline(run, sources)).collect()
}

fn inline(run: &Inline, sources: &[Source]) -> String {
    match run {
        Inline::Text(t) => escape(t),
        Inline::Code(c) => {
            let fence = if c.contains('`') { "``" } else { "`" };
            format!("{fence}{c}{fence}")
        }
        Inline::Strong(inner) => format!("**{}**", inlines(inner, sources)),
        Inline::Em(inner) => format!("*{}*", inlines(inner, sources)),
        Inline::Link { href, text } => format!("[{}]({href})", inlines(text, sources)),
        Inline::Cite(numbers) => numbers
            .iter()
            .map(|n| {
                sources
                    .iter()
                    .find(|s| s.number() == Some(*n))
                    .and_then(Source::url)
                    .map_or_else(|| format!("\\[{n}\\]"), |url| format!("[\\[{n}\\]]({url})"))
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn cell(runs: &[Inline], sources: &[Source]) -> String {
    inlines(runs, sources)
        .replace('|', "\\|")
        .replace('\n', " ")
}

/// A fence longer than any run of backticks in the code.
fn fence_for(code: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in code.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    "`".repeat(longest.max(2) + 1)
}

/// One block as markdown; headings sit `shift` levels lower than they were written, under the message's own heading.
fn block(b: &Block, sources: &[Source], shift: u8) -> String {
    match b {
        Block::Paragraph(runs) => inlines(runs, sources),
        Block::Heading(level, runs) => {
            format!(
                "{} {}",
                "#".repeat(usize::from((level + shift).min(6))),
                inlines(runs, sources)
            )
        }
        Block::List { ordered, items } => items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let marker = if *ordered {
                    format!("{}.", i + 1)
                } else {
                    "-".to_string()
                };
                format!("{marker} {}", inlines(item, sources))
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Block::Table { head, rows } => {
            let line = |cells: Vec<String>| format!("| {} |", cells.join(" | "));
            let mut out = vec![
                line(head.iter().map(|c| cell(c, sources)).collect()),
                line(head.iter().map(|_| "---".to_string()).collect()),
            ];
            for row in rows {
                out.push(line(row.iter().map(|c| cell(c, sources)).collect()));
            }
            out.join("\n")
        }
        Block::Rule => "---".to_string(),
        Block::Code { lang, code } => {
            let fence = fence_for(code);
            let lang = if lang == "code" { "" } else { lang.as_str() };
            format!("{fence}{lang}\n{}\n{fence}", code.trim_end_matches('\n'))
        }
        Block::Tool {
            name, paragraphs, ..
        } => {
            let mut lines = vec![format!("> **{}**", escape(name))];
            for paragraph in paragraphs {
                lines.push(">".to_string());
                lines.extend(paragraph.lines().map(|l| format!("> {l}")));
            }
            lines.join("\n")
        }
    }
}

/// A message's text as markdown.
fn body(text: &str, sources: &[Source], shift: u8) -> String {
    parse(text)
        .iter()
        .map(|b| block(b, sources, shift))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The sources of an answer: the pages in the order they are cited, then the files' excerpts.
fn source_list(sources: &[Source]) -> String {
    let mut ordered: Vec<&Source> = sources.iter().collect();
    ordered.sort_by_key(|s| s.number().unwrap_or(u32::MAX));
    ordered
        .iter()
        .map(|s| match (s.number(), s.url()) {
            (Some(n), Some(url)) => {
                let label = s
                    .file_name
                    .split_once("] ")
                    .map_or(s.file_name.as_str(), |(_, rest)| rest);
                format!("{n}. [{label}]({url})")
            }
            _ => s.chunk_index.map_or_else(
                || format!("- {}", escape(&s.file_name)),
                |chunk| format!("- {} (#{chunk})", escape(&s.file_name)),
            ),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The whole conversation as a markdown document.
#[must_use]
pub fn markdown(title: &str, date: &str, messages: &[MessageNode], labels: &Labels) -> String {
    let title = title.trim();
    let mut parts = vec![
        format!("# {}", if title.is_empty() { "Sage" } else { title }),
        format!("*{} {date}*", labels.exported),
    ];
    for message in messages {
        let who = if message.is_user() {
            &labels.you
        } else {
            &labels.sage
        };
        let mut section = format!(
            "## {who}\n\n{}",
            body(message.content.trim(), &message.sources, 2)
        );
        if message.is_user() && !message.attachments.is_empty() {
            let names: Vec<String> = message
                .attachments
                .iter()
                .map(|f| escape(&f.file_name))
                .collect();
            section.push_str(&["\n\n*", &labels.attached, ": ", &names.join(", "), "*"].concat());
        }
        if !message.is_user() && !message.sources.is_empty() {
            section.push_str(
                &[
                    "\n\n**",
                    &labels.sources,
                    "**\n\n",
                    &source_list(&message.sources),
                ]
                .concat(),
            );
        }
        parts.push(section);
    }
    let mut out = parts.join("\n\n");
    out.push('\n');
    out
}

/// What "Export as JSON" saves: the conversation as data.
#[derive(Debug, Serialize)]
struct Exported<'a> {
    title: &'a str,
    #[serde(rename = "exported")]
    day: &'a str,
    messages: Vec<ExportedMessage<'a>>,
}

#[derive(Debug, Serialize)]
struct ExportedMessage<'a> {
    role: &'a str,
    content: &'a str,
    created_at: &'a str,
    sources: &'a [Source],
    /// Names only: the files themselves stay with Sage.
    attachments: Vec<&'a str>,
}

/// The active branch of the conversation as a JSON document: each message with its text as stored, its sources and the
/// names of its files. The ids that only mean something inside Sage are left out.
#[must_use]
pub fn json(title: &str, date: &str, messages: &[MessageNode]) -> String {
    let document = Exported {
        title: title.trim(),
        day: date,
        messages: messages
            .iter()
            .map(|m| ExportedMessage {
                role: &m.role,
                content: &m.content,
                created_at: &m.created_at,
                sources: &m.sources,
                attachments: m.attachments.iter().map(|f| f.file_name.as_str()).collect(),
            })
            .collect(),
    };
    let mut out = quench_serde::json::to_string_pretty(&document);
    out.push('\n');
    out
}

/// A file name for a conversation: its title without what a file system dislikes, and the date.
#[must_use]
pub fn file_name(title: &str, date: &str, extension: &str) -> String {
    let slug: String = title
        .trim()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .take(50)
        .collect();
    let slug = if slug.is_empty() {
        "sage-chat".to_string()
    } else {
        slug
    };
    format!("{slug}-{date}.{extension}")
}
