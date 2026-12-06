//! Conversation titles: a short one the model writes after the first exchange, and the cleaning of what it wrote.

use crate::clients::switchboard::VllmInstance;
use crate::clients::vllm::{ChatMessage, VllmClient};
use std::time::Duration;

/// The longest title kept, in characters.
pub const MAX_TITLE_CHARS: usize = 60;

const TITLE_PROMPT: &str = "You write the title of a chat. You get the first message of the user and the start of the \
answer. Reply with a short title (2 to 6 words) that says what the chat is about. Write it in the language of the user's \
message. No quotes, no final full stop, no prefix such as \"Title:\". Do not answer the message.";

fn schema() -> quench_serde::Value {
    quench_serde::json!({
        "type": "object",
        "properties": { "title": { "type": "string" } },
        "required": ["title"],
        "additionalProperties": false
    })
}

/// A model's title made fit for the sidebar: one line, no quotes or prefix, no final full stop, within
/// [`MAX_TITLE_CHARS`]. `None` when nothing is left.
#[must_use]
pub fn clean_title(raw: &str) -> Option<String> {
    let line = raw.lines().map(str::trim).find(|l| !l.is_empty())?;
    let mut title = line.to_string();
    for prefix in ["title:", "Title:", "Tytuł:", "Titel:", "Título:", "Titre:"] {
        if let Some(rest) = title.strip_prefix(prefix) {
            title = rest.trim().to_string();
        }
    }
    let quotes = [
        '"', '\'', '`', '\u{201c}', '\u{201d}', '\u{201e}', '\u{ab}', '\u{bb}', '*', '#',
    ];
    let end = ['.', '!', ':', ',', ';'];
    let title = title
        .trim_start_matches(|c: char| quotes.contains(&c) || c.is_whitespace())
        .trim_end_matches(|c: char| quotes.contains(&c) || end.contains(&c) || c.is_whitespace());
    if title.is_empty() {
        return None;
    }
    let mut out: String = title.chars().take(MAX_TITLE_CHARS).collect();
    if title.chars().count() > MAX_TITLE_CHARS {
        out = out.trim_end().to_string();
        out.push_str("...");
    }
    Some(out)
}

/// Asks the model for a title; `None` when it does not answer in time or says nothing usable.
pub async fn generate(
    vllm: &VllmClient,
    instance: &VllmInstance,
    question: &str,
    answer: &str,
) -> Option<String> {
    let clip = |text: &str, n: usize| text.chars().take(n).collect::<String>();
    let messages = vec![
        ChatMessage {
            role: "system".to_string(),
            content: TITLE_PROMPT.to_string(),
            tool_calls: None,
            images: None,
        },
        ChatMessage {
            role: "user".to_string(),
            content: format!(
                "User message:\n{}\n\nStart of the answer:\n{}",
                clip(question, 600),
                clip(answer, 400)
            ),
            tool_calls: None,
            images: None,
        },
    ];
    let raw = tokio::time::timeout(
        Duration::from_secs(20),
        vllm.chat_json(
            &instance.host,
            instance.port,
            &instance.model,
            messages,
            "chat_title",
            schema(),
            40,
        ),
    )
    .await
    .ok()?
    .ok()?;
    let value: quench_serde::Value = quench_serde::json::from_str(raw.trim()).ok()?;
    clean_title(value.get("title")?.as_str()?)
}
