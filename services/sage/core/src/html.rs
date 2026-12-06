//! A conversation as a plain, script-free HTML page: what a share link shows.
//!
//! Every piece of text goes through [`escape`], links are only the http(s) and mailto ones the markdown reader lets through, and
//! the page has no script, so what a model (or a page it quoted) wrote can never run in the visitor's browser.

#![allow(clippy::format_push_string)]

use crate::markdown::{Block, Inline, parse};
use crate::model::SharedChat;

/// Text made safe for an HTML text node or a quoted attribute.
#[must_use]
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn inlines(runs: &[Inline], out: &mut String) {
    for run in runs {
        match run {
            Inline::Text(t) => out.push_str(&escape(t)),
            Inline::Code(c) => {
                out.push_str("<code>");
                out.push_str(&escape(c));
                out.push_str("</code>");
            }
            Inline::Strong(inner) => {
                out.push_str("<strong>");
                inlines(inner, out);
                out.push_str("</strong>");
            }
            Inline::Em(inner) => {
                out.push_str("<em>");
                inlines(inner, out);
                out.push_str("</em>");
            }
            Inline::Cite(numbers) => {
                let list: Vec<String> = numbers.iter().map(u32::to_string).collect();
                out.push_str(&format!("[{}]", list.join(", ")));
            }
            Inline::Link { href, text } => {
                out.push_str(&format!(
                    "<a href=\"{}\" rel=\"noopener noreferrer nofollow\" target=\"_blank\">",
                    escape(href)
                ));
                inlines(text, out);
                out.push_str("</a>");
            }
        }
    }
}

/// The blocks of one message as HTML.
#[must_use]
pub fn blocks_html(blocks: &[Block]) -> String {
    let mut out = String::new();
    for block in blocks {
        match block {
            Block::Paragraph(runs) => {
                out.push_str("<p>");
                inlines(runs, &mut out);
                out.push_str("</p>");
            }
            Block::Heading(level, runs) => {
                let tag = format!("h{}", (*level).clamp(1, 6));
                out.push_str(&format!("<{tag}>"));
                inlines(runs, &mut out);
                out.push_str(&format!("</{tag}>"));
            }
            Block::List { ordered, items } => {
                let tag = if *ordered { "ol" } else { "ul" };
                out.push_str(&format!("<{tag}>"));
                for item in items {
                    out.push_str("<li>");
                    inlines(item, &mut out);
                    out.push_str("</li>");
                }
                out.push_str(&format!("</{tag}>"));
            }
            Block::Table { head, rows } => {
                out.push_str("<table><thead><tr>");
                for cell in head {
                    out.push_str("<th>");
                    inlines(cell, &mut out);
                    out.push_str("</th>");
                }
                out.push_str("</tr></thead><tbody>");
                for row in rows {
                    out.push_str("<tr>");
                    for cell in row {
                        out.push_str("<td>");
                        inlines(cell, &mut out);
                        out.push_str("</td>");
                    }
                    out.push_str("</tr>");
                }
                out.push_str("</tbody></table>");
            }
            Block::Rule => out.push_str("<hr>"),
            Block::Code { lang, code } => {
                out.push_str(&format!(
                    "<figure><figcaption>{}</figcaption><pre><code>{}</code></pre></figure>",
                    escape(lang),
                    escape(code)
                ));
            }
            Block::Tool {
                name,
                error,
                paragraphs,
            } => {
                out.push_str(&format!(
                    "<details class=\"tool{}\"><summary>{}</summary>",
                    if *error { " failed" } else { "" },
                    escape(name)
                ));
                for p in paragraphs {
                    out.push_str(&format!("<p>{}</p>", escape(p)));
                }
                out.push_str("</details>");
            }
        }
    }
    out
}

const STYLE: &str = "\
:root{color-scheme:light dark;--bg:#fff;--fg:#1f2430;--muted:#6b7280;--line:#e5e7eb;--user:#eef2ff;--code:#f3f4f6;--link:#4f46e5}\
@media(prefers-color-scheme:dark){:root{--bg:#14161c;--fg:#e6e8ee;--muted:#9aa1b2;--line:#2a2e39;--user:#232744;--code:#1d2029;--link:#a5b4fc}}\
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--fg);font:16px/1.6 system-ui,-apple-system,'Segoe UI',sans-serif}\
main{max-width:46rem;margin:0 auto;padding:2rem 1.25rem 4rem}\
header{border-bottom:1px solid var(--line);margin-bottom:1.5rem;padding-bottom:1rem}h1{font-size:1.4rem;margin:0 0 .25rem}\
.meta{color:var(--muted);font-size:.85rem}\
.msg{margin:1.25rem 0}.who{font-size:.75rem;text-transform:uppercase;letter-spacing:.06em;color:var(--muted);margin-bottom:.25rem}\
.user .body{background:var(--user);border-radius:.9rem;padding:.2rem 1rem;display:inline-block;max-width:100%}\
a{color:var(--link)}code{background:var(--code);border-radius:.3rem;padding:.1rem .3rem;font-size:.9em}\
figure{margin:1rem 0}figcaption{font-size:.75rem;color:var(--muted)}pre{background:var(--code);border-radius:.6rem;padding:.8rem 1rem;overflow:auto;margin:.2rem 0}pre code{background:none;padding:0}\
table{border-collapse:collapse;margin:1rem 0}th,td{border:1px solid var(--line);padding:.35rem .7rem;text-align:left}\
.tool{border:1px solid var(--line);border-radius:.6rem;padding:.4rem .8rem;margin:.8rem 0;color:var(--muted)}.tool.failed{border-color:#dc2626}\
footer{margin-top:3rem;color:var(--muted);font-size:.8rem;border-top:1px solid var(--line);padding-top:1rem}";

/// The page of a shared conversation. `labels` are (the person, Sage, the footer's text, "shared on").
#[must_use]
pub fn page(chat: &SharedChat, labels: [&str; 4]) -> String {
    let [you, sage, footer, shared_on] = labels;
    let mut body = String::new();
    for message in &chat.messages {
        let user = message.role == "user";
        body.push_str(&format!(
            "<section class=\"msg {}\"><div class=\"who\">{}</div><div class=\"body\">{}</div></section>",
            if user { "user" } else { "assistant" },
            escape(if user { you } else { sage }),
            blocks_html(&parse(&message.content))
        ));
    }
    let title = escape(&chat.title);
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <meta name=\"robots\" content=\"noindex,nofollow\"><meta name=\"referrer\" content=\"no-referrer\">\
         <title>{title}</title><style>{STYLE}</style></head><body><main>\
         <header><h1>{title}</h1><div class=\"meta\">{} {}</div></header>{body}<footer>{}</footer></main></body></html>",
        escape(shared_on),
        escape(chat.shared_at.get(..10).unwrap_or(&chat.shared_at)),
        escape(footer)
    )
}
