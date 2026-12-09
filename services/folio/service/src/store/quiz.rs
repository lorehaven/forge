//! Questions, and the quizzes and exams taken from them. An attempt keeps a snapshot of its questions, so its report
//! stays whole when the quiz is made again.

use folio_core::content::{Kind, Question};
use folio_core::exam;
use folio_core::wire::{
    AnswerForm, AnswerView, AttemptInfo, AttemptView, MarkForm, QuestionView, Report, ReviewItem,
    Verdict,
};
use quench_serde::{Deserialize, Serialize, json};

use super::{Result, StoreError, execute, new_id, now, query, query_opt, text, uint};

/// A question with where it is from, as an attempt keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Snap {
    pub question: Question,
    pub set_id: String,
    pub set: String,
    pub source_id: String,
    pub source: String,
}

/// A question in the pool an exam draws from.
#[derive(Clone, Debug)]
pub struct Entry {
    pub id: i64,
    pub snap: Snap,
}

const POOL: &str = "SELECT q.id, q.set_id, s.title AS set_title, q.data, COALESCE(src.id, '') AS source_id, COALESCE(src.name, '') AS source
    FROM {s}.questions q
    JOIN {s}.sets s ON s.id = q.set_id
    LEFT JOIN {s}.chunks k ON k.id = q.chunk_id
    LEFT JOIN {s}.sources src ON src.id = k.source_id";

fn entry_of(row: &quench_pg::Row) -> Option<Entry> {
    let question: Question = json::from_str(&text(row, "data")).ok()?;
    Some(Entry {
        id: row.get::<i64, _>("id").ok()?,
        snap: Snap {
            question,
            set_id: text(row, "set_id"),
            set: text(row, "set_title"),
            source_id: text(row, "source_id"),
            source: text(row, "source"),
        },
    })
}

/// The questions of a quiz material, in order.
///
/// # Errors
/// On a database failure.
pub async fn of_material(set_id: &str, material_id: &str) -> Result<Vec<Entry>> {
    let rows = query(
        &format!("{POOL} WHERE q.set_id = $1 AND q.material_id = $2 ORDER BY q.position"),
        &[&set_id, &material_id],
    )
    .await?;
    Ok(rows.iter().filter_map(entry_of).collect())
}

/// How a question is shown: the answer only when asked to.
#[must_use]
pub fn question_view(snap: &Snap, reveal: bool) -> QuestionView {
    let q = &snap.question;
    QuestionView {
        kind: q.kind,
        question: q.question.clone(),
        choices: q.choices.clone(),
        answer: reveal.then(|| q.answer_text()),
        explanation: reveal
            .then(|| q.explanation.clone())
            .filter(|e| !e.is_empty()),
        topic: q.topic.clone(),
        set: snap.set.clone(),
    }
}

/// The questions of a quiz material as the owner reads them, answers shown.
///
/// # Errors
/// On a database failure.
pub async fn browse(set_id: &str, material_id: &str) -> Result<Vec<QuestionView>> {
    Ok(of_material(set_id, material_id)
        .await?
        .iter()
        .map(|e| question_view(&e.snap, true))
        .collect())
}

// ---------------------------------------------------------------------------------------------
// Attempts
// ---------------------------------------------------------------------------------------------

/// An attempt as stored.
#[derive(Clone, Debug)]
pub struct Attempt {
    pub id: String,
    pub mode: String,
    pub title: String,
    pub set_id: String,
    pub questions: Vec<Snap>,
    pub answers: Vec<AnswerView>,
    pub limit: u32,
    pub used: u32,
    pub finished: String,
    /// `ready`, or for an exam being written `queued`, `running` or `failed`.
    pub status: String,
    pub error: String,
    pub progress: u32,
    pub step: String,
}

impl Attempt {
    fn answer_at(&self, position: u32) -> Option<&AnswerView> {
        self.answers.iter().find(|a| a.position == position)
    }

    /// Whether the person was right at `position`: unanswered counts as wrong, an unmarked short answer as not known.
    fn verdict_at(&self, position: u32) -> Option<bool> {
        let snap = self.questions.get(position as usize)?;
        self.answer_at(position)
            .map_or(Some(false), |a| match snap.question.kind {
                Kind::Short if a.given.trim().is_empty() => Some(false),
                Kind::Short => a.correct,
                _ => snap.question.is_correct(&a.given),
            })
    }

    const fn is_finished(&self) -> bool {
        !self.finished.is_empty()
    }

    fn is_ready(&self) -> bool {
        self.status == "ready"
    }
}

fn attempt_of(row: &quench_pg::Row) -> Attempt {
    Attempt {
        id: text(row, "id"),
        mode: text(row, "mode"),
        title: text(row, "title"),
        set_id: text(row, "set_id"),
        questions: json::from_str(&text(row, "questions")).unwrap_or_default(),
        answers: json::from_str(&text(row, "answers")).unwrap_or_default(),
        limit: uint(row, "limit_seconds"),
        used: uint(row, "used_seconds"),
        finished: text(row, "finished_at"),
        status: text(row, "status"),
        error: text(row, "error"),
        progress: uint(row, "progress"),
        step: text(row, "step"),
    }
}

const ATTEMPT: &str =
    "SELECT id, mode, title, set_id, questions, answers, limit_seconds, used_seconds, finished_at,
    status, error, progress, step FROM {s}.attempts";

/// Starts an attempt at `snaps`; returns it.
///
/// # Errors
/// When there are no questions, or on a database failure.
pub async fn start(
    owner: &str,
    mode: &str,
    title: &str,
    set_id: &str,
    snaps: &[Snap],
    limit: u32,
) -> Result<Attempt> {
    if snaps.is_empty() {
        return Err(StoreError::invalid(
            "",
            "There are no questions to ask yet.",
        ));
    }
    let (id, at) = (new_id(), now());
    let questions = json::to_string(&snaps.to_vec());
    let limit = i32::try_from(limit).unwrap_or(0);
    execute(
        "INSERT INTO {s}.attempts (id, owner, mode, title, set_id, questions, limit_seconds, started_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        &[&id, &owner, &mode, &title, &set_id, &questions, &limit, &at],
    )
    .await?;
    Ok(get(owner, &id).await?.unwrap_or_else(|| Attempt {
        id,
        mode: mode.to_string(),
        title: title.to_string(),
        set_id: set_id.to_string(),
        questions: snaps.to_vec(),
        answers: Vec::new(),
        limit: 0,
        used: 0,
        finished: String::new(),
        status: "ready".to_string(),
        error: String::new(),
        progress: 0,
        step: String::new(),
    }))
}

/// What an exam is asked to be, kept with the attempt until the worker writes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Spec {
    pub sets: Vec<String>,
    pub count: u32,
    /// Topics to ask more about.
    pub focus: Vec<String>,
}

/// An exam waiting to be written; returns the attempt, with no questions yet.
///
/// # Errors
/// On a database failure.
pub async fn queue_exam(
    owner: &str,
    title: &str,
    set_id: &str,
    spec: &Spec,
    limit: u32,
) -> Result<Attempt> {
    let (id, at) = (new_id(), now());
    let (spec, limit) = (json::to_string(spec), i32::try_from(limit).unwrap_or(0));
    execute(
        "INSERT INTO {s}.attempts (id, owner, mode, title, set_id, questions, limit_seconds, started_at, status, spec)
         VALUES ($1, $2, 'exam', $3, $4, '[]', $5, $6, 'queued', $7)",
        &[&id, &owner, &title, &set_id, &limit, &at, &spec],
    )
    .await?;
    get(owner, &id)
        .await?
        .ok_or_else(|| StoreError::invalid("", "The exam could not be saved."))
}

/// An exam taken from the queue.
#[derive(Clone, Debug)]
pub struct ExamJob {
    pub id: String,
    pub owner: String,
    pub spec: Spec,
}

/// Takes the oldest exam waiting to be written, marking it as running.
///
/// # Errors
/// On a database failure.
pub async fn claim_exam() -> Result<Option<ExamJob>> {
    let Some(row) = query_opt(
        "UPDATE {s}.attempts SET status = 'running', progress = 0, step = ''
         WHERE id = (SELECT id FROM {s}.attempts WHERE status = 'queued' ORDER BY started_at LIMIT 1 FOR UPDATE SKIP LOCKED)
         RETURNING id, owner, spec",
        &[],
    )
    .await?
    else {
        return Ok(None);
    };
    Ok(Some(ExamJob {
        id: text(&row, "id"),
        owner: text(&row, "owner"),
        spec: json::from_str(&text(&row, "spec")).unwrap_or_default(),
    }))
}

/// Exams that were being written when the service stopped go back in the queue.
///
/// # Errors
/// On a database failure.
pub async fn reset_stale_exams() -> Result<u64> {
    execute("UPDATE {s}.attempts SET status = 'queued', progress = 0, step = '' WHERE status = 'running'", &[]).await
}

/// Records how far an exam is, in percent, and what is being done.
///
/// # Errors
/// On a database failure.
pub async fn exam_progress(id: &str, percent: u32, step: &str) -> Result<()> {
    let percent = i32::try_from(percent.min(99)).unwrap_or(0);
    execute(
        "UPDATE {s}.attempts SET progress = $2, step = $3 WHERE id = $1",
        &[&id, &percent, &step],
    )
    .await?;
    Ok(())
}

/// Puts the written questions in an exam and makes it ready to take; the clock starts when it is opened, so the time is
/// not spent waiting.
///
/// # Errors
/// On a database failure.
pub async fn fill_exam(id: &str, snaps: &[Snap]) -> Result<()> {
    let (questions, at) = (json::to_string(&snaps.to_vec()), now());
    execute(
        "UPDATE {s}.attempts SET questions = $2, status = 'ready', error = '', progress = 100, step = '', started_at = $3 WHERE id = $1",
        &[&id, &questions, &at],
    )
    .await?;
    Ok(())
}

/// The exam could not be written.
///
/// # Errors
/// On a database failure.
pub async fn fail_exam(id: &str, error: &str) -> Result<()> {
    let error: String = error.chars().take(400).collect();
    execute(
        "UPDATE {s}.attempts SET status = 'failed', error = $2, step = '' WHERE id = $1",
        &[&id, &error],
    )
    .await?;
    Ok(())
}

/// An attempt of `owner`.
///
/// # Errors
/// On a database failure.
pub async fn get(owner: &str, id: &str) -> Result<Option<Attempt>> {
    let row = query_opt(
        &format!("{ATTEMPT} WHERE id = $1 AND owner = $2"),
        &[&id, &owner],
    )
    .await?;
    Ok(row.as_ref().map(attempt_of))
}

/// The attempt as the person takes it. An exam keeps its answers hidden until it is finished; a quiz shows the answer of
/// each question that was answered.
#[must_use]
pub fn view(a: &Attempt) -> AttemptView {
    let finished = a.is_finished();
    let questions = a
        .questions
        .iter()
        .enumerate()
        .map(|(i, snap)| {
            let answered = a.answer_at(u32::try_from(i).unwrap_or(u32::MAX)).is_some();
            question_view(snap, finished || (a.mode == "quiz" && answered))
        })
        .collect();
    AttemptView {
        id: a.id.clone(),
        mode: a.mode.clone(),
        title: a.title.clone(),
        questions,
        limit: a.limit,
        used: a.used,
        answers: a.answers.clone(),
        finished,
        status: a.status.clone(),
        error: a.error.clone(),
        progress: a.progress,
        step: a.step.clone(),
        set_id: a.set_id.clone(),
    }
}

async fn save(a: &Attempt, finished: bool) -> Result<()> {
    let answers = json::to_string(&a.answers);
    let used = i32::try_from(a.used).unwrap_or(0);
    if finished {
        let at = now();
        execute(
            "UPDATE {s}.attempts SET answers = $2, used_seconds = $3, finished_at = COALESCE(finished_at, $4) WHERE id = $1",
            &[&a.id, &answers, &used, &at],
        )
        .await?;
    } else {
        execute(
            "UPDATE {s}.attempts SET answers = $2, used_seconds = $3 WHERE id = $1",
            &[&a.id, &answers, &used],
        )
        .await?;
    }
    Ok(())
}

/// Records an answer. A quiz answers at once with the right answer; an exam says nothing.
///
/// # Errors
/// When the attempt is finished or the position is not one of its questions, or on a database failure.
pub async fn answer(owner: &str, id: &str, form: &AnswerForm) -> Result<Option<Verdict>> {
    let Some(mut a) = get(owner, id).await? else {
        return Ok(None);
    };
    if a.is_finished() {
        return Err(StoreError::invalid("", "This attempt is finished."));
    }
    if !a.is_ready() {
        return Err(StoreError::invalid("", "This exam is still being written."));
    }
    let Some(snap) = a.questions.get(form.position as usize).cloned() else {
        return Err(StoreError::invalid(
            "position",
            "There is no such question.",
        ));
    };
    let given: String = form.given.chars().take(2000).collect();
    let correct = match snap.question.kind {
        Kind::Short => form.correct,
        _ => snap.question.is_correct(&given),
    };
    a.answers.retain(|x| x.position != form.position);
    a.answers.push(AnswerView {
        position: form.position,
        given,
        correct,
        feedback: String::new(),
    });
    a.answers.sort_by_key(|x| x.position);
    a.used = a.used.max(form.used);
    save(&a, false).await?;
    Ok(Some(if a.mode == "quiz" {
        Verdict {
            correct,
            answer: snap.question.answer_text(),
            explanation: snap.question.explanation,
            feedback: String::new(),
        }
    } else {
        Verdict::default()
    }))
}

/// A short answer waiting for its mark: what was asked, the answer the document gives, and what the student wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToMark {
    pub position: u32,
    pub question: String,
    pub reference: String,
    pub explanation: String,
    pub given: String,
}

/// The short answers of an attempt that were written and not marked yet (an exam's, when it ends; a quiz's, one at a time).
///
/// # Errors
/// On a database failure.
pub async fn to_mark(owner: &str, id: &str, only: Option<u32>) -> Result<Vec<ToMark>> {
    let Some(a) = get(owner, id).await? else {
        return Ok(Vec::new());
    };
    // In an exam nothing is shown until it ends: a lone answer is marked then, with the others.
    if only.is_some() && a.mode != "quiz" {
        return Ok(Vec::new());
    }
    Ok(a.answers
        .iter()
        .filter(|x| x.correct.is_none() && !x.given.trim().is_empty())
        .filter(|x| only.is_none_or(|p| p == x.position))
        .filter_map(|x| {
            let snap = a.questions.get(x.position as usize)?;
            (snap.question.kind == Kind::Short).then(|| ToMark {
                position: x.position,
                question: snap.question.question.clone(),
                reference: snap.question.answer_text(),
                explanation: snap.question.explanation.clone(),
                given: x.given.clone(),
            })
        })
        .collect())
}

/// Records what the marking model said about a short answer. A mark the person has already given by hand stays.
///
/// # Errors
/// On a database failure.
pub async fn record_mark(
    owner: &str,
    id: &str,
    position: u32,
    right: bool,
    feedback: &str,
) -> Result<()> {
    let Some(mut a) = get(owner, id).await? else {
        return Ok(());
    };
    if let Some(x) = a
        .answers
        .iter_mut()
        .find(|x| x.position == position && x.correct.is_none())
    {
        x.correct = Some(right);
        x.feedback = feedback.to_string();
        save(&a, a.is_finished()).await?;
    }
    Ok(())
}

/// A person's mark for a short answer, given after comparing it with the model answer.
///
/// # Errors
/// When there is no such question or it is not a short one, or on a database failure.
pub async fn mark(owner: &str, id: &str, form: &MarkForm) -> Result<Option<bool>> {
    let Some(mut a) = get(owner, id).await? else {
        return Ok(None);
    };
    let is_short = a
        .questions
        .get(form.position as usize)
        .is_some_and(|s| s.question.kind == Kind::Short);
    if !is_short {
        return Err(StoreError::invalid(
            "position",
            "Only a short answer is marked by hand.",
        ));
    }
    if let Some(x) = a.answers.iter_mut().find(|x| x.position == form.position) {
        x.correct = Some(form.correct);
    } else {
        a.answers.push(AnswerView {
            position: form.position,
            given: String::new(),
            correct: Some(form.correct),
            feedback: String::new(),
        });
        a.answers.sort_by_key(|x| x.position);
    }
    save(&a, a.is_finished()).await?;
    Ok(Some(true))
}

/// Ends the attempt (a second call changes nothing) and reports it.
///
/// # Errors
/// On a database failure.
pub async fn finish(owner: &str, id: &str, used: u32) -> Result<Option<Report>> {
    let Some(mut a) = get(owner, id).await? else {
        return Ok(None);
    };
    if !a.is_finished() && a.is_ready() {
        a.used = a.used.max(used);
        save(&a, true).await?;
    }
    report(owner, id).await
}

/// How an attempt went.
///
/// # Errors
/// On a database failure.
pub async fn report(owner: &str, id: &str) -> Result<Option<Report>> {
    let Some(a) = get(owner, id).await? else {
        return Ok(None);
    };
    Ok(Some(report_of(&a)))
}

/// The report of an attempt.
#[must_use]
pub fn report_of(a: &Attempt) -> Report {
    let mut items = Vec::new();
    let mut marked: Vec<(String, bool)> = Vec::new();
    let (mut correct, mut unmarked) = (0, 0);
    for (i, snap) in a.questions.iter().enumerate() {
        let position = u32::try_from(i).unwrap_or(u32::MAX);
        let verdict = a.verdict_at(position);
        match verdict {
            Some(true) => correct += 1,
            None => unmarked += 1,
            Some(false) => {}
        }
        if let Some(v) = verdict {
            marked.push((snap.question.topic.clone(), v));
        }
        items.push(ReviewItem {
            position,
            question: question_view(snap, true),
            given: a
                .answer_at(position)
                .map(|x| x.given.clone())
                .unwrap_or_default(),
            correct: verdict,
            feedback: a
                .answer_at(position)
                .map(|x| x.feedback.clone())
                .unwrap_or_default(),
            locator: snap.question.locator.clone(),
            source: snap.source.clone(),
            set_id: snap.set_id.clone(),
            source_id: snap.source_id.clone(),
        });
    }
    Report {
        id: a.id.clone(),
        mode: a.mode.clone(),
        title: a.title.clone(),
        total: u32::try_from(a.questions.len()).unwrap_or(u32::MAX),
        correct,
        unmarked,
        seconds: a.used,
        topics: exam::topic_scores(&marked),
        items,
        finished: a.finished.clone(),
    }
}

/// The attempts of `owner`, the latest first.
///
/// # Errors
/// On a database failure.
pub async fn history(owner: &str) -> Result<Vec<AttemptInfo>> {
    let rows = query(
        &format!("{ATTEMPT} WHERE owner = $1 ORDER BY started_at DESC LIMIT 100"),
        &[&owner],
    )
    .await?;
    Ok(rows
        .iter()
        .map(attempt_of)
        .map(|a| {
            let r = report_of(&a);
            AttemptInfo {
                id: a.id.clone(),
                mode: a.mode.clone(),
                title: a.title.clone(),
                total: r.total,
                correct: r.correct,
                open: !a.is_finished(),
                status: a.status.clone(),
                set_id: a.set_id.clone(),
                finished: a.finished,
            }
        })
        .collect())
}

/// The topics `owner` does badly in, from their last twenty finished attempts.
///
/// # Errors
/// On a database failure.
pub async fn weak_topics(owner: &str) -> Result<Vec<String>> {
    let rows = query(
        &format!("{ATTEMPT} WHERE owner = $1 AND finished_at IS NOT NULL ORDER BY finished_at DESC LIMIT 20"),
        &[&owner],
    )
    .await?;
    let mut marked = Vec::new();
    for a in rows.iter().map(attempt_of) {
        for (i, snap) in a.questions.iter().enumerate() {
            if let Some(v) = a.verdict_at(u32::try_from(i).unwrap_or(u32::MAX)) {
                marked.push((snap.question.topic.clone(), v));
            }
        }
    }
    Ok(exam::weak(&exam::topic_scores(&marked)))
}

/// Removes every attempt of a person (their history of quizzes and exams).
///
/// # Errors
/// When the database fails.
pub async fn forget(owner: &str) -> Result<u64> {
    execute("DELETE FROM {s}.attempts WHERE owner = $1", &[&owner]).await
}
