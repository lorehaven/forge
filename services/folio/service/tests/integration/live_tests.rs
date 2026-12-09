//! Opt-in: the whole pipeline against the real models Switchboard runs, with a real document, and a report of what came
//! out. Skipped unless `FOLIO_TEST_LIVE_MODELS=1` (and the database is set); needs `GATEHOUSE_URL`,
//! `CLIENT_SECRET_FOLIO_SWITCHBOARD`, `SWITCHBOARD_URL` and `FOLIO_MODEL`. `FOLIO_LIVE_DOC` names the document (a PDF, Word,
//! PowerPoint, text or Markdown file; default `docs/guides/deployment.md` of the forge root). Run it with `-- --nocapture` to read the report.

use std::time::Instant;

use folio_core::wire::{AttemptView, ChatAnswer, ChatForm, ExamForm, MaterialInfo, SetDetail};
use folio_service::{models, worker};
use quench_http::http::StatusCode;

use super::support::{self, Api};

const OWNER: &str = "test-live";

fn read<T: quench_serde::Deserialize>(body: &str) -> T {
    quench_serde::json::from_str(body).unwrap_or_else(|e| panic!("{e}: {body}"))
}

#[tokio::main(flavor = "current_thread")]
async fn live() {
    let (Some(url), Ok("1")) = (
        support::url(),
        std::env::var("FOLIO_TEST_LIVE_MODELS")
            .as_deref()
            .map(str::trim)
            .map(|v| if v == "1" { "1" } else { "" })
            .map_err(|_| ()),
    ) else {
        println!("FOLIO_TEST_LIVE_MODELS is not 1 (or no database): skipping the live-model test");
        return;
    };
    support::connect(&url).await;
    models::init_from_env();
    assert!(
        models::get().is_some(),
        "the models are not set up: see the notes at the top of this file"
    );
    let api = Api::new(true).await;

    let path = std::env::var("FOLIO_LIVE_DOC")
        .unwrap_or_else(|_| "../../../docs/guides/deployment.md".to_string());
    let text = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let name = path.rsplit('/').next().unwrap_or("document.md").to_string();
    let mime = match name
        .rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .as_deref()
    {
        Some("pdf") => "application/pdf",
        Some("png") => "image/png",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("pptx") => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "text/markdown",
    };
    eprintln!("\n== document {name}: {} bytes", text.len());

    let (_, body) = api
        .post(
            OWNER,
            "/api/v1/sets",
            &folio_core::wire::SetForm {
                title: "Live run".into(),
                description: String::new(),
            },
        )
        .await;
    let set: folio_core::wire::SetInfo = read(&body);
    let sets = format!("/api/v1/sets/{}", set.id);
    let clock = Instant::now();
    let (status, body) = api.upload(OWNER, &set.id, &name, mime, &text).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(worker::read_one().await);
    let (_, body) = api.get(OWNER, &sets).await;
    let detail: SetDetail = read(&body);
    let (chunks, embedded) = folio_service::store::sources::chunk_counts(&set.id)
        .await
        .unwrap();
    eprintln!(
        "== read in {:.1}s: {} ({} chars), {chunks} chunks, {embedded} embedded",
        clock.elapsed().as_secs_f32(),
        detail.sources[0].status,
        detail.sources[0].chars
    );
    assert_eq!(detail.sources[0].status, "ready", "{:?}", detail.sources[0]);

    if std::env::var("FOLIO_LIVE_DIAG").is_ok() {
        diagnose(&set.id).await;
        return;
    }
    let (status, _) = api
        .post(
            OWNER,
            &format!("{sets}/generate"),
            &super::api_tests::serde_empty(),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    loop {
        let started = Instant::now();
        let (first, second) = tokio::join!(worker::make_one(), worker::make_one());
        if !first && !second {
            break;
        }
        let (_, body) = api.get(OWNER, &sets).await;
        let latest = read::<SetDetail>(&body)
            .materials
            .into_iter()
            .max_by_key(|m| m.updated.clone());
        if let Some(m) = latest {
            eprintln!(
                "== made {:<10} in {:>5.1}s",
                m.kind,
                started.elapsed().as_secs_f32()
            );
        }
    }
    let (_, body) = api.get(OWNER, &sets).await;
    let detail: SetDetail = read(&body);
    let mut failed = Vec::new();
    for m in &detail.materials {
        eprintln!(
            "   {:<10} {:<7} items {:>3} dropped {:>3} {}",
            m.kind, m.status, m.items, m.dropped, m.error
        );
        if m.status != "ready" {
            failed.push(m.kind.clone());
        }
    }
    let show = async |kind: &str, m: &MaterialInfo| {
        let (_, body) = api.get(OWNER, &format!("{sets}/materials/{}", m.id)).await;
        let body: folio_core::wire::MaterialBody = read(&body);
        eprintln!(
            "-- {kind}: {}",
            body.body
                .chars()
                .take(700)
                .collect::<String>()
                .replace('\n', " ")
        );
    };
    for m in detail
        .materials
        .iter()
        .filter(|m| m.status == "ready" && matches!(m.kind.as_str(), "summary" | "glossary"))
    {
        show(&m.kind, m).await;
    }
    if let Some(q) = detail
        .materials
        .iter()
        .find(|m| m.kind == "quiz" && m.status == "ready")
    {
        let (_, body) = api
            .get(OWNER, &format!("{sets}/materials/{}/questions", q.id))
            .await;
        let qs: Vec<folio_core::wire::QuestionView> = read(&body);
        for q in qs.iter().take(3) {
            eprintln!(
                "-- quiz [{:?}] {} -> {:?} ({})",
                q.kind, q.question, q.answer, q.topic
            );
        }
    }
    let (_, body) = api.get(OWNER, &format!("{sets}/cards")).await;
    let cards: Vec<folio_core::wire::CardView> = read(&body);
    for c in cards.iter().take(3) {
        eprintln!("-- card: {} => {}", c.front, c.back);
    }

    let clock = Instant::now();
    let (status, body) = api
        .post(
            OWNER,
            &format!("{sets}/chat"),
            &ChatForm {
                question: std::env::var("FOLIO_LIVE_QUESTION")
                    .unwrap_or_else(|_| "What does this document describe?".into()),
                history: vec![],
            },
        )
        .await;
    if status == StatusCode::OK {
        let a: ChatAnswer = read(&body);
        eprintln!(
            "== chat in {:.1}s: {} [{} citations]",
            clock.elapsed().as_secs_f32(),
            a.answer
                .chars()
                .take(400)
                .collect::<String>()
                .replace('\n', " "),
            a.citations.len()
        );
    } else {
        eprintln!("== chat failed: {status} {body}");
        failed.push("chat".to_string());
    }

    let clock = Instant::now();
    let (_, body) = api
        .post(
            OWNER,
            "/api/v1/exams",
            &ExamForm {
                sets: vec![set.id.clone()],
                count: std::env::var("FOLIO_LIVE_EXAM_COUNT")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(8),
                minutes: 10,
                focus_weak: false,
            },
        )
        .await;
    let queued: AttemptView = read(&body);
    assert!(worker::exam_one().await);
    let (_, body) = api
        .get(OWNER, &format!("/api/v1/attempts/{}", queued.id))
        .await;
    let exam: AttemptView = read(&body);
    eprintln!(
        "== exam {} in {:.1}s: {} questions {}",
        exam.status,
        clock.elapsed().as_secs_f32(),
        exam.questions.len(),
        exam.error
    );
    for q in exam.questions.iter().take(3) {
        eprintln!("-- exam [{:?}] {}", q.kind, q.question);
    }
    if exam.status != "ready" || exam.questions.is_empty() {
        failed.push("exam".to_string());
    }

    folio_service::store::quiz::forget(OWNER).await.unwrap();
    let _ = api.delete(OWNER, &sets).await;
    assert!(
        failed.is_empty(),
        "these did not work with the real models: {failed:?}"
    );
}

#[quench_test::test]
fn the_pipeline_with_the_real_models() {
    live();
}

/// Why items are dropped: for some windows, what the model wrote for flashcards, and how well the excerpt it named, and the
/// best excerpt of the window, back the answer.
async fn diagnose(set: &str) {
    use folio_core::{prompts, text::support};
    let chunks = folio_service::store::sources::chunks(set, &[])
        .await
        .unwrap();
    let excerpts = folio_service::generate::excerpts_of(&chunks);
    let windows = folio_service::generate::windows_of(&excerpts);
    eprintln!("== {} windows", windows.len());
    let model = models::require().unwrap();
    if std::env::var("FOLIO_LIVE_DIAG").as_deref() == Ok("bench") {
        // How the engine scales with requests in flight: the same 24 flashcard windows, L at a time.
        let picked: Vec<_> = windows
            .iter()
            .step_by((windows.len() / 24).max(1))
            .take(24)
            .collect();
        for lanes in [1_usize, 3, 6, 12] {
            let started = Instant::now();
            let mut tokens = 0_usize;
            for group in picked.chunks(lanes) {
                let got = quench_core::future::join_all(group.iter().map(|w| {
                    let (system, user) = prompts::flashcards(w, 4);
                    let model = model.clone();
                    async move {
                        model
                            .json(
                                &system,
                                &user,
                                "flashcards",
                                prompts::flashcards_schema(),
                                3500,
                            )
                            .await
                            .unwrap_or_default()
                    }
                }))
                .await;
                tokens += got.iter().map(String::len).sum::<usize>();
            }
            eprintln!(
                "-- bench lanes {lanes:>2}: {:>6.1}s for {} windows, {} chars written",
                started.elapsed().as_secs_f32(),
                picked.len(),
                tokens
            );
        }
        return;
    }
    let step = (windows.len()
        / std::env::var("FOLIO_LIVE_WINDOWS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(4))
    .max(1);
    for (n, w) in windows.iter().enumerate().step_by(step).take(
        std::env::var("FOLIO_LIVE_WINDOWS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(4),
    ) {
        if std::env::var("FOLIO_LIVE_DIAG").as_deref() == Ok("marks") {
            // Short questions of several windows; for each: the right answer, a paraphrase of it, a plausible wrong one that
            // keeps its words, and the right answer to another question. Marks that disagree with what was meant are listed.
            let (system, user) = prompts::questions(w, 8);
            let raw = model
                .json(
                    &system,
                    &user,
                    "questions",
                    prompts::questions_schema(),
                    4500,
                )
                .await
                .unwrap();
            let kept = folio_core::content::parse_questions(&raw, w).unwrap();
            for q in kept
                .items
                .iter()
                .filter(|q| q.kind == folio_core::content::Kind::Short)
            {
                let reference = q.answer_text();
                let ask = |what: &str| {
                    format!(
                        "Question: {}\nCorrect answer: {reference}\n\n{what} Reply with the answer text only, in the language of the question.",
                        q.question
                    )
                };
                let paraphrase = model
                    .chat(
                        "You write test answers for a marking exercise.",
                        &[(
                            "user".to_string(),
                            ask("Write the same answer in different words, as a student would."),
                        )],
                        400,
                    )
                    .await
                    .unwrap_or_default();
                let wrong = model.chat("You write test answers for a marking exercise.", &[("user".to_string(), ask("Write a plausible but WRONG answer: it must sound confident and reuse the words of the correct answer, but change one key fact (a name, a number, a cause, an opposite)."))], 400).await.unwrap_or_default();
                let other = kept
                    .items
                    .iter()
                    .find(|o| o.question != q.question)
                    .map(folio_core::content::Question::answer_text)
                    .unwrap_or_default();
                for (label, expect, given) in [
                    ("exact", true, reference.clone()),
                    ("paraphrase", true, paraphrase),
                    ("plausible-wrong", false, wrong),
                    ("other-question", false, other),
                ] {
                    if given.trim().is_empty() {
                        continue;
                    }
                    let t = folio_service::store::quiz::ToMark {
                        position: 0,
                        question: q.question.clone(),
                        reference: reference.clone(),
                        explanation: q.explanation.clone(),
                        given: given.clone(),
                    };
                    let mark = folio_service::generate::grade(model.as_ref(), &t).await;
                    let got = mark.as_ref().map(|m| m.right);
                    eprintln!(
                        "-- marks {} {label:<16} expected {expect:<5} got {got:?}",
                        if got == Some(expect) { "ok " } else { "BAD" }
                    );
                    if got != Some(expect) {
                        eprintln!(
                            "   Q: {}\n   REF: {reference}\n   GIVEN: {given}\n   SAID: {}",
                            q.question,
                            mark.map(|m| m.feedback).unwrap_or_default()
                        );
                    }
                }
            }
            continue;
        }
        if std::env::var("FOLIO_LIVE_DIAG").as_deref() == Ok("mark") {
            let (system, user) = prompts::questions(w, 6);
            let raw = model
                .json(
                    &system,
                    &user,
                    "questions",
                    prompts::questions_schema(),
                    4500,
                )
                .await
                .unwrap();
            let kept = folio_core::content::parse_questions(&raw, w).unwrap();
            let shorts: Vec<_> = kept
                .items
                .iter()
                .filter(|q| q.kind == folio_core::content::Kind::Short)
                .collect();
            for (k, q) in shorts.iter().enumerate() {
                let reference = q.answer_text();
                let half: String = reference
                    .split_whitespace()
                    .take(reference.split_whitespace().count() / 3 + 1)
                    .collect::<Vec<_>>()
                    .join(" ");
                let other = shorts[(k + 1) % shorts.len()].answer_text();
                for (label, given) in [
                    ("exact", reference.clone()),
                    ("first third", half),
                    ("another question's answer", other),
                    ("blank-ish", "nie wiem".to_string()),
                ] {
                    let t = folio_service::store::quiz::ToMark {
                        position: 0,
                        question: q.question.clone(),
                        reference: reference.clone(),
                        explanation: q.explanation.clone(),
                        given,
                    };
                    let mark = folio_service::generate::grade(model.as_ref(), &t).await;
                    eprintln!(
                        "-- mark [{label}] right={:?} :: {} :: Q: {}",
                        mark.as_ref().map(|m| m.right),
                        mark.map(|m| m.feedback).unwrap_or_default(),
                        q.question.chars().take(80).collect::<String>()
                    );
                }
            }
            continue;
        }
        if std::env::var("FOLIO_LIVE_DIAG").as_deref() == Ok("quiz") {
            let (system, user) = prompts::questions(w, 4);
            let raw = model
                .json(
                    &system,
                    &user,
                    "questions",
                    prompts::questions_schema(),
                    4500,
                )
                .await
                .unwrap();
            let kept = folio_core::content::parse_questions(&raw, w).unwrap();
            eprintln!(
                "-- quiz window {n}: kept {} dropped {}",
                kept.items.len(),
                kept.dropped
            );
            eprintln!(
                "   RAW {}",
                raw.chars()
                    .take(2500)
                    .collect::<String>()
                    .replace('\n', " ")
            );
            continue;
        }
        let (system, user) = prompts::flashcards(w, 6);
        let raw = model
            .json(
                &system,
                &user,
                "flashcards",
                prompts::flashcards_schema(),
                3500,
            )
            .await
            .unwrap();
        let v = quench_serde::json::parse(folio_core::text::json_object(&raw).unwrap()).unwrap();
        if std::env::var("FOLIO_LIVE_SHOW").is_ok() {
            eprintln!(
                "-- TEXT {}",
                w[1.min(w.len() - 1)]
                    .text
                    .chars()
                    .take(700)
                    .collect::<String>()
                    .replace('\n', " ")
            );
        }
        eprintln!(
            "-- window {n}: {} excerpts, {} chars",
            w.len(),
            w.iter().map(|e| e.text.chars().count()).sum::<usize>()
        );
        for c in v
            .get("cards")
            .and_then(quench_serde::Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            let back = c
                .get("back")
                .and_then(|b| b.as_str())
                .unwrap_or_default()
                .to_string();
            let named = c
                .get("ref")
                .and_then(quench_serde::Value::as_u64)
                .unwrap_or(0) as usize;
            let cited = named
                .checked_sub(1)
                .and_then(|i| w.get(i))
                .map_or(-1.0, |e| support(&back, &e.text));
            let (best_at, best) = w
                .iter()
                .enumerate()
                .map(|(i, e)| (i + 1, support(&back, &e.text)))
                .fold((0, -1.0), |a, b| if b.1 > a.1 { b } else { a });
            eprintln!(
                "   ref {named:>2} cited {cited:>5.2} | best {best_at:>2} {best:>5.2} | {}",
                back.chars().take(90).collect::<String>().replace('\n', " ")
            );
        }
    }
}
