//! What crosses the wire between the browser and the service: the shapes the API answers with and the forms it takes.
//! Shared by the screens, the browser client and the service. Times are ISO-8601 text (`2026-12-08T09:30:00Z`), days are
//! `YYYY-MM-DD`.

use quench_serde::{Deserialize, Serialize};

use crate::content::Kind;

/// Who is signed in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Me {
    pub name: String,
    /// May add and change sets (as opposed to only looking at what was shared).
    pub write: bool,
}

/// What an error answer says; `field` names the form field at fault, when one is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Problem {
    pub error: String,
    #[serde(default)]
    pub field: String,
}

// ---------------------------------------------------------------------------------------------
// Sets and sources
// ---------------------------------------------------------------------------------------------

/// A study set in the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SetInfo {
    pub id: String,
    pub title: String,
    pub description: String,
    pub sources: u32,
    pub cards: u32,
    /// Cards due for review now.
    pub due: u32,
    pub updated: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SetForm {
    pub title: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SourceInfo {
    pub id: String,
    pub name: String,
    /// `file`, `url` or `text`.
    pub kind: String,
    pub mime: String,
    pub size: u32,
    /// `queued`, `reading` (being extracted and embedded), `ready` or `failed`.
    pub status: String,
    #[serde(default)]
    pub error: String,
    pub chars: u32,
    pub added: String,
}

/// Text or a web address to add as a source.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SourceForm {
    /// `text` or `url`.
    pub kind: String,
    pub name: String,
    /// The text, or the address.
    pub value: String,
}

/// One material in a set: what it is and how far along.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct MaterialInfo {
    pub id: String,
    /// `summary`, `notes`, `flashcards`, `quiz`, `glossary` or `mindmap`.
    pub kind: String,
    pub title: String,
    /// `queued`, `running`, `ready` or `failed`.
    pub status: String,
    #[serde(default)]
    pub error: String,
    /// Cards, questions or terms in it.
    pub items: u32,
    pub updated: String,
    /// How the model's work went: items it wrote that the source did not back.
    #[serde(default)]
    pub dropped: u32,
    /// How far along it is while it is being made, in percent.
    #[serde(default)]
    pub progress: u32,
    /// What it is doing now, while it is being made.
    #[serde(default)]
    pub step: String,
}

/// The kinds of material, in the order the tabs show them.
pub const MATERIAL_KINDS: [(&str, &str); 6] = [
    ("summary", "Summary"),
    ("notes", "Notes"),
    ("flashcards", "Flashcards"),
    ("quiz", "Quiz"),
    ("glossary", "Glossary"),
    ("mindmap", "Mind map"),
];

#[must_use]
pub fn kind_label(kind: &str) -> &'static str {
    MATERIAL_KINDS
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or("Material", |(_, l)| l)
}

/// A request to make a material.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct MaterialRequest {
    pub kind: String,
    /// How many cards, questions or terms; the default of the kind when 0.
    #[serde(default)]
    pub count: u32,
    /// Which sources to use; all of them when empty.
    #[serde(default)]
    pub sources: Vec<String>,
}

/// A set with everything in it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SetDetail {
    pub info: SetInfo,
    pub sources: Vec<SourceInfo>,
    pub materials: Vec<MaterialInfo>,
    /// Whether the caller owns the set; someone looking at a shared set does not.
    pub owner: bool,
}

/// A material's content. `body` is JSON of the type of its kind in `content`: `Summary`, `Notes`, a list of `Term`s, or a
/// `MindNode`; flashcards and questions have their own calls.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct MaterialBody {
    pub info: MaterialInfo,
    pub body: String,
}

// ---------------------------------------------------------------------------------------------
// Flashcards
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct CardView {
    pub id: String,
    pub front: String,
    pub back: String,
    pub locator: String,
    /// The source it came from, by name.
    pub source: String,
    /// Reviews in a row that were remembered.
    pub reps: u32,
    pub lapses: u32,
    pub interval: u32,
    pub ease: f32,
    /// When it is next due, `YYYY-MM-DD`; empty for a card not yet studied.
    pub due: String,
    /// Whether it is due now (new cards are).
    pub is_due: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct CardForm {
    pub front: String,
    pub back: String,
}

/// A grade for a card, 0 (again) to 3 (easy).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ReviewForm {
    pub grade: u8,
}

/// What a review did to the card.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Reviewed {
    pub interval: u32,
    pub due: String,
}

/// The cards to study now.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Queue {
    pub cards: Vec<CardView>,
    /// Due cards beyond this batch.
    pub more: u32,
}

// ---------------------------------------------------------------------------------------------
// Quizzes and exams
// ---------------------------------------------------------------------------------------------

/// A question as the person takes it. In an exam the answer stays hidden until it is finished.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct QuestionView {
    pub kind: Kind,
    pub question: String,
    pub choices: Vec<String>,
    /// The right answer (see `Question::answer`); `None` while hidden.
    #[serde(default)]
    pub answer: Option<String>,
    #[serde(default)]
    pub explanation: Option<String>,
    pub topic: String,
    /// The set it is from, by title: an exam mixes sets.
    pub set: String,
}

/// A quiz or an exam being taken.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct AttemptView {
    pub id: String,
    /// `quiz` (answers shown as they are given) or `exam` (shown at the end).
    pub mode: String,
    pub title: String,
    pub questions: Vec<QuestionView>,
    /// Seconds allowed, 0 for no limit.
    pub limit: u32,
    /// Seconds already used, for resuming.
    pub used: u32,
    /// What was answered so far, by position: the answer given and whether it was right.
    pub answers: Vec<AnswerView>,
    pub finished: bool,
    /// `queued`, `running`, `ready` or `failed`: an exam is written for each attempt, and cannot be taken before it is
    /// `ready`. Empty means ready.
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub error: String,
    /// How far the writing is, in percent.
    #[serde(default)]
    pub progress: u32,
    #[serde(default)]
    pub step: String,
    /// The set it is on; empty for an exam over several.
    #[serde(default)]
    pub set_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct AnswerView {
    pub position: u32,
    pub given: String,
    /// Whether it was right; `None` for a short answer not yet marked.
    pub correct: Option<bool>,
    /// What the marking model said about a short answer, when it marked it.
    #[serde(default)]
    pub feedback: String,
}

/// An answer to a question.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct AnswerForm {
    pub position: u32,
    pub given: String,
    /// A short answer's mark, from the person, when they have compared it with the model answer.
    #[serde(default)]
    pub correct: Option<bool>,
    /// Seconds used so far.
    #[serde(default)]
    pub used: u32,
}

/// Ending an attempt: the seconds used.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct FinishForm {
    #[serde(default)]
    pub used: u32,
}

/// What an answer in a quiz gets back at once.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Verdict {
    pub correct: Option<bool>,
    pub answer: String,
    pub explanation: String,
    /// What the marking model said about a short answer.
    #[serde(default)]
    pub feedback: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct MarkForm {
    pub position: u32,
    pub correct: bool,
}

/// How a topic went.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct TopicScore {
    pub topic: String,
    pub asked: u32,
    pub correct: u32,
}

impl TopicScore {
    /// Percent right, 0 to 100.
    #[must_use]
    pub const fn percent(&self) -> u32 {
        match (self.correct * 100).checked_div(self.asked) {
            Some(p) => p,
            None => 0,
        }
    }
}

/// One question of a finished attempt, with how it went.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ReviewItem {
    pub position: u32,
    pub question: QuestionView,
    pub given: String,
    pub correct: Option<bool>,
    /// What the marking model said about a short answer.
    #[serde(default)]
    pub feedback: String,
    /// The source passage it came from, for the weak topics to link back to.
    pub locator: String,
    pub source: String,
    /// The set it belongs to and the chunk of the source, to open in the reader.
    pub set_id: String,
    pub source_id: String,
}

/// The result of an attempt.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Report {
    pub id: String,
    pub mode: String,
    pub title: String,
    pub total: u32,
    pub correct: u32,
    /// Short answers still waiting for the person's mark.
    pub unmarked: u32,
    pub seconds: u32,
    pub topics: Vec<TopicScore>,
    pub items: Vec<ReviewItem>,
    pub finished: String,
}

/// A past attempt in the list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct AttemptInfo {
    pub id: String,
    pub mode: String,
    pub title: String,
    pub total: u32,
    pub correct: u32,
    pub finished: String,
    /// Not finished: it can be resumed.
    pub open: bool,
    /// The set it was taken on; empty for an exam over several.
    #[serde(default)]
    pub set_id: String,
    /// `ready` unless the exam is still being written (`queued`, `running`) or could not be (`failed`).
    #[serde(default)]
    pub status: String,
}

/// A request for an exam.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ExamForm {
    /// The sets to draw from (at least one).
    pub sets: Vec<String>,
    /// Questions wanted.
    pub count: u32,
    /// Minutes allowed, 0 for no limit.
    pub minutes: u32,
    /// Draw more from the topics that went badly before.
    #[serde(default)]
    pub focus_weak: bool,
}

// ---------------------------------------------------------------------------------------------
// Chat
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ChatTurn {
    /// `user` or `assistant`.
    pub role: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ChatForm {
    pub question: String,
    #[serde(default)]
    pub history: Vec<ChatTurn>,
}

/// A passage an answer cites as `[n]`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Citation {
    pub n: u32,
    pub source: String,
    pub locator: String,
    pub text: String,
    pub source_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ChatAnswer {
    pub answer: String,
    pub citations: Vec<Citation>,
}

/// A source's text, for the reader.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SourceText {
    pub info: SourceInfo,
    pub passages: Vec<Passage>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Passage {
    pub locator: String,
    pub text: String,
}

// ---------------------------------------------------------------------------------------------
// Sharing
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ShareInfo {
    pub token: String,
    pub created: String,
}

/// A shared set as someone with the link sees it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SharedSet {
    pub token: String,
    pub owner: String,
    pub detail: SetDetail,
    /// The caller already owns this set.
    pub mine: bool,
}

/// Where a copied set went.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Copied {
    pub id: String,
}
