//! What a model is asked, and the JSON it must answer with. Every prompt shows the source as numbered excerpts and asks
//! for each item to name the excerpt it comes from (`ref`); `content` checks that. Prompts are plain text, built here so
//! the tests can read them.

use std::fmt::Write as _;

use quench_serde::{Value, json};

use crate::content::{Excerpt, MindNode, outline};

/// The words every task starts from.
pub const SYSTEM: &str = "You make study materials from a person's own documents. Use only what the excerpts say: \
never add facts from elsewhere, and never invent. Write in the language of the excerpts: if they are Polish, write Polish, \
if German, German; never translate them into English. Be exact and brief. Everything you write is read \
by a student who does not see the excerpts: never mention \"the excerpts\" or an excerpt number in a question, card, answer or \
explanation (only `ref` carries a number). Answer with one JSON object and nothing else.";

/// A window of the source the model reads at once, in characters. A source longer than this is read in several windows.
pub const WINDOW_CHARS: usize = 7000;

/// Excerpts as the prompt shows them: `[1] (p. 3) text`.
#[must_use]
pub fn numbered(excerpts: &[Excerpt]) -> String {
    let mut out = String::new();
    for (i, e) in excerpts.iter().enumerate() {
        let _ = write!(out, "[{}]", i + 1);
        if !e.locator.is_empty() {
            let _ = write!(out, " ({})", e.locator);
        }
        out.push(' ');
        out.push_str(e.text.trim());
        out.push_str("\n\n");
    }
    out
}

/// At most `max` of `len` positions, evenly spread over the whole and in order. All of them when there are no more than
/// `max`. `shift` slides the whole pattern within one step, so a second try reads other parts of a book than the first.
#[must_use]
pub fn spread(len: usize, max: usize, shift: usize) -> Vec<usize> {
    let max = max.max(1);
    if len <= max {
        return (0..len).collect();
    }
    let step = len / max;
    let shift = shift % step.max(1);
    (0..max)
        .map(|i| (i * len / max + shift).min(len - 1))
        .collect()
}

/// Which excerpts go in which window: consecutive ones, up to `max_chars` of text in each, none empty.
#[must_use]
pub fn windows(sizes: &[usize], max_chars: usize) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let (mut start, mut used) = (0, 0);
    for (i, size) in sizes.iter().enumerate() {
        if i > start && used + size > max_chars {
            out.push(start..i);
            start = i;
            used = 0;
        }
        used += size;
    }
    if start < sizes.len() {
        out.push(start..sizes.len());
    }
    out
}

/// How many items to ask one window for: its share of `total`, at least 2, so a long source is covered evenly.
#[must_use]
pub fn share(total: usize, windows: usize) -> usize {
    total.div_ceil(windows.max(1)).max(2)
}

fn ask(task: &str, excerpts: &[Excerpt], shape: &str) -> (String, String) {
    (
        SYSTEM.to_string(),
        format!(
            "Excerpts:\n\n{}\n{task}\n\nWrite every text in the language of the excerpts, not in English unless they are English.\n\nAnswer as JSON: {shape}",
            numbered(excerpts)
        ),
    )
}

// ---------------------------------------------------------------------------------------------
// Cards, terms, questions: from one window, in parts that merge
// ---------------------------------------------------------------------------------------------

#[must_use]
pub fn flashcards(excerpts: &[Excerpt], count: usize) -> (String, String) {
    ask(
        &format!(
            "Write {count} flashcards that teach the most important facts and ideas in the excerpts. Each front is one \
             clear question or prompt, each back a short exact answer (one to three sentences) that the excerpt states. \
             No card may repeat another. `ref` is the number of the excerpt the answer comes from."
        ),
        excerpts,
        r#"{"cards":[{"front":"...","back":"...","ref":1}]}"#,
    )
}

#[must_use]
pub fn terms(excerpts: &[Excerpt], count: usize) -> (String, String) {
    ask(
        &format!(
            "List up to {count} key terms of the excerpts, each with a definition the excerpts give, in one or two \
             sentences. `ref` is the number of the excerpt that defines it."
        ),
        excerpts,
        r#"{"terms":[{"term":"...","definition":"...","ref":1}]}"#,
    )
}

#[must_use]
pub fn questions(excerpts: &[Excerpt], count: usize) -> (String, String) {
    ask(
        &format!(
            "Write {count} quiz questions that test understanding of the excerpts. Mix the kinds: mostly `choice` \
             (3 or 4 choices, exactly one right, wrong ones plausible; `answer` is the 0-based index of the right \
             choice), some `true_false` (`answer` is true or false), and a few `short` (`answer` is a model answer of \
             one or two sentences). Every question must be answerable from the excerpts alone. `explanation` says in \
             one sentence why the answer is right. `topic` is two or three words naming what the question is about. \
             `ref` is the number of the excerpt the answer comes from."
        ),
        excerpts,
        r#"{"questions":[{"kind":"choice","question":"...","choices":["...","...","..."],"answer":0,"explanation":"...","topic":"...","ref":1}]}"#,
    )
}

/// Questions for one exam: the quiz prompt, with the way an exam differs. `focus` names topics the person did badly in.
#[must_use]
pub fn exam_questions(excerpts: &[Excerpt], count: usize, focus: &[String]) -> (String, String) {
    let (system, mut user) = questions(excerpts, count);
    user.push_str(
        "\n\nThese questions are for an exam, written fresh for this attempt. Spread them over different parts of the \
         excerpts, and ask about understanding more than about wording.",
    );
    if !focus.is_empty() {
        let _ = write!(
            user,
            " Where the excerpts allow, ask more about these topics: {}.",
            focus.join(", ")
        );
    }
    (system, user)
}

/// How many of each a window of a long document is asked for in one go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kit {
    pub points: usize,
    pub cards: usize,
    pub terms: usize,
    pub questions: usize,
}

/// Everything a long document needs from one window, in one prompt: the points the summary, notes and map are written from,
/// flashcards, terms and quiz questions. The excerpts are read once instead of four times, which is most of what a book costs.
#[must_use]
pub fn kit(excerpts: &[Excerpt], n: Kit) -> (String, String) {
    ask(
        &format!(
            "Do four things with the excerpts.\n\
             1. `points`: condense them to at most {} short, self-contained statements that keep names, numbers and \
             definitions.\n\
             2. `cards`: write {} flashcards that teach the most important facts and ideas. Each front is one clear \
             question or prompt, each back a short exact answer (one to three sentences) that the excerpt states. No card \
             may repeat another.\n\
             3. `terms`: list up to {} key terms, each with a definition the excerpts give, in one or two sentences.\n\
             4. `questions`: write {} quiz questions that test understanding: mostly `choice` (3 or 4 choices, exactly one \
             right, wrong ones plausible; `answer` is the 0-based index of the right choice), some `true_false` (`answer` is \
             true or false), and a few `short` (`answer` is a model answer of one or two sentences). `explanation` says in \
             one sentence why the answer is right. `topic` is two or three words.\n\
             Every card, term and question must be answerable from the excerpts alone, and its `ref` is the number of the \
             excerpt it comes from.",
            n.points, n.cards, n.terms, n.questions
        ),
        excerpts,
        r#"{"points":["..."],"cards":[{"front":"...","back":"...","ref":1}],"terms":[{"term":"...","definition":"...","ref":1}],"questions":[{"kind":"choice","question":"...","choices":["...","...","..."],"answer":0,"explanation":"...","topic":"...","ref":1}]}"#,
    )
}

#[must_use]
pub fn kit_schema() -> Value {
    let part = |schema: Value, key: &str| {
        schema
            .get("properties")
            .and_then(|p| p.get(key))
            .cloned()
            .unwrap_or(Value::Null)
    };
    obj(
        &json!({
            "points": array(&string()),
            "cards": part(flashcards_schema(), "cards"),
            "terms": part(terms_schema(), "terms"),
            "questions": part(questions_schema(), "questions"),
        }),
        &["points", "cards", "terms", "questions"],
    )
}

// ---------------------------------------------------------------------------------------------
// Summary, notes, map: written from the whole source, so a long one is condensed first
// ---------------------------------------------------------------------------------------------

/// A window condensed to the points a later step writes from; plain bullets.
#[must_use]
pub fn condense(excerpts: &[Excerpt]) -> (String, String) {
    ask(
        "Condense the excerpts to their essential points: at most 12 short, self-contained statements that keep names, \
         numbers and definitions.",
        excerpts,
        r#"{"points":["...","..."]}"#,
    )
}

/// What the writing steps read: the window points of a long source, or the excerpts of a short one.
fn material(excerpts: &[Excerpt], points: &[String]) -> String {
    if points.is_empty() {
        format!("Excerpts:\n\n{}", numbered(excerpts))
    } else {
        let list = points.iter().fold(String::new(), |mut acc, p| {
            let _ = writeln!(acc, "- {p}");
            acc
        });
        format!("Points of the document, in order:\n\n{list}")
    }
}

#[must_use]
pub fn summary(excerpts: &[Excerpt], points: &[String]) -> (String, String) {
    (
        SYSTEM.to_string(),
        format!(
            "{}\nWrite a summary: an overview of three to five sentences, then up to ten key points, each one \
             sentence.\n\nWrite every text in the language of the excerpts, not in English unless they are English.\n\nAnswer as JSON: {{\"overview\":\"...\",\"points\":[\"...\"]}}",
            material(excerpts, points)
        ),
    )
}

#[must_use]
pub fn notes(excerpts: &[Excerpt], points: &[String]) -> (String, String) {
    (
        SYSTEM.to_string(),
        format!(
            "{}\nWrite structured study notes: four to eight sections in the order of the document, each with a short \
             heading and three to seven points that keep names, numbers and definitions.\n\nWrite every text in the language of the excerpts, not in English unless they are English.\n\nAnswer as JSON: \
             {{\"sections\":[{{\"heading\":\"...\",\"points\":[\"...\"]}}]}}",
            material(excerpts, points)
        ),
    )
}

#[must_use]
pub fn mindmap(title: &str, excerpts: &[Excerpt], points: &[String]) -> (String, String) {
    (
        SYSTEM.to_string(),
        format!(
            "{}\nMake a mind map of the document titled \"{title}\": the main branches (four to seven), each with two to \
             four sub-branches, and where it helps, leaves under them. Labels are short: a few words, not sentences.\n\n\
             Answer as JSON: {{\"title\":\"...\",\"children\":[{{\"label\":\"...\",\"children\":[{{\"label\":\"...\"}}]}}]}}",
            material(excerpts, points)
        ),
    )
}

/// The repair step after an answer did not parse: the same task, with what was wrong said.
#[must_use]
pub fn repair(system: &str, user: &str, problem: &str) -> (String, String) {
    (
        system.to_string(),
        format!(
            "{user}\n\nYour previous answer was rejected: {problem}. Answer again with exactly the JSON shape asked for."
        ),
    )
}

// ---------------------------------------------------------------------------------------------
// Chat
// ---------------------------------------------------------------------------------------------

/// The system message of a chat about a set.
pub const CHAT_SYSTEM: &str = "You answer questions about the person's documents using only the numbered excerpts you \
are given. Cite the excerpts you used as [1], [2] after the sentence they support. If the excerpts do not answer the \
question, say so plainly instead of guessing. Be brief. Answer in the language of the question.";

/// The user message of a chat turn: the excerpts retrieved for the question, then the question.
#[must_use]
pub fn chat_turn(excerpts: &[Excerpt], question: &str) -> String {
    format!("Excerpts:\n\n{}\nQuestion: {question}", numbered(excerpts))
}

/// The user message that asks for a question to be rewritten so that it stands alone, from the conversation before it.
#[must_use]
pub fn standalone(history: &[(String, String)], question: &str) -> String {
    let mut out = String::from("Conversation so far:\n");
    for (who, text) in history {
        let _ = writeln!(out, "{who}: {text}");
    }
    let _ = write!(
        out,
        "\nRewrite the last question so that it can be understood alone, keeping its language and meaning. Answer as \
         JSON: {{\"question\":\"...\"}}.\nLast question: {question}"
    );
    out
}

/// A mind map as the text a chat or a planner can quote.
#[must_use]
pub fn map_text(root: &MindNode) -> String {
    outline(root)
}

// ---------------------------------------------------------------------------------------------
// Schemas for guided decoding
// ---------------------------------------------------------------------------------------------

fn obj(props: &Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

fn array(items: &Value) -> Value {
    json!({ "type": "array", "items": items })
}

fn string() -> Value {
    json!({ "type": "string" })
}

fn integer() -> Value {
    json!({ "type": "integer" })
}

#[must_use]
pub fn flashcards_schema() -> Value {
    obj(
        &json!({ "cards": array(&obj(&json!({ "front": string(), "back": string(), "ref": integer() }), &["front", "back", "ref"])) }),
        &["cards"],
    )
}

#[must_use]
pub fn terms_schema() -> Value {
    obj(
        &json!({ "terms": array(&obj(&json!({ "term": string(), "definition": string(), "ref": integer() }), &["term", "definition", "ref"])) }),
        &["terms"],
    )
}

/// Marking a short answer against the answer the document gives. Wording does not matter, facts do; nothing from outside.
#[must_use]
pub fn mark_short(
    question: &str,
    reference: &str,
    explanation: &str,
    given: &str,
) -> (String, String) {
    (
        "You mark a student's short answer against the reference answer taken from their own document. Judge the meaning, \
         not the wording: the answer is right when it states what the reference states, even in other words, and wrong \
         when it contradicts it, leaves out what the question asks for, or says something else. Use nothing but the \
         reference. Answer with one JSON object and nothing else."
            .to_string(),
        format!(
            "Question: {question}\n\nReference answer: {reference}\n{}\nStudent's answer: {given}\n\nMark it: `verdict` is \
             \"correct\", \"partial\" (some of what is asked, not all) or \"wrong\". `feedback` is one short sentence to the \
             student, in the language of the question (not English unless the question is English), that says what was right or what was missing (never repeat the whole \
             reference).\n\nAnswer as JSON: {{\"verdict\":\"correct\",\"feedback\":\"...\"}}",
            if explanation.trim().is_empty() {
                String::new()
            } else {
                format!("Why: {explanation}\n")
            }
        ),
    )
}

/// Asks whether claims stand on the excerpts they came from. `claims` are each the number of an excerpt and the text.
#[must_use]
pub fn verify(excerpts: &[Excerpt], claims: &[(usize, String)]) -> (String, String) {
    let list = claims
        .iter()
        .enumerate()
        .fold(String::new(), |mut acc, (i, (from, text))| {
            let _ = writeln!(acc, "{}. (from excerpt [{from}]) {text}", i + 1);
            acc
        });
    (
        "You check claims against the text they were taken from. A claim is supported when the excerpt states it, or it \
         follows from what the excerpt states without anything added. It is not supported when it changes a figure, a name, \
         a date or a cause, reverses a relation or a negation, or says more than the excerpt does. Answer with one JSON \
         object and nothing else."
            .to_string(),
        format!(
            "Excerpts:\n\n{}\nClaims:\n{list}\nFor each claim, in order, say whether the excerpt supports it.\n\nAnswer as JSON: \
             {{\"supported\":[true,false]}} with exactly {} entries.",
            numbered(excerpts),
            claims.len()
        ),
    )
}

#[must_use]
pub fn verify_schema() -> Value {
    obj(
        &json!({ "supported": array(&json!({ "type": "boolean" })) }),
        &["supported"],
    )
}

#[must_use]
pub fn mark_schema() -> Value {
    obj(
        &json!({
            "verdict": { "type": "string", "enum": ["correct", "partial", "wrong"] },
            "feedback": string()
        }),
        &["verdict", "feedback"],
    )
}

#[must_use]
pub fn questions_schema() -> Value {
    let question = obj(
        &json!({
            "kind": { "type": "string", "enum": ["choice", "true_false", "short"] },
            "question": string(),
            "choices": array(&string()),
            "answer": {},
            "explanation": string(),
            "topic": string(),
            "ref": integer(),
        }),
        &[
            "kind",
            "question",
            "choices",
            "answer",
            "explanation",
            "topic",
            "ref",
        ],
    );
    obj(&json!({ "questions": array(&question) }), &["questions"])
}

/// Points of a long document, condensed again: the `points` of several windows, in order, become at most `target`. Used when
/// a book has more points than one prompt can carry.
#[must_use]
pub fn merge_points(points: &[String], target: usize) -> (String, String) {
    let list = points.iter().fold(String::new(), |mut acc, p| {
        let _ = writeln!(acc, "- {p}");
        acc
    });
    (
        SYSTEM.to_string(),
        format!(
            "Points of one part of a document, in order:\n\n{list}\nMerge them into at most {target} short, self-contained statements: \
             drop repeats and minor detail, keep names, numbers and definitions, and keep the order.\n\nWrite every text in the language of the points.\n\nAnswer as JSON: {{\"points\":[\"...\",\"...\"]}}"
        ),
    )
}

#[must_use]
pub fn condense_schema() -> Value {
    obj(&json!({ "points": array(&string()) }), &["points"])
}

#[must_use]
pub fn summary_schema() -> Value {
    obj(
        &json!({ "overview": string(), "points": array(&string()) }),
        &["overview", "points"],
    )
}

#[must_use]
pub fn notes_schema() -> Value {
    obj(
        &json!({ "sections": array(&obj(&json!({ "heading": string(), "points": array(&string()) }), &["heading", "points"])) }),
        &["sections"],
    )
}

#[must_use]
pub fn mindmap_schema() -> Value {
    let leaf = obj(&json!({ "label": string() }), &["label"]);
    let mid = obj(
        &json!({ "label": string(), "children": array(&leaf) }),
        &["label"],
    );
    let top = obj(
        &json!({ "label": string(), "children": array(&mid) }),
        &["label"],
    );
    obj(
        &json!({ "title": string(), "children": array(&top) }),
        &["title", "children"],
    )
}

#[must_use]
pub fn standalone_schema() -> Value {
    obj(&json!({ "question": string() }), &["question"])
}
