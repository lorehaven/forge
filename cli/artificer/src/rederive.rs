//! A second working-out of the expected values of freshly written tests, by someone who has not seen the first.
//!
//! The expected side of every `assert_eq!` that is a literal is replaced with a placeholder, and the planner is asked,
//! from the task alone, what belongs there. Where the two answers agree nothing happens. Where they differ, a third
//! question with thinking on decides between them (without saying which came first), and only a decision for the second
//! answer changes the file. The caller checks that the changed file still compiles as well as before.

use crate::checks;
use crate::llm::{Client, Message};
use quench_core::error::Result;
use quench_serde::{Value, json};
use std::ops::Range;

/// The most expectations of one file that are worked out again.
const MOST: usize = 16;

/// One literal expectation in a source file: the bytes of the expected expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub at: Range<usize>,
    pub value: String,
}

/// Does this expression only spell out a value (a literal, possibly wrapped in `Some`, `Ok`, `vec!`, a tuple ...), as
/// opposed to computing one by calling the code under test?
fn literal(expression: &str) -> bool {
    const WRAPPERS: [&str; 12] = [
        "Some",
        "None",
        "Ok",
        "Err",
        "vec",
        "String",
        "from",
        "to_string",
        "to_owned",
        "into",
        "true",
        "false",
    ];
    let plain = checks::without_strings(expression);
    let mut words = plain
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty() && !w.starts_with(|c: char| c.is_ascii_digit()));
    !plain.trim().is_empty() && words.all(|w| WRAPPERS.contains(&w))
}

/// The literal expectations of the `assert_eq!` calls of a test file, in order.
#[must_use]
pub fn slots(source: &str) -> Vec<Slot> {
    checks::assert_eq_arguments(source)
        .into_iter()
        .filter_map(|(left, right)| {
            // the expected value is usually written second; take whichever side is spelled out
            [right, left]
                .into_iter()
                .find(|r| literal(&source[r.clone()]))
                .map(|at| Slot {
                    value: source[at.clone()].to_string(),
                    at,
                })
        })
        .take(MOST)
        .collect()
}

/// The file with every slot replaced by `ANSWER_<n>`, without comments (they may give the answer away).
#[must_use]
pub fn masked(source: &str, slots: &[Slot]) -> String {
    let mut out = source.to_string();
    for (n, slot) in slots.iter().enumerate().rev() {
        out.replace_range(slot.at.clone(), &format!("ANSWER_{}", n + 1));
    }
    checks::without_comments(&out)
}

/// Two spellings of a value, reduced to what they mean as far as that can be told from the text.
fn normal(value: &str) -> String {
    let mut text = checks::without_layout(value);
    for noise in [".to_string()", ".to_owned()", ".into()"] {
        text = text.replace(noise, "");
    }
    while let Some(at) = text.find("String::from(") {
        // `String::from("a")` -> `"a"`: drop the call and its closing parenthesis
        let open = at + "String::from(".len();
        let Some(close) = checks::closing(&text, open - 1) else {
            break;
        };
        let inner = text[open..close].to_string();
        text.replace_range(at..=close, &inner);
    }
    text.replace(",]", "]").replace(",)", ")")
}

#[must_use]
pub fn same(a: &str, b: &str) -> bool {
    let (a, b) = (normal(a), normal(b));
    if a == b {
        return true;
    }
    let number = |s: &str| {
        s.trim_end_matches("f64")
            .trim_end_matches("f32")
            .replace('_', "")
            .parse::<f64>()
            .ok()
    };
    matches!((number(&a), number(&b)), (Some(x), Some(y)) if (x - y).abs() <= 1e-9 * x.abs().max(1.0))
}

const DERIVE: &str = "You work out expected values for tests. In the test file below, expected values have been replaced \
by placeholders ANSWER_1, ANSWER_2 and so on. For EACH placeholder, derive from the specification alone what the correct \
value is: work through the test's inputs step by step, then give the value as the Rust expression that belongs in that \
place (the same type the surrounding code needs, for example `Some(3)` or `vec![\"a\".to_string()]`).";

const DECIDE: &str = "Two people worked out the expected value of one assertion and disagree. From the specification \
alone, work through the inputs step by step and decide which value is correct.";

/// The values the planner derives for the placeholders, `None` where it gave none.
#[allow(clippy::cast_possible_truncation)]
async fn derive(planner: &Client, task: &str, file: &str, n: usize) -> Result<Vec<Option<String>>> {
    let schema = json!({
        "type": "object",
        "properties": { "answers": { "type": "array", "minItems": n, "maxItems": n, "items": {
            "type": "object",
            "properties": {
                "placeholder": { "type": "integer", "minimum": 1, "maximum": MOST },
                "working": { "type": "string", "maxLength": 400 },
                "value": { "type": "string", "maxLength": 400 }
            },
            "required": ["placeholder", "working", "value"],
            "additionalProperties": false
        } } },
        "required": ["answers"],
        "additionalProperties": false
    });
    let reply = planner
        .with_thinking(false, Some(600 + 350 * n as u32))
        .with_temperature(0.2)
        .chat(
            &[
                Message::system(DERIVE),
                Message::user(format!(
                    "Specification:\n{task}\n\nTest file:\n```rust\n{file}\n```"
                )),
            ],
            Some(("answers", &schema)),
        )
        .await?;
    let v: Value = quench_serde::json::from_str(&reply.text).unwrap_or(Value::Null);
    Ok((1..=n as u64)
        .map(|i| {
            v["answers"]
                .as_array()?
                .iter()
                .find(|a| a["placeholder"].as_u64() == Some(i))?["value"]
                .as_str()
                .map(|s| s.trim().trim_matches('`').to_string())
                .filter(|s| !s.is_empty())
        })
        .collect())
}

/// Whether the second value is the right one.
async fn second_wins(
    planner: &Client,
    task: &str,
    file: &str,
    n: usize,
    first: &str,
    second: &str,
) -> Result<bool> {
    // which of the two is shown first alternates, so that position says nothing
    let swapped = n.is_multiple_of(2);
    let (a, b) = if swapped {
        (second, first)
    } else {
        (first, second)
    };
    let schema = json!({
        "type": "object",
        "properties": {
            "working": { "type": "string", "maxLength": 900 },
            "correct": { "type": "string", "enum": ["A", "B", "neither"] }
        },
        "required": ["working", "correct"],
        "additionalProperties": false
    });
    let reply = planner
        .with_thinking(true, Some(7000))
        .with_temperature(0.2)
        .chat(
            &[
                Message::system(DECIDE),
                Message::user(format!(
                    "Specification:\n{task}\n\nTest file:\n```rust\n{file}\n```\n\nWhat belongs at ANSWER_{n}?\nA: {a}\nB: {b}"
                )),
            ],
            Some(("decision", &schema)),
        )
        .await?;
    let v: Value = quench_serde::json::from_str(&reply.text).unwrap_or(Value::Null);
    let wanted = if swapped { "A" } else { "B" };
    Ok(v["correct"] == wanted)
}

/// What a second look at a test file found.
#[derive(Debug, Default)]
pub struct Outcome {
    pub checked: usize,
    pub differed: usize,
    /// `(old, new)` for every expectation the decision changed.
    pub changed: Vec<(String, String)>,
    /// The file with those changes; `None` when there are none.
    pub file: Option<String>,
}

pub async fn review(planner: &Client, task: &str, source: &str) -> Result<Outcome> {
    let slots = slots(source);
    let mut outcome = Outcome {
        checked: slots.len(),
        ..Outcome::default()
    };
    if slots.is_empty() {
        return Ok(outcome);
    }
    let file = masked(source, &slots);
    let answers = derive(planner, task, &file, slots.len()).await?;
    let mut replacements = Vec::new();
    for (i, (slot, answer)) in slots.iter().zip(answers).enumerate() {
        let Some(answer) = answer else { continue };
        if same(&slot.value, &answer) {
            continue;
        }
        outcome.differed += 1;
        if second_wins(planner, task, &file, i + 1, &slot.value, &answer).await? {
            outcome.changed.push((slot.value.clone(), answer.clone()));
            replacements.push((slot.at.clone(), answer));
        }
    }
    if !replacements.is_empty() {
        let mut changed = source.to_string();
        for (at, value) in replacements.into_iter().rev() {
            changed.replace_range(at, &value);
        }
        outcome.file = Some(changed);
    }
    Ok(outcome)
}
