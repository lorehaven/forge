//! Asking a set a question: find the passages that bear on it, have the model answer from them, and say which passages the
//! answer used.

use folio_core::prompts;
use folio_core::text::clip;
use folio_core::wire::{ChatAnswer, ChatForm, Citation};
use forge_docs::llm::Model;
use quench_serde::Value;

use crate::generate::excerpts_of;
use crate::store::retrieval;
use crate::store::sources::Chunk;

/// Passages given to the model.
const PASSAGES: usize = 6;
/// Turns of the conversation kept.
const HISTORY: usize = 6;

/// What the set says when nothing in it bears on the question.
pub const NOTHING: &str = "I cannot find anything about that in this set's documents.";

/// The question rewritten to stand alone, when there is a conversation before it; the question as it is otherwise, or when
/// the model cannot rewrite it.
async fn standalone(model: &dyn Model, form: &ChatForm) -> String {
    if form.history.is_empty() {
        return form.question.clone();
    }
    let history: Vec<(String, String)> = form
        .history
        .iter()
        .rev()
        .take(HISTORY)
        .rev()
        .map(|t| (t.role.clone(), clip(&t.text, 400)))
        .collect();
    let user = prompts::standalone(&history, &form.question);
    let raw = model
        .json(
            prompts::SYSTEM,
            &user,
            "standalone",
            prompts::standalone_schema(),
            200,
        )
        .await
        .ok();
    raw.and_then(|r| {
        let v = quench_serde::json::parse(folio_core::text::json_object(&r)?).ok()?;
        let q = v
            .get("question")
            .and_then(Value::as_str)?
            .trim()
            .to_string();
        (!q.is_empty()).then_some(q)
    })
    .unwrap_or_else(|| form.question.clone())
}

/// The passages that bear on `question`: nearest by meaning, then topped up by words.
async fn passages(model: &dyn Model, set_id: &str, question: &str) -> Result<Vec<Chunk>, String> {
    let vector = model
        .embed(vec![question.to_string()])
        .await
        .ok()
        .and_then(|mut v| v.pop());
    let mut found: Vec<Chunk> = match vector {
        Some(v) => retrieval::nearest(set_id, &v, PASSAGES as u32)
            .await
            .map_err(|e| e.to_string())?,
        None => Vec::new(),
    };
    if found.len() < PASSAGES / 2 {
        for c in retrieval::by_words(set_id, question, PASSAGES)
            .await
            .map_err(|e| e.to_string())?
        {
            if found.len() < PASSAGES && !found.iter().any(|f| f.id == c.id) {
                found.push(c);
            }
        }
    }
    Ok(found)
}

/// The numbers cited in an answer, as `[3]` or `[1][2]`, in order, once each.
#[must_use]
pub fn cited(answer: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut rest = answer;
    while let Some(at) = rest.find('[') {
        rest = &rest[at + 1..];
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if !digits.is_empty()
            && rest[digits.len()..].starts_with(']')
            && let Ok(n) = digits.parse::<usize>()
            && !out.contains(&n)
        {
            out.push(n);
        }
    }
    out
}

/// Answers `form.question` from the documents of the set.
///
/// # Errors
/// When the model cannot be reached.
pub async fn answer(
    model: &dyn Model,
    set_id: &str,
    form: &ChatForm,
) -> Result<ChatAnswer, String> {
    let question = form.question.trim();
    if question.is_empty() {
        return Err("Ask a question.".to_string());
    }
    let alone = standalone(model, form).await;
    let found = passages(model, set_id, &alone).await?;
    if found.is_empty() {
        return Ok(ChatAnswer {
            answer: NOTHING.to_string(),
            citations: Vec::new(),
        });
    }
    let excerpts = excerpts_of(&found);
    let mut turns: Vec<(String, String)> = form
        .history
        .iter()
        .rev()
        .take(HISTORY)
        .rev()
        .map(|t| {
            (
                if t.role == "assistant" {
                    "assistant"
                } else {
                    "user"
                }
                .to_string(),
                clip(&t.text, 1200),
            )
        })
        .collect();
    turns.push(("user".to_string(), prompts::chat_turn(&excerpts, question)));
    let text = model.chat(prompts::CHAT_SYSTEM, &turns, 900).await?;
    let mut numbers: Vec<usize> = cited(&text)
        .into_iter()
        .filter(|n| *n >= 1 && *n <= found.len())
        .collect();
    if numbers.is_empty() {
        numbers = (1..=found.len().min(3)).collect();
    }
    let citations = numbers
        .into_iter()
        .map(|n| {
            let c = &found[n - 1];
            Citation {
                n: u32::try_from(n).unwrap_or(0),
                source: c.source.clone(),
                locator: c.locator.clone(),
                text: clip(&c.content, 320),
                source_id: c.source_id.clone(),
            }
        })
        .collect();
    Ok(ChatAnswer {
        answer: text,
        citations,
    })
}
