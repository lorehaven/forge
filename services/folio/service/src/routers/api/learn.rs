//! Learning by being asked: quizzes, exams, and the chat with a set.

use folio_core::exam::{self, Rng};
use folio_core::wire::{AnswerForm, ChatForm, ExamForm, FinishForm, MarkForm};
use quench_http::prelude::{Json, Path, Response, get, http::StatusCode, post};

use super::authz::Access;
use super::{created, failed, forbidden, guard, missing, no_content, ok, problem};
use crate::store::quiz::{self, Snap};
use crate::store::{sets, sources};
use crate::worker;
use crate::{chat, models};

/// Fewest and most questions in an exam.
const EXAM_MIN: u32 = 3;
const EXAM_MAX: u32 = 100;

fn seed() -> u64 {
    u64::try_from(quench_core::time::Time::now().timestamp_millis()).unwrap_or(1)
}

/// Starts a quiz on the questions of a quiz material, in a random order.
#[post("/api/v1/sets/{set}/materials/{material}/attempts")]
pub async fn start_quiz(access: Access, Path((set, material)): Path<(String, String)>) -> Response {
    if let Err(r) = guard(&access, &set, false).await {
        return r;
    }
    let entries = match quiz::of_material(&set, &material).await {
        Ok(e) => e,
        Err(e) => return failed(&e),
    };
    let mut snaps: Vec<Snap> = entries.into_iter().map(|e| e.snap).collect();
    exam::shuffle(&mut snaps, &mut Rng::new(seed()));
    let title = match sets::info(access.who(), &set).await {
        Ok(Some(info)) => format!("Quiz: {}", info.title),
        _ => "Quiz".to_string(),
    };
    match quiz::start(access.who(), "quiz", &title, &set, &snaps, 0).await {
        Ok(a) => created(&quiz::view(&a)),
        Err(e) => failed(&e),
    }
}

/// Starts an exam: questions written anew from the documents of one or more sets, answers hidden until it is finished.
/// Needs `write`.
#[post("/api/v1/exams")]
pub async fn start_exam(access: Access, Json(form): Json<ExamForm>) -> Response {
    // Writing an exam costs the models' time, so it takes the grant that makes materials, not the one that only studies.
    if !access.can_write() {
        return forbidden();
    }
    if form.sets.is_empty() {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Choose at least one set.",
            "sets",
        );
    }
    if !(EXAM_MIN..=EXAM_MAX).contains(&form.count) {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("An exam has {EXAM_MIN} to {EXAM_MAX} questions."),
            "count",
        );
    }
    let owner = access.who();
    let mut titles = Vec::new();
    for id in &form.sets {
        match sets::info(owner, id).await {
            Ok(Some(info)) => titles.push(info.title),
            Ok(None) => return missing("set"),
            Err(e) => return failed(&e),
        }
    }
    for id in &form.sets {
        match sources::chunk_counts(id).await {
            Ok((0, _)) => {
                return problem(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "These sets have no readable documents yet.",
                    "sets",
                );
            }
            Ok(_) => {}
            Err(e) => return failed(&e),
        }
    }
    let focus = if form.focus_weak {
        quiz::weak_topics(owner).await.unwrap_or_default()
    } else {
        Vec::new()
    };
    let title = match titles.as_slice() {
        [one] => format!("Exam: {one}"),
        many => format!("Exam: {} sets", many.len()),
    };
    let limit = form.minutes.saturating_mul(60);
    let single = if form.sets.len() == 1 {
        form.sets[0].as_str()
    } else {
        ""
    };
    let spec = quiz::Spec {
        sets: form.sets.clone(),
        count: form.count,
        focus,
    };
    match quiz::queue_exam(owner, &title, single, &spec, limit).await {
        Ok(a) => {
            worker::wake();
            created(&quiz::view(&a))
        }
        Err(e) => failed(&e),
    }
}

/// The attempts so far, the latest first.
#[get("/api/v1/attempts")]
pub async fn attempts(access: Access) -> Response {
    if !access.can_read() {
        return forbidden();
    }
    match quiz::history(access.who()).await {
        Ok(list) => ok(&list),
        Err(e) => failed(&e),
    }
}

/// An attempt, to take or to resume.
#[get("/api/v1/attempts/{attempt}")]
pub async fn attempt(access: Access, Path(id): Path<String>) -> Response {
    if !access.can_read() {
        return forbidden();
    }
    match quiz::get(access.who(), &id).await {
        Ok(Some(a)) => ok(&quiz::view(&a)),
        Ok(None) => missing("attempt"),
        Err(e) => failed(&e),
    }
}

/// An answer. A quiz answers back with the right one; an exam with nothing.
#[post("/api/v1/attempts/{attempt}/answer")]
pub async fn answer(
    access: Access,
    Path(id): Path<String>,
    Json(form): Json<AnswerForm>,
) -> Response {
    if !access.can_read() {
        return forbidden();
    }
    match quiz::answer(access.who(), &id, &form).await {
        Ok(Some(mut v)) => {
            // A short answer in a quiz is marked at once by the model; the student can still overrule it.
            if form.correct.is_none()
                && let Some(model) = crate::models::get()
                && let Some((_, mark)) = crate::generate::mark_short_answers(
                    model.as_ref(),
                    access.who(),
                    &id,
                    Some(form.position),
                )
                .await
                .into_iter()
                .next()
            {
                v.correct = Some(mark.right);
                v.feedback = mark.feedback;
            }
            ok(&v)
        }
        Ok(None) => missing("attempt"),
        Err(e) => failed(&e),
    }
}

/// A person's mark for a short answer.
#[post("/api/v1/attempts/{attempt}/mark")]
pub async fn mark(access: Access, Path(id): Path<String>, Json(form): Json<MarkForm>) -> Response {
    if !access.can_read() {
        return forbidden();
    }
    match quiz::mark(access.who(), &id, &form).await {
        Ok(Some(_)) => no_content(),
        Ok(None) => missing("attempt"),
        Err(e) => failed(&e),
    }
}

/// Ends an attempt and reports it.
#[post("/api/v1/attempts/{attempt}/finish")]
pub async fn finish(
    access: Access,
    Path(id): Path<String>,
    Json(form): Json<FinishForm>,
) -> Response {
    if !access.can_read() {
        return forbidden();
    }
    // The short answers of an exam are marked when it ends, by the model; a student's own mark stays.
    if let Some(model) = crate::models::get() {
        crate::generate::mark_short_answers(model.as_ref(), access.who(), &id, None).await;
    }
    match quiz::finish(access.who(), &id, form.used).await {
        Ok(Some(r)) => ok(&r),
        Ok(None) => missing("attempt"),
        Err(e) => failed(&e),
    }
}

/// The report of an attempt.
#[get("/api/v1/attempts/{attempt}/report")]
pub async fn report(access: Access, Path(id): Path<String>) -> Response {
    if !access.can_read() {
        return forbidden();
    }
    match quiz::report(access.who(), &id).await {
        Ok(Some(r)) => ok(&r),
        Ok(None) => missing("attempt"),
        Err(e) => failed(&e),
    }
}

/// Asks the set a question.
#[post("/api/v1/sets/{set}/chat")]
pub async fn ask(access: Access, Path(set): Path<String>, Json(form): Json<ChatForm>) -> Response {
    if let Err(r) = guard(&access, &set, false).await {
        return r;
    }
    let model = match models::require() {
        Ok(m) => m,
        Err(e) => return problem(StatusCode::SERVICE_UNAVAILABLE, &e, ""),
    };
    match chat::answer(model.as_ref(), &set, &form).await {
        Ok(a) => ok(&a),
        Err(e) => problem(StatusCode::BAD_GATEWAY, &e, ""),
    }
}

pub fn register_routes() {
    let _ = start_quiz as fn(_, _) -> _;
    let _ = start_exam as fn(_, _) -> _;
    let _ = attempts as fn(_) -> _;
    let _ = attempt as fn(_, _) -> _;
    let _ = answer as fn(_, _, _) -> _;
    let _ = mark as fn(_, _, _) -> _;
    let _ = finish as fn(_, _, _) -> _;
    let _ = report as fn(_, _) -> _;
    let _ = ask as fn(_, _, _) -> _;
}
