//! Who is right when the coder changes what a test expects?
//!
//! The coder owns the tests, so it can "fix" a failing assertion to
//! match its own wrong output. Before such a change is accepted, the planner judges it from the specification alone,
//! without seeing the code; when a real command is the specification, it first says which runs would decide the matter and
//! sees what the command really prints. Optionally the assertions a quick answer refuses get a second look with thinking
//! switched on before the refusal stands.

use crate::checks;
use crate::cli::Case;
use crate::llm::{Client, Message};
use crate::oracle;
use quench_core::error::Result;
use quench_serde::{Value, json};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

#[derive(Debug)]
pub struct Change<'a> {
    pub task: &'a str,
    /// The plan's examples for the step; they may be wrong themselves.
    pub behaviours: &'a [String],
    pub path: &'a str,
    pub removed: &'a [String],
    pub added: &'a [String],
    /// The whole test file after the change, for the inputs the assertions refer to.
    pub file: &'a str,
    /// The project's code as it was before this task (empty for a new project): never what the implementer wrote now.
    pub existing: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Verdict {
    /// Only when every new assertion was judged correct.
    pub accept: bool,
    /// `new`, or the first other answer: `old` or `neither` (a missing or unreadable answer counts as `neither`).
    pub verdict: String,
    pub reason: String,
}

const SYSTEM: &str = "You judge a change to the expected values of tests. The implementer's code failed these tests and the \
implementer then changed the tests, possibly just to match wrong output. You do not see the code. From the specification \
alone (and the real command's observed behaviour when it is given, which outranks everything), judge EACH numbered new \
assertion on its own: work out step by step what the correct expectation is for its inputs in the test, then give its \
verdict: `new` if that new assertion is correct (a change that only fixes types or how something is called, expecting the \
same behaviour, is also `new`), `old` if the assertion it replaces was correct, `neither` if both are wrong or the \
specification does not settle it. One correct assertion says nothing about the others. The plan's examples can be wrong, \
and so can comments in the test: trace the calls yourself. Code from before the task, when it is given, shows which items \
exist and how they behaved; where the specification asks for something else, the specification wins.";

const PROBE_SYSTEM: &str = "A test's expected values were changed and the real command will decide who is right. Give up to \
3 runs of that command (arguments without the command name, standard input, and any input files) that reproduce the inputs \
of the changed assertions.";

/// How much of the test file and of the earlier code a question shows.
const SHOWN: usize = 6000;

/// How a change is judged beyond the one quick ruling.
#[derive(Debug, Clone, Copy)]
pub struct Method {
    /// Judge the refused assertions a second time with thinking switched on.
    pub second_look: bool,
    /// Rulings per question; each assertion goes with the majority.
    pub votes: u32,
    /// Show the parts the assertions refer to rather than the beginning of each file.
    pub excerpts: bool,
}

impl Default for Method {
    fn default() -> Self {
        Self {
            second_look: false,
            votes: 1,
            excerpts: false,
        }
    }
}

/// The identifiers the assertions mention.
fn names(assertions: &[String]) -> BTreeSet<&str> {
    const COMMON: [&str; 16] = [
        "assert",
        "assert_eq",
        "assert_ne",
        "let",
        "expected",
        "want",
        "Some",
        "None",
        "Ok",
        "Err",
        "vec",
        "true",
        "false",
        "unwrap",
        "String",
        "from",
    ];
    assertions
        .iter()
        .flat_map(|a| a.split(|c: char| !(c.is_alphanumeric() || c == '_')))
        .filter(|w| {
            w.len() > 1 && !w.starts_with(|c: char| c.is_ascii_digit()) && !COMMON.contains(w)
        })
        .collect()
}

/// How much an item of source says about `wanted`: defining one of the names counts for far more than mentioning it.
fn bearing(item: &str, wanted: &BTreeSet<&str>) -> usize {
    let words: Vec<&str> = item
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .collect();
    let defined = words
        .windows(2)
        .filter(|w| {
            ["fn", "struct", "enum", "trait", "const", "type", "static"].contains(&w[0])
                && wanted.contains(w[1])
        })
        .count();
    let mentioned = wanted.iter().filter(|n| words.contains(n)).count();
    defined * 100 + mentioned
}

/// The pieces in their original order, the most relevant ones first in line for the room there is.
fn selection(pieces: &[(usize, String)], budget: usize) -> String {
    let mut order: Vec<usize> = (0..pieces.len()).filter(|&i| pieces[i].0 > 0).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(pieces[i].0));
    let mut chosen = vec![false; pieces.len()];
    let mut used = 0;
    for i in order {
        let size = pieces[i].1.len();
        if used + size <= budget {
            chosen[i] = true;
            used += size;
        }
    }
    let mut out = String::new();
    let mut gap = false;
    for (i, (_, text)) in pieces.iter().enumerate() {
        if chosen[i] {
            if gap {
                out.push_str("// ...\n");
            }
            out.push_str(text);
            out.push('\n');
            gap = false;
        } else {
            gap = true;
        }
    }
    out
}

/// The test functions that hold the assertions in question, with the file's imports and helpers.
#[must_use]
pub fn test_excerpt(file: &str, new: &[String], budget: usize) -> String {
    let pieces: Vec<(usize, String)> = checks::items(file)
        .into_iter()
        .map(|item| {
            let plain = checks::without_layout(&item);
            let weight = if new.iter().any(|a| plain.contains(a.as_str())) {
                1000
            } else if item.contains("#[test]") {
                0
            } else {
                // imports, constants and helpers
                500
            };
            (weight, item)
        })
        .collect();
    selection(&pieces, budget)
}

/// The items of the earlier code that the assertions refer to. A long `impl` or `mod` block is taken apart, so that one
/// method does not need the room of all of them.
#[must_use]
pub fn code_excerpt(code: &str, new: &[String], budget: usize) -> String {
    let wanted = names(new);
    let mut pieces: Vec<(usize, String)> = Vec::new();
    for item in checks::items(code) {
        match item.split_once('{') {
            Some((head, body))
                if item.len() > budget / 4 && ["impl", "mod "].iter().any(|k| head.contains(k)) =>
            {
                let inner = body.rsplit_once('}').map_or(body, |(b, _)| b);
                let head = head.trim().lines().last().unwrap_or("").to_string();
                for part in checks::items(inner) {
                    let weight = bearing(&part, &wanted);
                    pieces.push((weight, format!("{head} {{\n{part}\n}}")));
                }
            }
            _ => pieces.push((bearing(&item, &wanted), item)),
        }
    }
    selection(&pieces, budget)
}

/// The question about the assertions `new` of a change (all of them, or the batch being judged).
fn question(c: &Change<'_>, new: &[String], excerpts: bool) -> String {
    let head = |text: &str| text.chars().take(SHOWN).collect::<String>();
    let mut file = if excerpts && c.file.len() > SHOWN {
        test_excerpt(c.file, new, SHOWN)
    } else {
        String::new()
    };
    if file.trim().is_empty() {
        file = head(c.file);
    }
    let mut text = format!(
        "Specification:\n{}\n\nThe plan's examples:\n- {}\n\nTest file {}.\nOLD assertions:\n{}\nNEW assertions:\n{}\n\nThe test file now:\n```rust\n{file}\n```",
        c.task,
        c.behaviours.join("\n- "),
        c.path,
        c.removed.join("\n"),
        new.iter()
            .enumerate()
            .map(|(i, a)| format!("{}. {a}", i + 1))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    if !c.existing.is_empty() {
        let mut before = if excerpts && c.existing.len() > SHOWN {
            code_excerpt(c.existing, new, SHOWN)
        } else {
            String::new()
        };
        if before.trim().is_empty() {
            before = head(c.existing);
        }
        let _ = write!(text, "\n\nThe project's code before this task:\n{before}");
    }
    text
}

async fn observations(
    planner: &Client,
    c: &Change<'_>,
    reference: &Path,
    scratch: &Path,
) -> String {
    let schema = json!({
        "type": "object",
        "properties": { "runs": { "type": "array", "maxItems": 3, "items": {
            "type": "object",
            "properties": {
                "args": { "type": "array", "maxItems": 8, "items": { "type": "string", "maxLength": 80 } },
                "stdin": { "type": "string", "maxLength": 600 },
                "files": { "type": "array", "maxItems": 3, "items": { "type": "object",
                    "properties": { "name": { "type": "string", "maxLength": 40 }, "content": { "type": "string", "maxLength": 600 } },
                    "required": ["name", "content"], "additionalProperties": false } }
            },
            "required": ["args", "stdin", "files"],
            "additionalProperties": false
        } } },
        "required": ["runs"],
        "additionalProperties": false
    });
    let Ok(reply) = planner
        .with_thinking(false, Some(1500))
        .with_temperature(0.1)
        .chat(
            &[
                Message::system(PROBE_SYSTEM),
                Message::user(question(c, c.added, false)),
            ],
            Some(("runs", &schema)),
        )
        .await
    else {
        return String::new();
    };
    let v: Value = quench_serde::json::from_str(&reply.text).unwrap_or(Value::Null);
    let name = reference
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut out = String::new();
    for run in v["runs"].as_array().into_iter().flatten().take(3) {
        let text = |x: &Value| x.as_str().unwrap_or("").to_string();
        let case = Case {
            args: run["args"]
                .as_array()
                .into_iter()
                .flatten()
                .map(&text)
                .collect(),
            stdin: text(&run["stdin"]),
            stdout: None,
            stdout_contains: None,
            code: 0,
            stderr_contains: None,
            either_stream: false,
            files: run["files"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|f| (text(&f["name"]), text(&f["content"])))
                .collect(),
        };
        if let Some(seen) = oracle::observe(reference, scratch, &case).await {
            let stdout: String = String::from_utf8_lossy(&seen.stdout)
                .chars()
                .take(400)
                .collect();
            let _ = write!(
                out,
                "\n`{name} {:?}` with stdin {:?} and files {:?}: stdout {stdout:?}, stderr {:?}, exit {}",
                case.args,
                case.stdin,
                case.files,
                seen.stderr.trim(),
                seen.code
            );
        }
    }
    out
}

/// Judge one change. `reference` is the real command that is the specification, with a scratch directory to run it in.
pub async fn judge(
    planner: &Client,
    change: &Change<'_>,
    reference: Option<(&Path, &Path)>,
    method: Method,
) -> Result<Verdict> {
    let n = change.added.len();
    if n > LIMIT {
        return Ok(Verdict {
            accept: false,
            verdict: "neither".into(),
            reason: format!("{n} expectations changed at once; change at most {LIMIT} at a time"),
        });
    }
    if n == 0 {
        return Ok(combine(&Value::Null, change.added));
    }
    let mut observed = String::new();
    if let Some((command, scratch)) = reference {
        let seen = observations(planner, change, command, scratch).await;
        if !seen.is_empty() {
            observed = format!("\n\nObserved behaviour of the real command:{seen}");
        }
    }
    let mut verdict = None;
    for batch in change.added.chunks(BATCH) {
        let user = format!("{}{observed}", question(change, batch, method.excerpts));
        let reply = poll(planner, &user, batch.len(), method.votes).await?;
        let mut judged = combine(&reply, batch);
        if !judged.accept && method.second_look {
            let doubted = refused(&reply, batch);
            let user = format!("{}{observed}", question(change, &doubted, method.excerpts));
            // a second look that fails or says nothing readable leaves the first answer standing
            if let Ok(again) = ask(planner, &user, doubted.len(), true, 0.1).await
                && again["checks"].is_array()
            {
                judged = combine(&again, &doubted);
            }
        }
        let accept = judged.accept;
        verdict = Some(judged);
        if !accept {
            break;
        }
    }
    Ok(verdict.expect("there is at least one batch"))
}

/// The ruling on `n` numbered assertions: one judgement, or the majority of `votes` independent ones.
async fn poll(planner: &Client, user: &str, n: usize, votes: u32) -> Result<Value> {
    if votes <= 1 {
        return ask(planner, user, n, false, 0.1).await;
    }
    let mut replies = Vec::new();
    let mut failed = None;
    for cast in 1..=votes {
        // warmer than a single ruling: identical votes would say nothing
        match ask(planner, user, n, false, 0.6).await {
            Ok(reply) => replies.push(reply),
            Err(e) => failed = Some(e),
        }
        // stop as soon as the rest cannot change any outcome
        if cast < votes && settled(&replies, n, votes) {
            break;
        }
    }
    match failed {
        Some(e) if replies.is_empty() => Err(e),
        _ => Ok(majority(&replies, n, votes)),
    }
}

/// The checks the replies give assertion `i` (from 1).
fn rulings(replies: &[Value], i: u64) -> Vec<&Value> {
    replies
        .iter()
        .filter_map(|r| {
            r["checks"]
                .as_array()?
                .iter()
                .find(|c| c["assertion"].as_u64() == Some(i))
        })
        .collect()
}

/// Whether every assertion already has more than half of all votes on one side (`new` or not).
#[must_use]
pub fn settled(replies: &[Value], n: usize, votes: u32) -> bool {
    (1..=n as u64).all(|i| {
        let cast = rulings(replies, i);
        let new = cast.iter().filter(|c| c["verdict"] == "new").count();
        let half = votes as usize / 2;
        new > half || cast.len() - new > half
    })
}

/// One reply out of several: an assertion is `new` when more than half of all votes say so; otherwise it carries the
/// first objection.
#[must_use]
pub fn majority(replies: &[Value], n: usize, votes: u32) -> Value {
    let checks: Vec<Value> = (1..=n as u64)
        .filter_map(|i| {
            let cast = rulings(replies, i);
            let new = cast.iter().filter(|c| c["verdict"] == "new").count();
            let wins = new > votes as usize / 2;
            cast.into_iter()
                .find(|c| (c["verdict"] == "new") == wins)
                .cloned()
                // `new` votes that fall short, with nobody against: not enough to approve
                .or_else(|| {
                    (!wins && new > 0).then(|| {
                        json!({ "assertion": i, "verdict": "neither", "reason": "too few rulings approve it" })
                    })
                })
        })
        .collect();
    json!({ "checks": checks })
}

/// One judgement of `n` numbered assertions.
#[allow(clippy::cast_possible_truncation)]
async fn ask(
    planner: &Client,
    user: &str,
    n: usize,
    thinking: bool,
    temperature: f32,
) -> Result<Value> {
    // one verdict per new assertion (a single verdict for several let a wrong one pass beside a right one); `reason`
    // comes before it so the working-out happens first
    let schema = json!({
        "type": "object",
        "properties": { "checks": { "type": "array", "minItems": n, "maxItems": n, "items": {
            "type": "object",
            "properties": {
                "assertion": { "type": "integer", "minimum": 1, "maximum": BATCH },
                "reason": { "type": "string", "maxLength": 500 },
                "verdict": { "type": "string", "enum": ["new", "old", "neither"] }
            },
            "required": ["assertion", "reason", "verdict"],
            "additionalProperties": false
        } } },
        "required": ["checks"],
        "additionalProperties": false
    });
    let answer = 600 + 400 * n as u32;
    let limit = if thinking { answer + THOUGHT } else { answer };
    let reply = planner
        .with_thinking(thinking, Some(limit))
        .with_temperature(temperature)
        .chat(
            &[Message::system(SYSTEM), Message::user(user)],
            Some(("judgement", &schema)),
        )
        .await?;
    Ok(quench_serde::json::from_str(&reply.text).unwrap_or(Value::Null))
}

/// The most changed expectations judged in one request, and in one change.
const BATCH: usize = 10;
const LIMIT: usize = 40;
/// Output tokens the second look may spend on thinking, on top of its answer.
const THOUGHT: u32 = 6000;

/// The assertions of `added` that the reply does not approve.
#[must_use]
pub fn refused(reply: &Value, added: &[String]) -> Vec<String> {
    let checks = reply["checks"].as_array();
    added
        .iter()
        .enumerate()
        .filter(|(i, _)| {
            checks
                .into_iter()
                .flatten()
                .find(|c| c["assertion"].as_u64() == Some(*i as u64 + 1))
                .is_none_or(|c| c["verdict"] != "new")
        })
        .map(|(_, a)| a.clone())
        .collect()
}

/// Accept only when every new assertion has the verdict `new`; otherwise report the ones that do not.
#[must_use]
pub fn combine(reply: &Value, added: &[String]) -> Verdict {
    let checks: Vec<&Value> = reply["checks"].as_array().into_iter().flatten().collect();
    let mut wrong = Vec::new();
    let mut first = None;
    // removals without a replacement have nothing to approve
    for (i, assertion) in added.iter().enumerate() {
        let found = checks
            .iter()
            .find(|c| c["assertion"].as_u64() == Some(i as u64 + 1));
        let verdict = found
            .and_then(|c| c["verdict"].as_str())
            .unwrap_or("neither");
        if verdict != "new" {
            first.get_or_insert_with(|| verdict.to_string());
            let why = found
                .and_then(|c| c["reason"].as_str())
                .unwrap_or("not judged");
            wrong.push(format!("`{assertion}`: {why}"));
        }
    }
    let accept = !added.is_empty() && wrong.is_empty();
    Verdict {
        accept,
        verdict: first.unwrap_or_else(|| if accept { "new" } else { "neither" }.to_string()),
        reason: if added.is_empty() {
            "expectations were removed and nothing replaced them".to_string()
        } else {
            wrong.join("; ")
        },
    }
}
