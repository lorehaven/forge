//! Making a material: read the set's chunks as numbered excerpts, ask the model window by window, check what it wrote
//! against the excerpts, merge the windows, keep what is backed. A long source is condensed first when the material is
//! written from the whole of it (summary, notes, mind map).

use folio_core::content::{
    self, Excerpt, Flashcard, MindNode, Parsed, Question, Term, merge_cards, merge_questions,
    merge_terms,
};
use folio_core::prompts;
use forge_docs::llm::Model;
use quench_serde::{Value, json};

use std::sync::{Arc, Mutex};

use crate::store::materials::{self, Job, Made};
use crate::store::quiz::{self, ExamJob, Snap};
use crate::store::sets;
use crate::store::sources::{self, Chunk};

/// How many items a material has when the request does not say.
pub const DEFAULT_CARDS: usize = 20;
pub const DEFAULT_QUESTIONS: usize = 10;
pub const DEFAULT_TERMS: usize = 15;
/// What one request may ask for.
pub const MAX_ITEMS: usize = 60;
/// Condensed points one long source may give to the writing step.
const MAX_POINTS: usize = 140;

/// Where a generation reports how far it is, so a page can show a bar.
#[derive(Debug)]
pub struct Progress {
    target: Target,
    total: usize,
    done: usize,
}

#[derive(Debug)]
enum Target {
    Material(String),
    Exam(String),
    /// Nobody is watching.
    Nobody,
}

impl Progress {
    #[must_use]
    pub const fn material(id: String) -> Self {
        Self {
            target: Target::Material(id),
            total: 1,
            done: 0,
        }
    }

    #[must_use]
    pub const fn exam(id: String) -> Self {
        Self {
            target: Target::Exam(id),
            total: 1,
            done: 0,
        }
    }

    #[must_use]
    pub const fn nobody() -> Self {
        Self {
            target: Target::Nobody,
            total: 1,
            done: 0,
        }
    }

    /// How many steps there will be, and says what the first is.
    pub async fn plan(&mut self, total: usize, step: &str) {
        self.total = total.max(1);
        self.done = 0;
        self.say(step).await;
    }

    /// One step is done; `next` says what comes now.
    pub async fn tick(&mut self, next: &str) {
        self.done = (self.done + 1).min(self.total);
        self.say(next).await;
    }

    pub async fn say(&self, step: &str) {
        let percent = u32::try_from(self.done * 100 / self.total).unwrap_or(0);
        let result = match &self.target {
            Target::Material(id) => materials::progress(id, percent, step).await,
            Target::Exam(id) => quiz::exam_progress(id, percent, step).await,
            Target::Nobody => Ok(()),
        };
        if let Err(e) = result {
            quench_log::warn!("folio: progress: {e}");
        }
    }
}

/// The excerpts of `chunks`, each naming its source when the set has several.
#[must_use]
pub fn excerpts_of(chunks: &[Chunk]) -> Vec<Excerpt> {
    let many = chunks
        .iter()
        .map(|c| c.source_id.as_str())
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        > 1;
    let all: Vec<Excerpt> = chunks
        .iter()
        .map(|c| Excerpt {
            chunk: c.id,
            locator: match (many, c.locator.is_empty()) {
                (true, true) => c.source.clone(),
                (true, false) => format!("{} · {}", c.source, c.locator),
                (false, _) => c.locator.clone(),
            },
            text: c.content.clone(),
        })
        .collect();
    // A book's bibliography, copyright page and table of contents are not something to study. A document that is nothing else is still read whole.
    let kept: Vec<Excerpt> = all
        .iter()
        .filter(|e| {
            !folio_core::text::reference_like(&e.text)
                && !folio_core::text::front_matter_like(&e.text)
        })
        .cloned()
        .collect();
    if kept.is_empty() { all } else { kept }
}

/// Where in a step of the sample a material starts, from its id: a regenerated material reads other parts of a book.
fn shift_of(id: &str) -> usize {
    id.bytes().fold(0_usize, |h, b| {
        h.wrapping_mul(31).wrapping_add(usize::from(b))
    })
}

/// Most windows one material reads (`FOLIO_MAX_WINDOWS`, default 40, about 280 000 characters): beyond that, an evenly
/// spread sample of the document is read, so a whole book takes minutes, not hours.
fn sampled<'a>(windows: &[&'a [Excerpt]], shift: usize) -> Vec<&'a [Excerpt]> {
    let max = std::env::var("FOLIO_MAX_WINDOWS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(40);
    prompts::spread(windows.len(), max, shift)
        .into_iter()
        .map(|i| windows[i])
        .collect()
}

/// The windows of the excerpts the model reads one at a time.
#[must_use]
pub fn windows_of(excerpts: &[Excerpt]) -> Vec<&[Excerpt]> {
    let sizes: Vec<usize> = excerpts.iter().map(|e| e.text.chars().count()).collect();
    prompts::windows(&sizes, prompts::WINDOW_CHARS)
        .into_iter()
        .map(|r| &excerpts[r])
        .collect()
}

// ---------------------------------------------------------------------------------------------
// The second look: borderline items are checked by the model
// ---------------------------------------------------------------------------------------------

/// Items whose words the excerpt backs this much or more are trusted; the ones between `MIN_SUPPORT` and this are shown to
/// the model once more, with their excerpt, to say whether the excerpt really states them.
const TRUSTED: f32 = 0.7;

/// Whether borderline items are checked (`FOLIO_VERIFY=0` turns it off).
fn verifying() -> bool {
    std::env::var("FOLIO_VERIFY").map_or(true, |v| v.trim() != "0")
}

/// What an item claims, for the check: the part to measure against the excerpt, and the text to show the model. Empty when
/// there is nothing to check (a true/false question has no answer text of its own).
type Claim<T> = fn(&T) -> (String, String);

/// `parsed` without the items the model says the excerpt does not support, and the count of those added to `dropped`. When
/// the model cannot say, everything stays: the word check has already passed it.
async fn checked<T>(
    model: &dyn Model,
    w: &[Excerpt],
    parsed: Parsed<T>,
    claim: Claim<T>,
    chunk: fn(&T) -> i64,
) -> Parsed<T> {
    if !verifying() {
        return parsed;
    }
    let mut weak: Vec<(usize, usize, String)> = Vec::new();
    for (i, item) in parsed.items.iter().enumerate() {
        let (core, shown) = claim(item);
        if core.is_empty() {
            continue;
        }
        let Some(at) = w.iter().position(|e| e.chunk == chunk(item)) else {
            continue;
        };
        if folio_core::text::support(&core, &w[at].text) < TRUSTED {
            weak.push((i, at + 1, shown));
        }
    }
    if weak.is_empty() {
        return parsed;
    }
    let asked: Vec<(usize, String)> = weak
        .iter()
        .map(|(_, at, shown)| (*at, shown.clone()))
        .collect();
    let n = asked.len();
    let verdicts = ask(
        model,
        prompts::verify(w, &asked),
        "verify",
        prompts::verify_schema(),
        400,
        move |raw| content::parse_verdicts(raw, n),
    )
    .await;
    let Ok(verdicts) = verdicts else {
        return parsed;
    };
    let unsupported: std::collections::BTreeSet<usize> = weak
        .iter()
        .zip(verdicts)
        .filter(|(_, ok)| !ok)
        .map(|((i, _, _), _)| *i)
        .collect();
    let dropped = parsed.dropped + unsupported.len();
    let items = parsed
        .items
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !unsupported.contains(i))
        .map(|(_, item)| item)
        .collect();
    Parsed { items, dropped }
}

fn card_claim(c: &Flashcard) -> (String, String) {
    (c.back.clone(), format!("Q: {} A: {}", c.front, c.back))
}

fn term_claim(t: &Term) -> (String, String) {
    (
        t.definition.clone(),
        format!("{}: {}", t.term, t.definition),
    )
}

fn question_claim(q: &Question) -> (String, String) {
    match q.kind {
        content::Kind::TrueFalse => (String::new(), String::new()),
        _ => (
            q.answer_text(),
            format!("Q: {} A: {}", q.question, q.answer_text()),
        ),
    }
}

/// How many windows are asked of the model at once (`FOLIO_LANES`, default 3). The engine batches concurrent requests, so
/// a long document is written in a fraction of the time one window at a time takes.
fn lanes() -> usize {
    std::env::var("FOLIO_LANES")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .map_or(3, |n| n.clamp(1, 8))
}

/// Runs `f` on each item, a few at a time, and gives the results in the order of the items. Progress ticks as each group
/// finishes.
async fn across<I, R, Fut>(
    items: Vec<I>,
    width: usize,
    progress: &mut Progress,
    step: &str,
    f: impl Fn(I) -> Fut,
) -> Vec<R>
where
    Fut: std::future::Future<Output = R>,
{
    let mut out = Vec::with_capacity(items.len());
    let mut items = items.into_iter().peekable();
    while items.peek().is_some() {
        let group: Vec<I> = items.by_ref().take(width.max(1)).collect();
        let n = group.len();
        out.extend(quench_core::future::join_all(group.into_iter().map(&f)).await);
        for _ in 0..n {
            progress.tick(step).await;
        }
    }
    out
}

/// Asks once, and once more with what was wrong when the answer does not parse.
async fn ask<T>(
    model: &dyn Model,
    prompt: (String, String),
    name: &str,
    schema: Value,
    max_tokens: u32,
    parse: impl Fn(&str) -> Result<T, String> + Send,
) -> Result<T, String> {
    let (system, user) = prompt;
    let raw = model
        .json(&system, &user, name, schema.clone(), max_tokens)
        .await?;
    match parse(&raw) {
        Ok(v) => Ok(v),
        Err(problem) => {
            let (system, user) = prompts::repair(&system, &user, &problem);
            let raw = model.json(&system, &user, name, schema, max_tokens).await?;
            parse(&raw)
        }
    }
}

/// The parts of a material that were written, one per window, and how many items were dropped. Windows that failed are
/// skipped; if all failed, the first reason is the error.
fn collect<T>(results: Vec<Result<Parsed<T>, String>>) -> Result<(Vec<Vec<T>>, usize), String> {
    let mut parts = Vec::new();
    let (mut dropped, mut first_error) = (0, None);
    for r in results {
        match r {
            Ok(p) => {
                dropped += p.dropped;
                parts.push(p.items);
            }
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    if parts.is_empty() {
        return Err(first_error.unwrap_or_else(|| "The model wrote nothing".to_string()));
    }
    Ok((parts, dropped))
}

/// Fewest nodes a mind map of a long document is let to have before it is written once more.
const THIN_MAP: usize = 15;

const NOTHING: &str = "The model wrote nothing the document backs. Try again, or add more text.";

async fn flashcards(
    model: &dyn Model,
    job: &Job,
    windows: &[&[Excerpt]],
    made: &mut Made,
    progress: &mut Progress,
) -> Result<Vec<Flashcard>, String> {
    let want = wanted(job, DEFAULT_CARDS);
    let each = prompts::share(want, windows.len());
    progress.plan(windows.len(), "Writing flashcards").await;
    let results = across(
        windows.to_vec(),
        lanes(),
        progress,
        "Writing flashcards",
        |w| async move {
            let got = ask(
                model,
                prompts::flashcards(w, each),
                "flashcards",
                prompts::flashcards_schema(),
                3500,
                move |raw| content::parse_flashcards(raw, w),
            )
            .await?;
            Ok(checked(model, w, got, card_claim, |c| c.chunk).await)
        },
    )
    .await;
    let (parts, dropped) = collect(results)?;
    let cards = merge_cards(parts, want);
    if cards.is_empty() {
        return Err(NOTHING.to_string());
    }
    made.dropped = dropped;
    Ok(cards)
}

async fn questions(
    model: &dyn Model,
    job: &Job,
    windows: &[&[Excerpt]],
    made: &mut Made,
    progress: &mut Progress,
) -> Result<Vec<Question>, String> {
    let want = wanted(job, DEFAULT_QUESTIONS);
    let each = prompts::share(want, windows.len());
    progress.plan(windows.len(), "Writing quiz questions").await;
    let results = across(
        windows.to_vec(),
        lanes(),
        progress,
        "Writing quiz questions",
        |w| async move {
            let got = ask(
                model,
                prompts::questions(w, each),
                "questions",
                prompts::questions_schema(),
                4500,
                move |raw| content::parse_questions(raw, w),
            )
            .await?;
            Ok(checked(model, w, got, question_claim, |q| q.chunk).await)
        },
    )
    .await;
    let (parts, dropped) = collect(results)?;
    let items = merge_questions(parts, want);
    if items.is_empty() {
        return Err(NOTHING.to_string());
    }
    made.dropped = dropped;
    Ok(items)
}

async fn terms(
    model: &dyn Model,
    job: &Job,
    windows: &[&[Excerpt]],
    made: &mut Made,
    progress: &mut Progress,
) -> Result<Vec<Term>, String> {
    let want = wanted(job, DEFAULT_TERMS);
    let each = prompts::share(want, windows.len());
    progress.plan(windows.len(), "Writing the glossary").await;
    let results = across(
        windows.to_vec(),
        lanes(),
        progress,
        "Writing the glossary",
        |w| async move {
            let got = ask(
                model,
                prompts::terms(w, each),
                "terms",
                prompts::terms_schema(),
                3000,
                move |raw| content::parse_terms(raw, w),
            )
            .await?;
            Ok(checked(model, w, got, term_claim, |t| t.chunk).await)
        },
    )
    .await;
    let (parts, dropped) = collect(results)?;
    let mut items = merge_terms(parts, want);
    items.sort_by_key(|t| t.term.to_lowercase());
    if items.is_empty() {
        return Err(NOTHING.to_string());
    }
    made.dropped = dropped;
    Ok(items)
}

fn wanted(job: &Job, default: usize) -> usize {
    match job.asked as usize {
        0 => default,
        n => n.min(MAX_ITEMS),
    }
}

/// What the condensed points of a document are, per document: the summary, notes and mind map of one set are made one after
/// another (or at once), and a book is condensed once for all three.
type Condensed = Arc<tokio::sync::OnceCell<Vec<String>>>;

static CONDENSED: Mutex<Vec<(u64, Condensed)>> = Mutex::new(Vec::new());

/// The cell for a document, by the excerpts it is made of. The newest few are kept.
fn condensed_cell(excerpts: &[Excerpt]) -> Condensed {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for e in excerpts {
        e.chunk.hash(&mut hasher);
    }
    let key = hasher.finish();
    let mut cells = CONDENSED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, cell)) = cells.iter().find(|(k, _)| *k == key) {
        return Arc::clone(cell);
    }
    let cell: Condensed = Arc::default();
    cells.push((key, Arc::clone(&cell)));
    if cells.len() > 6 {
        cells.remove(0);
    }
    cell
}

/// Most windows condensed for one document (`FOLIO_MAX_CONDENSE`, default 600, about 4 million characters): every window of
/// anything a person studies from.
fn condense_limit() -> usize {
    std::env::var("FOLIO_MAX_CONDENSE")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(600)
}

fn parse_points(raw: &str) -> Result<Vec<String>, String> {
    let v = json::parse(folio_core::text::json_object(raw).ok_or("the answer has no JSON object")?)
        .map_err(|e| e.to_string())?;
    let list: Vec<String> = v
        .get("points")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|p| p.as_str())
                .map(|s| without_marks(s.trim()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if list.is_empty() {
        Err("no points".to_string())
    } else {
        Ok(list)
    }
}

fn without_marks(s: &str) -> String {
    folio_core::content::without_refs(s)
}

/// Every window of the document condensed to a few points, and those points condensed again, group by group, until one
/// prompt can carry them: the whole of a book, in order, in `MAX_POINTS` statements.
async fn condense_all(
    model: &dyn Model,
    windows: &[&[Excerpt]],
    progress: &mut Progress,
) -> Result<Vec<String>, String> {
    let picked = prompts::spread(windows.len(), condense_limit(), 0);
    let items: Vec<&[Excerpt]> = picked.into_iter().map(|i| windows[i]).collect();
    progress
        .plan(items.len() + items.len() / 8 + 1, "Reading the document")
        .await;
    let got = across(items, lanes() * 2, progress, "Reading the document", |w| {
        ask(
            model,
            prompts::condense(w),
            "condense",
            prompts::condense_schema(),
            1500,
            parse_points,
        )
    })
    .await;
    let mut points = Vec::new();
    let mut first_error = None;
    for r in got {
        match r {
            Ok(list) => points.extend(list),
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    if points.is_empty() {
        return Err(first_error.unwrap_or_else(|| "The model wrote nothing".to_string()));
    }
    Ok(reduce_points(model, points, progress).await)
}

/// The points of a book condensed in rounds, a group at a time, until one prompt can carry them.
async fn reduce_points(
    model: &dyn Model,
    mut points: Vec<String>,
    progress: &mut Progress,
) -> Vec<String> {
    // Each round turns groups of points into a quarter as many; a book needs two or three.
    let mut rounds = 0;
    while points.len() > MAX_POINTS && rounds < 6 {
        rounds += 1;
        let groups: Vec<Vec<String>> = points.chunks(MERGE_GROUP).map(<[String]>::to_vec).collect();
        let merged = across(
            groups,
            lanes() * 2,
            progress,
            "Condensing the document",
            |group| {
                let keep = group.clone();
                async move {
                    if group.len() <= MERGE_TARGET {
                        return group;
                    }
                    ask(
                        model,
                        prompts::merge_points(&group, MERGE_TARGET),
                        "merge",
                        prompts::condense_schema(),
                        1800,
                        parse_points,
                    )
                    .await
                    .unwrap_or_else(|_| keep.into_iter().take(MERGE_TARGET).collect())
                }
            },
        )
        .await;
        points = merged.into_iter().flatten().collect();
    }
    points.truncate(MAX_POINTS);
    points
}

// ---------------------------------------------------------------------------------------------
// A long document in one pass
// ---------------------------------------------------------------------------------------------

/// A document of more windows than this is read once for everything: each window is asked for its points, cards, terms and
/// questions in one prompt, and the materials are drawn from what came back. The excerpts are read once, not four times.
const KIT_FROM: usize = 6;

/// What each window is asked for in a pass.
const KIT: prompts::Kit = prompts::Kit {
    points: 8,
    cards: 3,
    terms: 2,
    questions: 2,
};

/// What one window of a pass gave.
#[derive(Debug, Clone)]
struct WindowKit {
    points: Vec<String>,
    cards: Parsed<Flashcard>,
    terms: Parsed<Term>,
    questions: Parsed<Question>,
}

/// A whole document, read once. The points are condensed on demand, once, for the summary, notes and mind map.
#[derive(Debug)]
struct Pass {
    windows: Vec<Result<WindowKit, String>>,
    reduced: tokio::sync::OnceCell<Vec<String>>,
}

type PassCell = Arc<tokio::sync::OnceCell<Arc<Pass>>>;

/// Passes are kept in memory for a while: the materials of a set are made one after another, and a regeneration soon after
/// draws other items from the same pool.
static PASSES: Mutex<Vec<(u64, std::time::Instant, PassCell)>> = Mutex::new(Vec::new());
const PASS_KEPT: std::time::Duration = std::time::Duration::from_mins(45);

fn pass_cell(excerpts: &[Excerpt]) -> PassCell {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for e in excerpts {
        e.chunk.hash(&mut hasher);
    }
    let key = hasher.finish();
    let mut cells = PASSES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    cells.retain(|(_, at, _)| at.elapsed() < PASS_KEPT);
    if let Some((_, _, cell)) = cells.iter().find(|(k, _, _)| *k == key) {
        return Arc::clone(cell);
    }
    let cell: PassCell = Arc::default();
    cells.push((key, std::time::Instant::now(), Arc::clone(&cell)));
    if cells.len() > 4 {
        cells.remove(0);
    }
    cell
}

fn parse_kit(raw: &str, w: &[Excerpt]) -> Result<WindowKit, String> {
    let cards = content::parse_flashcards(raw, w)?;
    Ok(WindowKit {
        points: parse_points(raw).unwrap_or_default(),
        terms: content::parse_terms(raw, w)?,
        questions: content::parse_questions(raw, w)?,
        cards,
    })
}

async fn read_pass(
    model: &dyn Model,
    windows: &[&[Excerpt]],
    progress: &mut Progress,
) -> Result<Arc<Pass>, String> {
    progress
        .plan(
            windows.len() + windows.len() / 8 + 1,
            "Reading the document",
        )
        .await;
    let got = across(
        windows.to_vec(),
        lanes() * 3,
        progress,
        "Reading the document",
        |w| async move {
            let mut kit = ask(
                model,
                prompts::kit(w, KIT),
                "kit",
                prompts::kit_schema(),
                4500,
                move |raw| parse_kit(raw, w),
            )
            .await?;
            kit.cards = checked(model, w, kit.cards, card_claim, |c| c.chunk).await;
            kit.terms = checked(model, w, kit.terms, term_claim, |t| t.chunk).await;
            kit.questions = checked(model, w, kit.questions, question_claim, |q| q.chunk).await;
            Ok(kit)
        },
    )
    .await;
    if got.iter().all(Result::is_err) {
        let first = got.into_iter().find_map(Result::err);
        return Err(first.unwrap_or_else(|| "The model wrote nothing".to_string()));
    }
    Ok(Arc::new(Pass {
        windows: got,
        reduced: tokio::sync::OnceCell::new(),
    }))
}

/// The pass over a document, made once however many materials ask for it at the same time.
async fn pass_of(
    model: &dyn Model,
    excerpts: &[Excerpt],
    windows: &[&[Excerpt]],
    progress: &mut Progress,
) -> Result<Arc<Pass>, String> {
    progress.say("Reading the document").await;
    let cell = pass_cell(excerpts);
    cell.get_or_try_init(|| read_pass(model, windows, progress))
        .await
        .cloned()
}

/// How many items a material of a long document has when the request does not say: about one flashcard for each window,
/// a term for every second one, a question for every third, up to what a person can use.
fn book_want(job: &Job, windows: usize, kind: &str) -> usize {
    if job.asked > 0 {
        return (job.asked as usize).min(MAX_BOOK_ITEMS);
    }
    match kind {
        "flashcards" => windows.clamp(DEFAULT_CARDS, 300),
        "glossary" => (windows / 2).clamp(DEFAULT_TERMS, 150),
        _ => (windows / 3).clamp(DEFAULT_QUESTIONS, 100),
    }
}

/// The most items a person may ask of a long document.
const MAX_BOOK_ITEMS: usize = 300;

/// The windows' parts that go into a material of `want` items: all of them, or an even spread of them when there are more
/// windows than items; `shift` slides the spread so a regeneration reads other windows.
fn drawn<T: Clone>(parts: &[Vec<T>], want: usize, shift: usize) -> Vec<Vec<T>> {
    prompts::spread(parts.len(), want, shift)
        .into_iter()
        .map(|i| parts[i].clone())
        .collect()
}

fn from_pass<T: Clone>(
    pass: &Pass,
    part: impl Fn(&WindowKit) -> &Parsed<T>,
) -> (Vec<Vec<T>>, usize) {
    let mut parts = Vec::new();
    let mut dropped = 0;
    for w in pass.windows.iter().flatten() {
        let p = part(w);
        dropped += p.dropped;
        parts.push(p.items.clone());
    }
    (parts, dropped)
}

/// Points a group is condensed to, and how many points go in at once.
const MERGE_TARGET: usize = 24;
const MERGE_GROUP: usize = 80;

/// What the writing steps read: the excerpts of a short source, or the condensed points of a long one (the whole of it).
async fn basis(
    model: &dyn Model,
    excerpts: &[Excerpt],
    windows: &[&[Excerpt]],
    progress: &mut Progress,
    what: &str,
) -> Result<Vec<String>, String> {
    if windows.len() <= 1 {
        progress.plan(1, &format!("Writing {what}")).await;
        return Ok(Vec::new());
    }
    if windows.len() > KIT_FROM {
        let pass = pass_of(model, excerpts, windows, progress).await?;
        let points = pass
            .reduced
            .get_or_try_init(|| async {
                let all: Vec<String> = pass
                    .windows
                    .iter()
                    .flatten()
                    .flat_map(|w| w.points.clone())
                    .collect();
                if all.is_empty() {
                    return Err("The model wrote no points".to_string());
                }
                Ok::<_, String>(reduce_points(model, all, progress).await)
            })
            .await?
            .clone();
        progress.say(&format!("Writing {what}")).await;
        return Ok(points);
    }
    progress.say("Reading the document").await;
    let cell = condensed_cell(excerpts);
    let points = cell
        .get_or_try_init(|| condense_all(model, windows, progress))
        .await?
        .clone();
    progress.say(&format!("Writing {what}")).await;
    Ok(points)
}

/// Marks one short answer against the answer the document gives. `None` when the model cannot (the student marks it).
pub async fn grade(model: &dyn Model, t: &quiz::ToMark) -> Option<content::Mark> {
    ask(
        model,
        prompts::mark_short(&t.question, &t.reference, &t.explanation, &t.given),
        "mark",
        prompts::mark_schema(),
        400,
        content::parse_mark,
    )
    .await
    .ok()
}

/// Marks the short answers of an attempt that wait for a mark (`only` one position, or all), a few at a time, and records
/// what the model said. Returns the marks that were made, by position.
pub async fn mark_short_answers(
    model: &dyn Model,
    owner: &str,
    id: &str,
    only: Option<u32>,
) -> Vec<(u32, content::Mark)> {
    let waiting = quiz::to_mark(owner, id, only).await.unwrap_or_default();
    let mut made = Vec::new();
    let mut waiting = waiting.into_iter().peekable();
    while waiting.peek().is_some() {
        let group: Vec<quiz::ToMark> = waiting.by_ref().take(lanes() * 2).collect();
        let marks = quench_core::future::join_all(group.iter().map(|t| grade(model, t))).await;
        for (t, mark) in group.into_iter().zip(marks) {
            if let Some(mark) = mark
                && quiz::record_mark(owner, id, t.position, mark.right, &mark.feedback)
                    .await
                    .is_ok()
            {
                made.push((t.position, mark));
            }
        }
    }
    made
}

/// Makes the material of `job`, saving its cards or questions, and returns what to record about it.
///
/// # Errors
/// With the reason the material could not be made: no text, no model, or a model that kept writing what the source does
/// not back.
pub async fn run(model: &dyn Model, job: &Job, progress: &mut Progress) -> Result<Made, String> {
    let chunks = sources::chunks(&job.set_id, &job.source_ids)
        .await
        .map_err(|e| e.to_string())?;
    if chunks.is_empty() {
        return Err("There is no readable text to make this from. Add a document and wait for it to be read.".to_string());
    }
    progress.plan(1, "Reading the text").await;
    let excerpts = excerpts_of(&chunks);
    let every = windows_of(&excerpts);
    let windows = sampled(&every, shift_of(&job.id));
    let mut made = Made {
        model: model.name().await,
        ..Made::default()
    };
    if every.len() > KIT_FROM && matches!(job.kind.as_str(), "flashcards" | "quiz" | "glossary") {
        let pass = pass_of(model, &excerpts, &every, progress).await?;
        let shift = shift_of(&job.id);
        let want = book_want(job, every.len(), &job.kind);
        match job.kind.as_str() {
            "flashcards" => {
                let (parts, dropped) = from_pass(&pass, |w| &w.cards);
                let cards = merge_cards(drawn(&parts, want, shift), want);
                if cards.is_empty() {
                    return Err(NOTHING.to_string());
                }
                materials::replace_cards(&job.set_id, &job.id, &cards)
                    .await
                    .map_err(|e| e.to_string())?;
                (made.items, made.dropped) = (cards.len(), dropped);
            }
            "quiz" => {
                let (parts, dropped) = from_pass(&pass, |w| &w.questions);
                let items = merge_questions(drawn(&parts, want, shift), want);
                if items.is_empty() {
                    return Err(NOTHING.to_string());
                }
                materials::replace_questions(&job.set_id, &job.id, &items)
                    .await
                    .map_err(|e| e.to_string())?;
                (made.items, made.dropped) = (items.len(), dropped);
            }
            _ => {
                let (parts, dropped) = from_pass(&pass, |w| &w.terms);
                let mut items = merge_terms(drawn(&parts, want, shift), want);
                items.sort_by_key(|t| t.term.to_lowercase());
                if items.is_empty() {
                    return Err(NOTHING.to_string());
                }
                made.items = items.len();
                made.dropped = dropped;
                made.body = json::to_string(&items);
            }
        }
        return Ok(made);
    }
    match job.kind.as_str() {
        "flashcards" => {
            let cards = flashcards(model, job, &windows, &mut made, progress).await?;
            materials::replace_cards(&job.set_id, &job.id, &cards)
                .await
                .map_err(|e| e.to_string())?;
            made.items = cards.len();
        }
        "quiz" => {
            let items = questions(model, job, &windows, &mut made, progress).await?;
            materials::replace_questions(&job.set_id, &job.id, &items)
                .await
                .map_err(|e| e.to_string())?;
            made.items = items.len();
        }
        "glossary" => {
            let items = terms(model, job, &windows, &mut made, progress).await?;
            made.items = items.len();
            made.body = json::to_string(&items);
        }
        "summary" => {
            let points = basis(model, &excerpts, &every, progress, "the summary").await?;
            let s = ask(
                model,
                prompts::summary(&excerpts_for(&excerpts, &points), &points),
                "summary",
                prompts::summary_schema(),
                1800,
                content::parse_summary,
            )
            .await?;
            made.items = 1 + s.points.len();
            made.body = json::to_string(&s);
        }
        "notes" => {
            let points = basis(model, &excerpts, &every, progress, "the notes").await?;
            let n = ask(
                model,
                prompts::notes(&excerpts_for(&excerpts, &points), &points),
                "notes",
                prompts::notes_schema(),
                2500,
                content::parse_notes,
            )
            .await?;
            made.items = n.sections.len();
            made.body = json::to_string(&n);
        }
        "mindmap" => {
            let points = basis(model, &excerpts, &every, progress, "the mind map").await?;
            let title = sets::info_any(&job.set_id)
                .await
                .ok()
                .flatten()
                .map(|s| s.title)
                .unwrap_or_default();
            let mut map: MindNode = ask(
                model,
                prompts::mindmap(&title, &excerpts_for(&excerpts, &points), &points),
                "mindmap",
                prompts::mindmap_schema(),
                2000,
                content::parse_mindmap,
            )
            .await?;
            // A long document that came out as a stub is asked once more; the fuller map is kept.
            if windows.len() > 1 && map.count() < THIN_MAP {
                let again = ask(
                    model,
                    prompts::mindmap(&title, &excerpts_for(&excerpts, &points), &points),
                    "mindmap",
                    prompts::mindmap_schema(),
                    2000,
                    content::parse_mindmap,
                )
                .await;
                if let Ok(other) = again
                    && other.count() > map.count()
                {
                    map = other;
                }
            }
            made.items = map.count();
            made.body = json::to_string(&map);
        }
        other => return Err(format!("Folio cannot make a {other}")),
    }
    Ok(made)
}

/// The excerpts a writing prompt shows: all of a short source (the points are empty), none of a long one.
fn excerpts_for(excerpts: &[Excerpt], points: &[String]) -> Vec<Excerpt> {
    if points.is_empty() {
        excerpts.to_vec()
    } else {
        Vec::new()
    }
}

/// Most questions asked of one window of a source when writing an exam.
const EXAM_PER_WINDOW: usize = 4;

/// Writes the questions of one exam, new each time: the text of each set is shuffled before it is cut into windows, so
/// the windows read, and the questions asked of them, differ from one attempt to the next. Each set gets a share of the
/// questions in proportion to how much text it has.
///
/// # Errors
/// With the reason no question could be written: no readable text, no model, or nothing the sources back.
pub async fn exam(
    model: &dyn Model,
    job: &ExamJob,
    seed: u64,
    progress: &mut Progress,
) -> Result<Vec<Snap>, String> {
    use folio_core::exam::{Rng, shuffle};

    let mut rng = Rng::new(seed);
    let mut sets_chunks = Vec::new();
    for id in &job.spec.sets {
        let Some(info) = sets::info(&job.owner, id)
            .await
            .map_err(|e| e.to_string())?
        else {
            continue;
        };
        let chunks = sources::chunks(id, &[]).await.map_err(|e| e.to_string())?;
        if !chunks.is_empty() {
            sets_chunks.push((id.clone(), info.title, chunks));
        }
    }
    if sets_chunks.is_empty() {
        return Err("These sets have no readable text to write questions from.".to_string());
    }
    let want = job.spec.count as usize;
    let weights: Vec<usize> = sets_chunks
        .iter()
        .map(|(_, _, c)| c.iter().map(|k| k.content.chars().count()).sum())
        .collect();
    let all: usize = weights.iter().sum::<usize>().max(1);
    let mut shares: Vec<usize> = weights
        .iter()
        .map(|w| (want * w).div_ceil(all).max(1))
        .collect();
    // The rounding up may have asked for more than was wanted; the merge below keeps only `want`.
    for n in &mut shares {
        *n = (*n).min(MAX_ITEMS);
    }

    // Plan the windows first, so the bar knows how long it is.
    let mut plan = Vec::new();
    for ((set_id, title, chunks), share) in sets_chunks.iter().zip(&shares) {
        let mut chunks = chunks.clone();
        shuffle(&mut chunks, &mut rng);
        let excerpts = excerpts_of(&chunks);
        let windows = windows_of(&excerpts);
        let needed = share
            .div_ceil(EXAM_PER_WINDOW)
            .clamp(1, windows.len().max(1));
        let each = share.div_ceil(needed).max(2);
        for w in windows.into_iter().take(needed) {
            plan.push((
                set_id.clone(),
                title.clone(),
                w.to_vec(),
                each,
                chunks.clone(),
            ));
        }
    }
    progress.plan(plan.len(), "Writing questions").await;
    let mut parts: Vec<Vec<Snap>> = Vec::new();
    let mut first_error = None;
    let answers = across(
        plan.iter().collect(),
        lanes(),
        progress,
        "Writing questions",
        |(_, _, window, each, _)| {
            ask(
                model,
                prompts::exam_questions(window, *each, &job.spec.focus),
                "questions",
                prompts::questions_schema(),
                4500,
                move |raw| content::parse_questions(raw, window),
            )
        },
    )
    .await;
    for ((set_id, title, _, _, chunks), asked) in plan.iter().zip(answers) {
        match asked {
            Ok(p) => parts.push(
                p.items
                    .into_iter()
                    .map(|question| {
                        let chunk = chunks.iter().find(|c| c.id == question.chunk);
                        Snap {
                            set_id: set_id.clone(),
                            set: title.clone(),
                            source_id: chunk.map_or_else(String::new, |c| c.source_id.clone()),
                            source: chunk.map_or_else(String::new, |c| c.source.clone()),
                            question,
                        }
                    })
                    .collect(),
            ),
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    if parts.is_empty() {
        return Err(first_error.unwrap_or_else(|| NOTHING.to_string()));
    }
    // Interleave the windows, drop repeats, and mix the order.
    let mut snaps = merge_snaps(parts, want);
    if snaps.is_empty() {
        // Every window parsed, but nothing in them was backed: an exam with no questions is not an exam.
        return Err(NOTHING.to_string());
    }
    shuffle(&mut snaps, &mut rng);
    Ok(snaps)
}

fn merge_snaps(parts: Vec<Vec<Snap>>, max: usize) -> Vec<Snap> {
    let mut queues: Vec<std::collections::VecDeque<Snap>> =
        parts.into_iter().map(Into::into).collect();
    let mut out: Vec<Snap> = Vec::new();
    while out.len() < max && queues.iter().any(|q| !q.is_empty()) {
        for q in &mut queues {
            if out.len() >= max {
                break;
            }
            while let Some(next) = q.pop_front() {
                let key = next.question.question.trim().to_lowercase();
                if !out
                    .iter()
                    .any(|s| s.question.question.trim().to_lowercase() == key)
                {
                    out.push(next);
                    break;
                }
            }
        }
    }
    out
}
