//! The study materials a model writes, and the checks that decide what is kept. A model is asked for JSON in a fixed
//! shape (see `prompts`); what it returns is parsed here, every item is tied to the excerpt of the source it came from,
//! and an item the source does not back, or that is malformed, is dropped. Nothing here does I/O.

use std::fmt::Write as _;

use quench_serde::{Deserialize, Serialize, Value, json};

use crate::text::{clip, json_object, key, numbers_backed, support};

/// A piece of the source as the model saw it, numbered in the prompt from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Excerpt {
    /// The stored chunk it is.
    pub chunk: i64,
    /// Where in the source: `p. 3`, `Chapter 2`, or empty.
    pub locator: String,
    pub text: String,
}

/// What a parse kept, and how many items it dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed<T> {
    pub items: Vec<T>,
    pub dropped: usize,
}

impl<T> Default for Parsed<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            dropped: 0,
        }
    }
}

/// The least share of an answer's words the excerpt must have for the answer to count as backed by it.
pub const MIN_SUPPORT: f32 = 0.34;

// ---------------------------------------------------------------------------------------------
// The materials
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Summary {
    pub overview: String,
    #[serde(default)]
    pub points: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct NoteSection {
    pub heading: String,
    #[serde(default)]
    pub points: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Notes {
    pub sections: Vec<NoteSection>,
}

/// A flashcard as the model wrote it, tied to its source.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Flashcard {
    pub front: String,
    pub back: String,
    /// The chunk it came from, 0 when none.
    #[serde(default)]
    pub chunk: i64,
    #[serde(default)]
    pub locator: String,
}

/// A term of the glossary.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Term {
    pub term: String,
    pub definition: String,
    #[serde(default)]
    pub chunk: i64,
    #[serde(default)]
    pub locator: String,
}

/// How a question is answered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Kind {
    /// One of several choices.
    #[default]
    Choice,
    /// True or false.
    TrueFalse,
    /// Written; the person compares it with the model answer and marks themselves.
    Short,
}

impl Kind {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Choice => "Multiple choice",
            Self::TrueFalse => "True or false",
            Self::Short => "Short answer",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Question {
    pub kind: Kind,
    pub question: String,
    /// The choices of a [`Kind::Choice`]; empty for the others.
    #[serde(default)]
    pub choices: Vec<String>,
    /// A choice's index (`2`), `true` or `false`, or the model answer of a short question.
    pub answer: String,
    #[serde(default)]
    pub explanation: String,
    /// What the question is about, for the report on weak topics.
    #[serde(default)]
    pub topic: String,
    #[serde(default)]
    pub chunk: i64,
    #[serde(default)]
    pub locator: String,
}

impl Question {
    /// The correct answer as the person sees it.
    #[must_use]
    pub fn answer_text(&self) -> String {
        match self.kind {
            Kind::Choice => self
                .answer
                .parse::<usize>()
                .ok()
                .and_then(|i| self.choices.get(i))
                .cloned()
                .unwrap_or_default(),
            Kind::TrueFalse => {
                if self.answer == "true" {
                    "True".to_string()
                } else {
                    "False".to_string()
                }
            }
            Kind::Short => self.answer.clone(),
        }
    }

    /// Whether `given` is right. A short answer is never judged here: the person marks it.
    #[must_use]
    pub fn is_correct(&self, given: &str) -> Option<bool> {
        match self.kind {
            Kind::Short => None,
            _ => Some(given.trim().eq_ignore_ascii_case(self.answer.trim())),
        }
    }
}

/// A branch of the mind map.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct MindNode {
    pub label: String,
    #[serde(default)]
    pub children: Vec<Self>,
}

impl MindNode {
    /// Nodes in this one and everything under it.
    #[must_use]
    pub fn count(&self) -> usize {
        1 + self.children.iter().map(Self::count).sum::<usize>()
    }

    /// Levels, this one included.
    #[must_use]
    pub fn depth(&self) -> usize {
        1 + self.children.iter().map(Self::depth).max().unwrap_or(0)
    }
}

// ---------------------------------------------------------------------------------------------
// Reading what a model wrote
// ---------------------------------------------------------------------------------------------

fn object(raw: &str) -> Result<Value, String> {
    let text = json_object(raw).ok_or_else(|| "the answer has no JSON object".to_string())?;
    json::parse(text).map_err(|e| format!("the answer is not valid JSON: {e}"))
}

fn text_of(v: &Value, name: &str) -> String {
    v.get(name)
        .and_then(Value::as_str)
        .map(|s| without_refs(s.trim()))
        .unwrap_or_default()
}

/// `s` without the `[3]` marks a model leaves where it cites an excerpt: the student does not see the excerpts.
#[must_use]
pub fn without_refs(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(open) = rest.find('[') {
        let (before, tail) = rest.split_at(open);
        match tail.find(']') {
            Some(close) if tail[1..close].chars().all(|c| c.is_ascii_digit()) && close > 1 => {
                out.push_str(before.trim_end_matches(' '));
                rest = &tail[close + 1..];
                if !rest.starts_with(|c: char| c.is_ascii_punctuation() || c.is_whitespace())
                    && !rest.is_empty()
                {
                    out.push(' ');
                }
            }
            _ => {
                out.push_str(before);
                out.push('[');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

fn texts_of(v: &Value, name: &str) -> Vec<String> {
    v.get(name)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn list<'a>(v: &'a Value, name: &str) -> &'a [Value] {
    v.get(name)
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
}

/// The excerpt a `ref` field names (1-based, a number or digits in a string).
/// Whether `source` backs `claim`: enough of its words are there, and every figure in it is.
fn backs(claim: &str, source: &str) -> bool {
    support(claim, source) >= MIN_SUPPORT && numbers_backed(claim, source)
}

/// The excerpt that backs `claim`: the one the model named, or, when it numbered wrongly, the one of the window that backs
/// it best. The claim must still be backed by an excerpt it was shown; only the number is forgiven.
fn backing<'a>(v: &Value, excerpts: &'a [Excerpt], claim: &str) -> Option<&'a Excerpt> {
    if let Some(named) = excerpt(v, excerpts).filter(|e| backs(claim, &e.text)) {
        return Some(named);
    }
    // Only for a claim that names an excerpt at all: no `ref` is not a number mistaken, it is nothing to go by.
    excerpt(v, excerpts)?;
    excerpts
        .iter()
        .map(|e| (support(claim, &e.text), e))
        .filter(|(s, e)| *s >= MIN_SUPPORT && numbers_backed(claim, &e.text))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, e)| e)
}

fn excerpt<'a>(v: &Value, excerpts: &'a [Excerpt]) -> Option<&'a Excerpt> {
    let n = v.get("ref").and_then(|r| {
        r.as_u64().or_else(|| {
            r.as_str()
                .and_then(|s| s.trim().trim_matches(['[', ']']).parse().ok())
        })
    })?;
    usize::try_from(n)
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| excerpts.get(i))
}

/// The summary: an overview and its key points.
///
/// # Errors
/// When the answer is not the JSON object asked for, or has no overview.
pub fn parse_summary(raw: &str) -> Result<Summary, String> {
    let v = object(raw)?;
    let overview = text_of(&v, "overview");
    if overview.is_empty() {
        return Err("the summary has no overview".to_string());
    }
    Ok(Summary {
        overview,
        points: texts_of(&v, "points").into_iter().take(12).collect(),
    })
}

/// Notes: sections with points.
///
/// # Errors
/// When the answer is not the JSON object asked for, or has no section with a point.
pub fn parse_notes(raw: &str) -> Result<Notes, String> {
    let v = object(raw)?;
    let sections: Vec<NoteSection> = list(&v, "sections")
        .iter()
        .map(|s| NoteSection {
            heading: clip(&text_of(s, "heading"), 120),
            points: texts_of(s, "points"),
        })
        .filter(|s| !s.heading.is_empty() && !s.points.is_empty())
        .collect();
    if sections.is_empty() {
        return Err("the notes have no section".to_string());
    }
    Ok(Notes { sections })
}

/// Flashcards, each tied to an excerpt that backs its answer. A card without a valid `ref`, with a blank side, whose
/// answer the excerpt does not back, or that repeats an earlier one is dropped.
///
/// # Errors
/// When the answer is not the JSON object asked for.
pub fn parse_flashcards(raw: &str, excerpts: &[Excerpt]) -> Result<Parsed<Flashcard>, String> {
    let v = object(raw)?;
    let mut out = Parsed::default();
    let mut seen = Vec::new();
    for c in list(&v, "cards") {
        let (front, back) = (text_of(c, "front"), text_of(c, "back"));
        let backed = backing(c, excerpts, &back);
        let fresh = !seen.contains(&key(&front));
        match backed {
            Some(e) if !front.is_empty() && !back.is_empty() && fresh => {
                seen.push(key(&front));
                out.items.push(Flashcard {
                    front: clip(&front, 300),
                    back: clip(&back, 600),
                    chunk: e.chunk,
                    locator: e.locator.clone(),
                });
            }
            _ => out.dropped += 1,
        }
    }
    Ok(out)
}

/// Glossary terms, checked like cards.
///
/// # Errors
/// When the answer is not the JSON object asked for.
pub fn parse_terms(raw: &str, excerpts: &[Excerpt]) -> Result<Parsed<Term>, String> {
    let v = object(raw)?;
    let mut out = Parsed::default();
    let mut seen = Vec::new();
    for t in list(&v, "terms") {
        let (term, definition) = (text_of(t, "term"), text_of(t, "definition"));
        let backed = backing(t, excerpts, &definition);
        let fresh = !seen.contains(&key(&term));
        match backed {
            Some(e) if !term.is_empty() && !definition.is_empty() && fresh => {
                seen.push(key(&term));
                out.items.push(Term {
                    term: clip(&term, 120),
                    definition: clip(&definition, 600),
                    chunk: e.chunk,
                    locator: e.locator.clone(),
                });
            }
            _ => out.dropped += 1,
        }
    }
    Ok(out)
}

/// Quiz questions. Multiple choice needs 3 to 6 distinct choices and an answer that names one; a short answer must be
/// backed by its excerpt as a card is. The choices are rotated by a function of the question, so the right one does not
/// sit where the model likes to put it.
///
/// # Errors
/// When the answer is not the JSON object asked for.
pub fn parse_questions(raw: &str, excerpts: &[Excerpt]) -> Result<Parsed<Question>, String> {
    let v = object(raw)?;
    let mut out = Parsed::default();
    let mut seen = Vec::new();
    for q in list(&v, "questions") {
        let question = text_of(q, "question");
        let fresh = !seen.contains(&key(&question));
        let parsed = if question.is_empty() || !fresh {
            None
        } else {
            question_of(q, &question, excerpts)
        };
        match parsed {
            Some(p) => {
                seen.push(key(&question));
                out.items.push(p);
            }
            None => out.dropped += 1,
        }
    }
    Ok(out)
}

fn question_of(q: &Value, question: &str, excerpts: &[Excerpt]) -> Option<Question> {
    let named = excerpt(q, excerpts)?;
    if let Some(item) = question_from(q, question, named) {
        return Some(item);
    }
    // A wrong number: the answer may still be backed by another excerpt of the window.
    let answer = q.get("answer").map(|a| match a {
        Value::String(s) => s.clone(),
        _ => String::new(),
    });
    let mut others: Vec<&Excerpt> = excerpts.iter().filter(|e| e.chunk != named.chunk).collect();
    let claim = format!(
        "{} {}",
        answer.unwrap_or_default(),
        text_of(q, "explanation")
    );
    others.sort_by(|a, b| support(&claim, &b.text).total_cmp(&support(&claim, &a.text)));
    others.first().and_then(|e| question_from(q, question, e))
}

fn question_from(q: &Value, question: &str, e: &Excerpt) -> Option<Question> {
    let kind = match text_of(q, "kind").to_lowercase().as_str() {
        "choice" | "mcq" | "multiple" | "multiple_choice" => Kind::Choice,
        "true_false" | "tf" | "truefalse" | "boolean" => Kind::TrueFalse,
        "short" | "open" | "written" => Kind::Short,
        _ => return None,
    };
    let mut item = Question {
        kind,
        question: clip(question, 400),
        choices: Vec::new(),
        answer: String::new(),
        explanation: clip(&text_of(q, "explanation"), 500),
        topic: clip(&text_of(q, "topic"), 80),
        chunk: e.chunk,
        locator: e.locator.clone(),
    };
    let given = q.get("answer");
    match kind {
        Kind::Choice => {
            let choices = texts_of(q, "choices");
            let distinct: std::collections::BTreeSet<String> =
                choices.iter().map(|c| key(c)).collect();
            if !(3..=6).contains(&choices.len()) || distinct.len() != choices.len() {
                return None;
            }
            let right = choice_index(given?, &choices)?;
            let (choices, right) = rotate(&choices, right, question);
            if !backs(&choices[right], &e.text) && !backs(&item.explanation, &e.text) {
                return None;
            }
            item.choices = choices.iter().map(|c| clip(c, 200)).collect();
            item.answer = right.to_string();
        }
        Kind::TrueFalse => {
            item.answer = match given? {
                Value::Bool(b) => b.to_string(),
                // A model that lists `["true","false"]` as choices often answers with the index into them (0 = true,
                // 1 = false). With no choices a bare 1 / 0 reads as true / false.
                // A model that lists `["true","false"]` as choices often answers with the index into them (0 is true,
                // 1 is false); with no choices a bare 1 reads as true.
                Value::UInt(n) if *n <= 1 => {
                    ((*n == 0) != texts_of(q, "choices").is_empty()).to_string()
                }
                Value::String(s) => match s.trim().to_lowercase().as_str() {
                    "true" | "t" | "yes" => "true".to_string(),
                    "false" | "f" | "no" => "false".to_string(),
                    _ => return None,
                },
                _ => return None,
            };
        }
        Kind::Short => {
            let answer = given?.as_str()?.trim().to_string();
            if answer.is_empty() || !backs(&answer, &e.text) {
                return None;
            }
            item.answer = clip(&answer, 400);
        }
    }
    Some(item)
}

/// Which choice an `answer` names: its 0-based index, a letter, or the choice's own text.
fn choice_index(answer: &Value, choices: &[String]) -> Option<usize> {
    match answer {
        Value::UInt(n) => usize::try_from(*n).ok().filter(|i| *i < choices.len()),
        Value::String(s) => {
            let s = s.trim();
            if let Ok(n) = s.parse::<usize>() {
                return (n < choices.len()).then_some(n);
            }
            if s.len() == 1
                && let Some(c) = s.chars().next().filter(char::is_ascii_alphabetic)
            {
                let i = usize::from(c.to_ascii_uppercase() as u8 - b'A');
                if i < choices.len() {
                    return Some(i);
                }
            }
            choices.iter().position(|c| key(c) == key(s))
        }
        _ => None,
    }
}

/// `choices` rotated by a number taken from `seed`, and where the right one went.
fn rotate(choices: &[String], right: usize, seed: &str) -> (Vec<String>, usize) {
    let n = choices.len();
    let by = seed.bytes().fold(7_usize, |h, b| {
        h.wrapping_mul(31).wrapping_add(usize::from(b))
    }) % n;
    let rotated: Vec<String> = (0..n).map(|i| choices[(i + by) % n].clone()).collect();
    (rotated, (right + n - by) % n)
}

/// The mind map: a tree of at most three levels under the title, trimmed to a size a page can draw.
///
/// # Errors
/// When the answer is not the JSON object asked for, or has no branch.
pub fn parse_mindmap(raw: &str) -> Result<MindNode, String> {
    let v = object(raw)?;
    let mut root = MindNode {
        label: clip(&text_of(&v, "title"), 60),
        children: Vec::new(),
    };
    if root.label.is_empty() {
        root.label = "Topic".to_string();
    }
    root.children = branches(list(&v, "children"), 1);
    if root.children.is_empty() {
        return Err("the mind map has no branch".to_string());
    }
    Ok(root)
}

fn branches(items: &[Value], level: usize) -> Vec<MindNode> {
    let width = if level == 1 { 8 } else { 4 };
    items
        .iter()
        .filter_map(|n| {
            let label = clip(&text_of(n, "label"), 60);
            if label.is_empty() {
                return None;
            }
            let children = if level < 3 {
                branches(list(n, "children"), level + 1)
            } else {
                Vec::new()
            };
            Some(MindNode { label, children })
        })
        .take(width)
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Putting the parts of a long source together
// ---------------------------------------------------------------------------------------------

/// Cards from several windows of one source, without repeats, at most `max`.
#[must_use]
pub fn merge_cards(parts: Vec<Vec<Flashcard>>, max: usize) -> Vec<Flashcard> {
    merge(parts, max, |c| key(&c.front))
}

#[must_use]
pub fn merge_terms(parts: Vec<Vec<Term>>, max: usize) -> Vec<Term> {
    merge(parts, max, |t| key(&t.term))
}

#[must_use]
pub fn merge_questions(parts: Vec<Vec<Question>>, max: usize) -> Vec<Question> {
    merge(parts, max, |q| key(&q.question))
}

/// Takes one item from each part in turn, so every window of the source is in the result, until `max` are taken.
fn merge<T>(parts: Vec<Vec<T>>, max: usize, id: impl Fn(&T) -> String) -> Vec<T> {
    let mut queues: Vec<std::collections::VecDeque<T>> =
        parts.into_iter().map(Into::into).collect();
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    while out.len() < max && queues.iter().any(|q| !q.is_empty()) {
        for q in &mut queues {
            if out.len() >= max {
                break;
            }
            while let Some(item) = q.pop_front() {
                if seen.insert(id(&item)) {
                    out.push(item);
                    break;
                }
            }
        }
    }
    out
}

/// A tree flattened to lines, `- label` indented by depth: what a prompt shows of a map.
#[must_use]
pub fn outline(node: &MindNode) -> String {
    fn walk(n: &MindNode, depth: usize, out: &mut String) {
        let _ = writeln!(out, "{}- {}", "  ".repeat(depth), n.label);
        for c in &n.children {
            walk(c, depth + 1, out);
        }
    }
    let mut out = String::new();
    walk(node, 0, &mut out);
    out
}

/// How a short answer was marked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// Right, or not (a partly right answer is not right, and says so in its feedback).
    pub right: bool,
    pub feedback: String,
}

/// The marking model's verdict on a short answer.
///
/// # Errors
/// When the answer is not the JSON object asked for, or its verdict is none of `correct`, `partial`, `wrong`.
pub fn parse_mark(raw: &str) -> Result<Mark, String> {
    let v = object(raw)?;
    let right = match text_of(&v, "verdict").to_lowercase().as_str() {
        "correct" | "right" => true,
        "partial" | "partly" | "wrong" | "incorrect" => false,
        other => {
            return Err(format!(
                "the verdict `{other}` is not correct, partial or wrong"
            ));
        }
    };
    Ok(Mark {
        right,
        feedback: clip(&text_of(&v, "feedback"), 400),
    })
}

/// The verdicts of a check of `n` claims, one for each, in order.
///
/// # Errors
/// When the answer is not the JSON object asked for, or does not have `n` verdicts.
pub fn parse_verdicts(raw: &str, n: usize) -> Result<Vec<bool>, String> {
    let v = object(raw)?;
    let list: Vec<bool> = v
        .get("supported")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_bool).collect())
        .unwrap_or_default();
    if list.len() == n {
        Ok(list)
    } else {
        Err(format!("{} verdicts for {n} claims", list.len()))
    }
}
