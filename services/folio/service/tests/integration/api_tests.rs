//! The API against a real Postgres, with a fake model: sets, sources, every kind of material, studying, quizzes, exams,
//! the chat, sharing, and who may see what. One runtime and one store for all of it, since the store is shared by
//! the process.

use std::fmt::Write as _;
use std::sync::Arc;

use crate::fake::Fake;
use crate::support::{self, Api, read};
use folio_core::content::MindNode;
use folio_core::wire::{
    AnswerForm, AttemptInfo, AttemptView, CardForm, CardView, ChatAnswer, ChatForm, ChatTurn,
    Copied, ExamForm, FinishForm, MarkForm, MaterialBody, MaterialInfo, MaterialRequest, Me,
    Problem, QuestionView, Queue, Report, ReviewForm, Reviewed, SetDetail, SetForm, SetInfo,
    ShareInfo, SharedSet, SourceForm, SourceInfo, SourceText, Verdict,
};
use folio_service::{models, store, worker};
use quench_http::http::{Method, StatusCode};

const CELLS: &str = "# Cells\n\nMitochondria produce ATP through oxidative phosphorylation in the inner membrane. \
Ribosomes assemble proteins from amino acids following the sequence carried by messenger RNA. \
The nucleus stores the genome of the cell and controls its activity.\n\n\
# Energy\n\nPhotosynthesis converts light energy into chemical energy stored in glucose. \
Cellular respiration releases the energy of glucose to make ATP for the cell. \
Enzymes speed up the chemical reactions of metabolism inside every living cell.\n";

const ENERGY: &str = "# Plate tectonics\n\nThe lithosphere is broken into plates that drift on the soft asthenosphere below. \
Oceanic crust is created at mid-ocean ridges where magma rises and cools into new rock. \
Subduction zones pull old oceanic crust back into the mantle beneath another plate.\n\n\
# Volcanoes\n\nMagma that reaches the surface through a vent builds a volcano over thousands of years. \
Earthquakes happen when stress along a fault is released as seismic waves in the crust. \
Hot spots such as Hawaii form chains of islands as a plate moves over a fixed plume.\n";

const OWNER: &str = "test-alice";
const OTHER: &str = "test-bob";

async fn clean(api: &Api) {
    for who in [OWNER, OTHER] {
        let _ = store::quiz::forget(who).await;
        let (_, body) = api.get(who, "/api/v1/sets").await;
        if let Ok(sets) = quench_serde::json::from_str::<Vec<SetInfo>>(&body) {
            for s in sets {
                let _ = api.delete(who, &format!("/api/v1/sets/{}", s.id)).await;
            }
        }
    }
}

async fn new_set(api: &Api, who: &str, title: &str) -> SetInfo {
    let (status, body) = api
        .post(
            who,
            "/api/v1/sets",
            &SetForm {
                title: title.into(),
                description: "About cells".into(),
            },
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    read(&body)
}

/// Uploads the sample and has the worker read it.
async fn with_document(api: &Api, who: &str, title: &str) -> SetInfo {
    with_text(api, who, title, "cells.md", CELLS).await
}

async fn with_text(api: &Api, who: &str, title: &str, name: &str, text: &str) -> SetInfo {
    let set = new_set(api, who, title).await;
    let (status, body) = api
        .upload(who, &set.id, name, "text/markdown", text.as_bytes())
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(worker::read_one().await, "a source was waiting");
    let (_, body) = api.get(who, &format!("/api/v1/sets/{}", set.id)).await;
    let detail: SetDetail = read(&body);
    assert_eq!(detail.sources[0].status, "ready", "{:?}", detail.sources);
    set
}

async fn make(api: &Api, who: &str, set: &str, kind: &str, count: u32) -> MaterialInfo {
    let (status, body) = api
        .post(
            who,
            &format!("/api/v1/sets/{set}/materials"),
            &MaterialRequest {
                kind: kind.into(),
                count,
                sources: vec![],
            },
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let queued: MaterialInfo = read(&body);
    assert_eq!(queued.status, "queued");
    assert!(worker::make_one().await, "a material was waiting");
    let (_, body) = api
        .get(who, &format!("/api/v1/sets/{set}/materials/{}", queued.id))
        .await;
    let made: MaterialBody = read(&body);
    assert_eq!(made.info.status, "ready", "{:?}", made.info);
    made.info
}

async fn sets_and_sources(api: &Api, enforced: &Api) {
    let set = new_set(api, OWNER, "Biology").await;
    assert_eq!(
        (set.title.as_str(), set.sources, set.cards),
        ("Biology", 0, 0)
    );

    // A form that cannot be saved says which field.
    let (status, body) = api
        .post(
            OWNER,
            "/api/v1/sets",
            &SetForm {
                title: "  ".into(),
                description: String::new(),
            },
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read::<Problem>(&body).field, "title");

    let (status, _) = api
        .put(
            OWNER,
            &format!("/api/v1/sets/{}", set.id),
            &SetForm {
                title: "Biology 101".into(),
                description: String::new(),
            },
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, body) = api.get(OWNER, &format!("/api/v1/sets/{}", set.id)).await;
    assert_eq!(read::<SetDetail>(&body).info.title, "Biology 101");

    // Someone else's set does not exist for you.
    let (status, _) = api.get(OTHER, &format!("/api/v1/sets/{}", set.id)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, body) = api.get(OTHER, "/api/v1/sets").await;
    assert!(read::<Vec<SetInfo>>(&body).iter().all(|s| s.id != set.id));
    let (status, _) = api.delete(OTHER, &format!("/api/v1/sets/{}", set.id)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Grants: read looks, write changes, nothing at all is refused.
    let path = format!("/api/v1/sets/{}", set.id);
    let (status, _) = enforced
        .call(Method::GET, &path, Some((OWNER, "folio:read")), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = enforced
        .call(Method::DELETE, &path, Some((OWNER, "folio:read")), None)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = enforced
        .call(Method::GET, &path, Some((OWNER, "other:read")), None)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = enforced.call(Method::GET, "/api/v1/sets", None, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "nobody is not allowed");
    let (_, body) = enforced
        .call(Method::GET, "/api/v1/me", Some((OWNER, "folio:read")), None)
        .await;
    assert!(!read::<Me>(&body).write);

    // Sources: an upload, pasted text, a web address; bad ones are refused with a reason.
    let (status, body) = api
        .upload(
            OWNER,
            &set.id,
            "cells.md",
            "text/markdown",
            CELLS.as_bytes(),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let source: SourceInfo = read(&body);
    assert_eq!(
        (source.status.as_str(), source.kind.as_str(), source.size),
        ("queued", "file", CELLS.len() as u32)
    );
    let (status, _) = api
        .upload(OWNER, &set.id, "archive.zip", "application/zip", b"PK")
        .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let (status, _) = api
        .upload(OWNER, &set.id, "empty.md", "text/markdown", b"")
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let src = |kind: &str, value: &str| SourceForm {
        kind: kind.into(),
        name: String::new(),
        value: value.into(),
    };
    let (status, body) = api
        .post(
            OWNER,
            &format!("/api/v1/sets/{}/source-text", set.id),
            &src("url", "http://127.0.0.1:9/x"),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(read::<Problem>(&body).field, "value");
    let (status, _) = api
        .post(
            OWNER,
            &format!("/api/v1/sets/{}/source-text", set.id),
            &src("text", "short"),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = api
        .post(
            OWNER,
            &format!("/api/v1/sets/{}/source-text", set.id),
            &src("video", "x"),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, body) = api
        .post(OWNER, &format!("/api/v1/sets/{}/source-text", set.id), &src("text", "Notes on osmosis. Water moves across a membrane toward the higher concentration of solute."))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // The worker reads both, in order.
    assert!(worker::read_one().await && worker::read_one().await);
    assert!(!worker::read_one().await, "the queue is empty");
    let (_, body) = api.get(OWNER, &path).await;
    let detail: SetDetail = read(&body);
    assert_eq!(detail.info.sources, 2);
    assert!(
        detail
            .sources
            .iter()
            .all(|s| s.status == "ready" && s.chars > 50),
        "{:?}",
        detail.sources
    );
    let (chunks, embedded) = store::sources::chunk_counts(&set.id).await.unwrap();
    assert!(
        chunks >= 2 && embedded == chunks,
        "every chunk has a vector: {embedded}/{chunks}"
    );

    // The reader shows the passages with where they are.
    let (_, body) = api
        .get(OWNER, &format!("{path}/sources/{}/text", source.id))
        .await;
    let text: SourceText = read(&body);
    assert!(
        text.passages
            .iter()
            .any(|p| p.locator == "Cells" && p.text.contains("Mitochondria")),
        "{:?}",
        text.passages
    );
    assert!(text.passages.iter().any(|p| p.locator == "Energy"));

    // A source goes, its chunks with it.
    let (status, _) = api
        .delete(OWNER, &format!("{path}/sources/{}", detail.sources[1].id))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = api
        .delete(OWNER, &format!("{path}/sources/{}", detail.sources[1].id))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = api.delete(OWNER, &path).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = api.get(OWNER, &path).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

async fn materials_and_study(api: &Api) {
    let set = with_document(api, OWNER, "Cells").await;
    let path = format!("/api/v1/sets/{}", set.id);

    // Nothing to make from before a document is read.
    let empty = new_set(api, OWNER, "Empty").await;
    let (status, body) = api
        .post(
            OWNER,
            &format!("/api/v1/sets/{}/materials", empty.id),
            &MaterialRequest {
                kind: "summary".into(),
                count: 0,
                sources: vec![],
            },
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, _) = api
        .post(
            OWNER,
            &format!("{path}/materials"),
            &MaterialRequest {
                kind: "podcast".into(),
                count: 0,
                sources: vec![],
            },
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Summary: one only.
    let summary = make(api, OWNER, &set.id, "summary", 0).await;
    assert!(summary.items >= 2);
    let (_, body) = api
        .get(OWNER, &format!("{path}/materials/{}", summary.id))
        .await;
    let body: MaterialBody = read(&body);
    assert!(body.body.contains("overview"));
    let (status, _) = api
        .post(
            OWNER,
            &format!("{path}/materials"),
            &MaterialRequest {
                kind: "summary".into(),
                count: 0,
                sources: vec![],
            },
        )
        .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a second summary is refused"
    );

    let notes = make(api, OWNER, &set.id, "notes", 0).await;
    assert_eq!(notes.items, 1);
    let glossary = make(api, OWNER, &set.id, "glossary", 4).await;
    assert_eq!(glossary.items, 4, "{glossary:?}");
    let map = make(api, OWNER, &set.id, "mindmap", 0).await;
    let (_, body) = api
        .get(OWNER, &format!("{path}/materials/{}", map.id))
        .await;
    let root: MindNode = read(&read::<MaterialBody>(&body).body);
    assert_eq!((root.label.as_str(), root.children.len()), ("Cells", 2));

    // Flashcards, tied to where they came from.
    let cards_material = make(api, OWNER, &set.id, "flashcards", 5).await;
    assert_eq!(cards_material.items, 5);
    let (_, body) = api.get(OWNER, &format!("{path}/cards")).await;
    let cards: Vec<CardView> = read(&body);
    assert_eq!(cards.len(), 5);
    assert!(
        cards
            .iter()
            .all(|c| c.is_due && c.reps == 0 && c.due.is_empty()),
        "new cards are due"
    );
    assert!(
        cards
            .iter()
            .all(|c| c.source == "cells.md" && !c.locator.is_empty()),
        "{:?}",
        cards[0]
    );

    // Studying: a good answer moves a card a day on, an again keeps it due.
    let (_, body) = api.get(OWNER, &format!("{path}/study")).await;
    let queue: Queue = read(&body);
    assert_eq!((queue.cards.len(), queue.more), (5, 0));
    let first = &queue.cards[0];
    let (status, body) = api
        .post(
            OWNER,
            &format!("/api/v1/cards/{}/review", first.id),
            &ReviewForm { grade: 2 },
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(read::<Reviewed>(&body).interval, 1);
    let (_, body) = api
        .post(
            OWNER,
            &format!("/api/v1/cards/{}/review", queue.cards[1].id),
            &ReviewForm { grade: 0 },
        )
        .await;
    assert_eq!(read::<Reviewed>(&body).interval, 0);
    let (status, _) = api
        .post(
            OWNER,
            &format!("/api/v1/cards/{}/review", first.id),
            &ReviewForm { grade: 9 },
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, body) = api.get(OWNER, &format!("{path}/study")).await;
    let queue: Queue = read(&body);
    assert_eq!(
        queue.cards.len(),
        4,
        "the card answered well is not due until tomorrow"
    );
    let (_, body) = api.get(OWNER, "/api/v1/sets").await;
    let listed: Vec<SetInfo> = read(&body);
    assert_eq!(listed.iter().find(|s| s.id == set.id).unwrap().due, 4);

    // Someone else's card is not yours to review.
    let (status, _) = api
        .post(
            OTHER,
            &format!("/api/v1/cards/{}/review", first.id),
            &ReviewForm { grade: 2 },
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Hand-made and edited cards.
    let (status, body) = api
        .post(
            OWNER,
            &format!("{path}/cards"),
            &CardForm {
                front: "What is ATP?".into(),
                back: "Cell energy".into(),
            },
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let mine: CardView = read(&body);
    let (status, _) = api
        .put(
            OWNER,
            &format!("/api/v1/cards/{}", mine.id),
            &CardForm {
                front: "What is ATP?".into(),
                back: "The energy currency".into(),
            },
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = api
        .post(
            OWNER,
            &format!("{path}/cards"),
            &CardForm {
                front: String::new(),
                back: "x".into(),
            },
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = api
        .delete(OWNER, &format!("/api/v1/cards/{}", mine.id))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Making the flashcards again keeps the studied ones.
    let (status, _) = api
        .post(
            OWNER,
            &format!("{path}/materials/{}/regenerate", cards_material.id),
            &serde_empty(),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(worker::make_one().await);
    let (_, body) = api.get(OWNER, &format!("{path}/cards")).await;
    let cards: Vec<CardView> = read(&body);
    assert!(
        cards.iter().filter(|c| c.reps > 0 || c.lapses > 0).count() == 2,
        "the two studied cards stay: {cards:?}"
    );
    assert!(cards.len() >= 6, "and new ones are made beside them");

    // The material is a card set's: deleting it takes its cards.
    let (status, _) = api
        .delete(OWNER, &format!("{path}/materials/{}", cards_material.id))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, body) = api.get(OWNER, &format!("{path}/cards")).await;
    assert!(read::<Vec<CardView>>(&body).is_empty());
}

pub fn serde_empty() -> folio_core::wire::ShareInfo {
    folio_core::wire::ShareInfo::default()
}

async fn quizzes_and_exams(api: &Api, fake: &Fake) {
    let a = with_document(api, OWNER, "Cells quiz").await;
    let b = with_text(api, OWNER, "Earth quiz", "earth.md", ENERGY).await;
    let quiz_a = make(api, OWNER, &a.id, "quiz", 6).await;
    assert_eq!(quiz_a.items, 6, "{quiz_a:?}");
    let quiz_b = make(api, OWNER, &b.id, "quiz", 6).await;

    let (_, body) = api
        .get(
            OWNER,
            &format!("/api/v1/sets/{}/materials/{}/questions", a.id, quiz_a.id),
        )
        .await;
    let questions: Vec<QuestionView> = read(&body);
    assert_eq!(questions.len(), 6);
    assert!(
        questions.iter().all(|q| q.answer.is_some()),
        "the owner reads the answers"
    );

    // A quiz: answers shown as they are given.
    let (status, body) = api
        .post(
            OWNER,
            &format!("/api/v1/sets/{}/materials/{}/attempts", a.id, quiz_a.id),
            &serde_empty(),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let attempt: AttemptView = read(&body);
    assert_eq!(
        (
            attempt.mode.as_str(),
            attempt.questions.len(),
            attempt.finished
        ),
        ("quiz", 6, false)
    );
    assert!(
        attempt.questions.iter().all(|q| q.answer.is_none()),
        "the answers are not sent before they are given"
    );
    let path = format!("/api/v1/attempts/{}", attempt.id);
    let mut right = 0;
    for (i, q) in attempt.questions.iter().enumerate() {
        // The fake's right choice is the one that is not an invention; true/false is true; a short answer is marked by us.
        let given = match q.kind {
            folio_core::content::Kind::Choice => q
                .choices
                .iter()
                .position(|c| {
                    !c.contains("never says")
                        && !c.contains("unrelated")
                        && !c.contains("invention")
                })
                .unwrap()
                .to_string(),
            folio_core::content::Kind::TrueFalse => "true".to_string(),
            folio_core::content::Kind::Short => "my answer".to_string(),
        };
        let correct = (q.kind == folio_core::content::Kind::Short).then_some(true);
        let (status, body) = api
            .post(
                OWNER,
                &format!("{path}/answer"),
                &AnswerForm {
                    position: i as u32,
                    given,
                    correct,
                    used: 10 * (i as u32 + 1),
                },
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let verdict: Verdict = read(&body);
        assert_eq!(verdict.correct, Some(true), "{q:?} {verdict:?}");
        assert!(!verdict.answer.is_empty());
        right += 1;
    }
    // A short answer with no mark of the student's is marked by the model, and the quiz says why.
    let short = attempt
        .questions
        .iter()
        .position(|q| q.kind == folio_core::content::Kind::Short)
        .unwrap();
    let mut reference = String::new();
    for expected in [false, true] {
        let given = if expected {
            reference.clone()
        } else {
            "completely unrelated words".to_string()
        };
        let (status, body) = api
            .post(
                OWNER,
                &format!("{path}/answer"),
                &AnswerForm {
                    position: short as u32,
                    given,
                    correct: None,
                    used: 60,
                },
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let verdict: Verdict = read(&body);
        assert_eq!(verdict.correct, Some(expected), "{verdict:?}");
        assert!(!verdict.feedback.is_empty(), "the student is told why");
        reference = verdict.answer;
    }
    let (status, _) = api
        .post(
            OWNER,
            &format!("{path}/answer"),
            &AnswerForm {
                position: 99,
                ..AnswerForm::default()
            },
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, body) = api
        .post(OWNER, &format!("{path}/finish"), &FinishForm { used: 70 })
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let report: Report = read(&body);
    assert_eq!(
        (
            report.total,
            report.correct,
            report.unmarked,
            report.seconds
        ),
        (6, right, 0, 70)
    );
    assert!(report.topics.iter().all(|t| t.percent() == 100));
    let (status, _) = api
        .post(OWNER, &format!("{path}/answer"), &AnswerForm::default())
        .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a finished attempt takes no more answers"
    );
    let (_, body) = api.get(OWNER, &format!("{path}/report")).await;
    assert_eq!(read::<Report>(&body).correct, right);
    let (status, _) = api.get(OTHER, &path).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "someone else's attempt");

    // An exam over both sets: answers hidden, short answers marked afterwards, weak topics reported.
    let form = ExamForm {
        sets: vec![a.id.clone(), b.id.clone()],
        count: 8,
        minutes: 20,
        focus_weak: false,
    };
    let (status, body) = api.post(OWNER, "/api/v1/exams", &form).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let waiting: AttemptView = read(&body);
    assert_eq!(
        (waiting.status.as_str(), waiting.questions.len()),
        ("queued", 0),
        "an exam is written after it is asked for"
    );
    let (status, _) = api
        .post(
            OWNER,
            &format!("/api/v1/attempts/{}/answer", waiting.id),
            &AnswerForm::default(),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "nothing is answered before the questions are there"
    );
    fake.asked.lock().unwrap().clear();
    assert!(worker::exam_one().await, "an exam was waiting");
    assert!(!worker::exam_one().await);
    let written = fake
        .asked
        .lock()
        .unwrap()
        .iter()
        .filter(|(n, p)| n == "questions" && p.contains("written fresh"))
        .count();
    assert_eq!(
        written, 2,
        "the exam asked the model afresh, once for each set"
    );
    let (_, body) = api
        .get(OWNER, &format!("/api/v1/attempts/{}", waiting.id))
        .await;
    let exam: AttemptView = read(&body);
    assert_eq!((exam.status.as_str(), exam.progress), ("ready", 100));
    assert_eq!(
        (exam.mode.as_str(), exam.questions.len(), exam.limit),
        ("exam", 8, 1200)
    );
    let sets_in_exam: std::collections::BTreeSet<&str> =
        exam.questions.iter().map(|q| q.set.as_str()).collect();
    assert_eq!(sets_in_exam.len(), 2, "both sets are asked");
    let path = format!("/api/v1/attempts/{}", exam.id);
    for (i, q) in exam.questions.iter().enumerate() {
        let given = match q.kind {
            folio_core::content::Kind::Choice => "3".to_string(),
            folio_core::content::Kind::TrueFalse => "false".to_string(),
            folio_core::content::Kind::Short => "something".to_string(),
        };
        let (_, body) = api
            .post(
                OWNER,
                &format!("{path}/answer"),
                &AnswerForm {
                    position: i as u32,
                    given,
                    correct: None,
                    used: 5,
                },
            )
            .await;
        let v: Verdict = read(&body);
        assert!(
            v.answer.is_empty() && v.correct.is_none(),
            "an exam says nothing yet: {v:?}"
        );
    }
    let (_, body) = api.get(OWNER, &path).await;
    assert!(
        read::<AttemptView>(&body)
            .questions
            .iter()
            .all(|q| q.answer.is_none())
    );
    let (_, body) = api
        .post(OWNER, &format!("{path}/finish"), &FinishForm { used: 300 })
        .await;
    let report: Report = read(&body);
    assert_eq!(report.total, 8);
    let shorts = report
        .items
        .iter()
        .filter(|i| i.question.kind == folio_core::content::Kind::Short && !i.given.is_empty())
        .count();
    assert!(shorts > 0);
    assert_eq!(
        report.unmarked, 0,
        "the model marked the short answers when the exam ended"
    );
    assert!(
        report
            .items
            .iter()
            .filter(|i| i.question.kind == folio_core::content::Kind::Short && !i.given.is_empty())
            .all(|i| i.correct == Some(false) && !i.feedback.is_empty()),
        "\"something\" is not what the text says, and the student is told so"
    );
    assert!(
        report.items.iter().all(|i| i.question.answer.is_some()),
        "the finished report shows the answers"
    );
    assert!(
        report
            .items
            .iter()
            .any(|i| !i.locator.is_empty() && i.source == "cells.md"),
        "and where each came from"
    );
    let short_at = report
        .items
        .iter()
        .position(|i| i.question.kind == folio_core::content::Kind::Short && !i.given.is_empty())
        .unwrap();
    let (status, _) = api
        .post(
            OWNER,
            &format!("{path}/mark"),
            &MarkForm {
                position: short_at as u32,
                correct: true,
            },
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let long = report
        .items
        .iter()
        .position(|i| i.question.kind != folio_core::content::Kind::Short)
        .unwrap();
    let (status, _) = api
        .post(
            OWNER,
            &format!("{path}/mark"),
            &MarkForm {
                position: long as u32,
                correct: true,
            },
        )
        .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "only a short answer is marked by hand"
    );
    let (_, body) = api.get(OWNER, &format!("{path}/report")).await;
    let after: Report = read(&body);
    assert_eq!(after.unmarked, 0);
    assert_eq!(
        after.items[short_at].correct,
        Some(true),
        "the student's own mark overrules the model's"
    );
    assert_eq!(after.correct, report.correct + 1);

    // The attempts are listed, the latest first.
    let (_, body) = api.get(OWNER, "/api/v1/attempts").await;
    let history: Vec<AttemptInfo> = read(&body);
    assert!(
        history.len() >= 2
            && history.iter().any(|h| h.mode == "exam")
            && history.iter().any(|h| h.mode == "quiz")
            && history.iter().all(|h| !h.open)
    );
    assert!(history.iter().all(|h| h.status == "ready"));

    // Another exam is written anew, and can ask more about the weak topics; bad forms are refused.
    let (status, body) = api
        .post(
            OWNER,
            "/api/v1/exams",
            &ExamForm {
                focus_weak: true,
                ..form.clone()
            },
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let second: AttemptView = read(&body);
    fake.asked.lock().unwrap().clear();
    assert!(worker::exam_one().await);
    assert!(
        fake.asked
            .lock()
            .unwrap()
            .iter()
            .any(|(n, p)| n == "questions" && p.contains("ask more about these topics")),
        "the weak topics were passed on"
    );
    let (_, body) = api
        .get(OWNER, &format!("/api/v1/attempts/{}", second.id))
        .await;
    assert_eq!(read::<AttemptView>(&body).status, "ready");
    assert_ne!(second.id, exam.id);

    // An exam that cannot be written says so, and cannot be taken.
    *fake.garble_always.lock().unwrap() = Some("questions".to_string());
    let (_, body) = api.post(OWNER, "/api/v1/exams", &form).await;
    let doomed: AttemptView = read(&body);
    assert!(worker::exam_one().await);
    *fake.garble_always.lock().unwrap() = None;
    let (_, body) = api
        .get(OWNER, &format!("/api/v1/attempts/{}", doomed.id))
        .await;
    let doomed: AttemptView = read(&body);
    assert!(
        doomed.status == "failed" && !doomed.error.is_empty() && doomed.questions.is_empty(),
        "{doomed:?}"
    );
    let (_, body) = api.get(OWNER, "/api/v1/attempts").await;
    assert!(
        read::<Vec<AttemptInfo>>(&body)
            .iter()
            .any(|h| h.status == "failed")
    );
    for bad in [
        ExamForm {
            sets: vec![],
            ..form.clone()
        },
        ExamForm {
            count: 1,
            ..form.clone()
        },
        ExamForm {
            count: 500,
            ..form.clone()
        },
    ] {
        let (status, _) = api.post(OWNER, "/api/v1/exams", &bad).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    // Writing an exam takes `write`; a reader may study and take what exists, not have more written.
    let (status, _) = api
        .call(
            Method::POST,
            "/api/v1/exams",
            Some((OWNER, "folio:read")),
            Some((
                "application/json",
                quench_serde::json::to_string(&form).into_bytes(),
            )),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Someone else's sets do not exist for you.
    let (status, _) = api.post(OTHER, "/api/v1/exams", &form).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // A set with no readable document has nothing to ask about.
    let empty = new_set(api, OWNER, "Empty").await;
    let (status, _) = api
        .post(
            OWNER,
            "/api/v1/exams",
            &ExamForm {
                sets: vec![empty.id],
                ..form.clone()
            },
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let _ = quiz_b;
}

/// One request makes every kind of material, once the documents are read, and again on request, with progress on the way.
async fn generate_everything(api: &Api) {
    let set = new_set(api, OWNER, "Everything").await;
    let path = format!("/api/v1/sets/{}", set.id);
    let (status, _) = api
        .post(OWNER, &format!("{path}/generate"), &serde_empty())
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "no document yet");

    let (status, _) = api
        .upload(
            OWNER,
            &set.id,
            "cells.md",
            "text/markdown",
            CELLS.as_bytes(),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, body) = api
        .post(OWNER, &format!("{path}/generate"), &serde_empty())
        .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "asked for before the document is read: {body}"
    );
    let queued: Vec<MaterialInfo> = read(&body);
    let kinds: Vec<&str> = queued.iter().map(|m| m.kind.as_str()).collect();
    assert_eq!(queued.len(), 6, "{kinds:?}");
    for kind in [
        "summary",
        "notes",
        "flashcards",
        "quiz",
        "glossary",
        "mindmap",
    ] {
        assert!(kinds.contains(&kind), "{kind} in {kinds:?}");
    }
    assert!(queued.iter().all(|m| m.status == "queued"));
    assert!(
        !worker::make_one().await,
        "nothing is made while the document is still being read"
    );
    assert!(worker::read_one().await);
    let mut made = 0;
    while worker::make_one().await {
        made += 1;
    }
    assert_eq!(made, 6);
    let (_, body) = api.get(OWNER, &path).await;
    let detail: SetDetail = read(&body);
    assert!(
        detail
            .materials
            .iter()
            .all(|m| m.status == "ready" && m.progress == 100 && m.items > 0),
        "{:?}",
        detail.materials
    );

    // Asking again makes each again rather than adding more.
    let (status, body) = api
        .post(OWNER, &format!("{path}/generate"), &serde_empty())
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let again: Vec<MaterialInfo> = read(&body);
    assert!(
        again.len() == 6
            && again
                .iter()
                .all(|m| m.status == "queued" && m.progress == 0),
        "{again:?}"
    );
    while worker::make_one().await {}
    let (_, body) = api.get(OWNER, &path).await;
    assert_eq!(read::<SetDetail>(&body).materials.len(), 6);
    let (status, _) = api
        .post(OTHER, &format!("{path}/generate"), &serde_empty())
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// A document of many windows is read once for everything: each window is asked one prompt, every material is drawn from the
/// answers, all of the document is covered, and a regeneration soon after asks the model nothing more.
async fn a_long_document_is_read_in_one_pass(api: &Api, fake: &Arc<Fake>) {
    let set = new_set(api, OWNER, "A book").await;
    let path = format!("/api/v1/sets/{}", set.id);
    let mut text = String::from("# A book\n\n");
    for i in 0..80 {
        let _ = write!(
            text,
            "## Part {i}\n\nChapter{i} explains that principle{i} governs behaviour{i} in every system studied, and that the \
             measurement{i} of it needs instrument{i} and patience{i}. The same chapter{i} adds that variation{i} between \
             observers{i} is small when procedure{i} is followed, and large when procedure{i} is skipped by assistants{i}. \
             It closes by noting that replication{i} of the finding{i} has been done in laboratories{i} on several continents{i}, \
             which the author{i} takes as evidence{i} that the claim{i} holds in general and not only in one place{i}.\n\n"
        );
    }
    let (status, _) = api
        .upload(OWNER, &set.id, "book.md", "text/markdown", text.as_bytes())
        .await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(worker::read_one().await);
    fake.asked.lock().unwrap().clear();
    let (status, _) = api
        .post(OWNER, &format!("{path}/generate"), &serde_empty())
        .await;
    assert_eq!(status, StatusCode::CREATED);
    while worker::make_one().await {}
    let asked: Vec<String> = fake
        .asked
        .lock()
        .unwrap()
        .iter()
        .map(|(n, _)| n.clone())
        .collect();
    let count = |name: &str| asked.iter().filter(|n| *n == name).count();
    let windows = count("kit");
    assert!(windows > 6, "the book has many windows: {windows}");
    assert_eq!(
        (count("flashcards"), count("terms"), count("condense")),
        (0, 0, 0),
        "everything came out of the one pass: {asked:?}"
    );
    let (_, body) = api.get(OWNER, &path).await;
    let detail: SetDetail = read(&body);
    assert!(
        detail.materials.iter().all(|m| m.status == "ready"),
        "{:?}",
        detail.materials
    );
    let cards = detail
        .materials
        .iter()
        .find(|m| m.kind == "flashcards")
        .unwrap();
    assert!(cards.items >= 10, "{cards:?}");
    let (_, body) = api
        .get(OWNER, &format!("{path}/materials/{}", cards.id))
        .await;
    let body: MaterialBody = read(&body);
    let (_, list) = api.get(OWNER, &format!("{path}/cards")).await;
    let backs: String = read::<Vec<CardView>>(&list)
        .iter()
        .map(|c| c.back.clone())
        .collect();
    let _ = body;
    let index = |s: &str| {
        let at = backs.find(s);
        at.is_some()
    };
    assert!(
        index("Chapter0 ") || index("chapter0 ") || index("principle0 "),
        "the start of the book is covered"
    );
    assert!(
        (60..80).any(|i| backs.contains(&format!("principle{i} "))
            || backs.contains(&format!("chapter{i} "))
            || backs.contains(&format!("measurement{i} "))),
        "and its end"
    );
    // Asking again draws from the same pass: the model is not asked again.
    let before = fake.asked.lock().unwrap().len();
    let (status, _) = api
        .post(OWNER, &format!("{path}/generate"), &serde_empty())
        .await;
    assert_eq!(status, StatusCode::CREATED);
    while worker::make_one().await {}
    let new_kit = fake.asked.lock().unwrap()[before..]
        .iter()
        .filter(|(n, _)| n == "kit")
        .count();
    assert_eq!(new_kit, 0, "a regeneration reuses the pass");
}

/// A card the excerpt only half backs passes the word check and is rejected by the second look, which is counted.
async fn borderline_items_are_checked_by_the_model(api: &Api, fake: &Arc<Fake>) {
    let set = with_document(api, OWNER, "Borderline").await;
    *fake.weak_cards.lock().unwrap() = true;
    fake.asked.lock().unwrap().clear();
    let cards = make(api, OWNER, &set.id, "flashcards", 6).await;
    *fake.weak_cards.lock().unwrap() = false;
    let asked = fake
        .asked
        .lock()
        .unwrap()
        .iter()
        .filter(|(n, _)| n == "verify")
        .count();
    assert_eq!(asked, 1, "one check for the window");
    assert!(
        cards.dropped >= 1,
        "the half-backed cards are dropped and counted: {cards:?}"
    );
    assert!(cards.items >= 1 && cards.items < 6, "{cards:?}");
    let (_, body) = api
        .get(OWNER, &format!("/api/v1/sets/{}/cards", set.id))
        .await;
    assert!(
        read::<Vec<CardView>>(&body)
            .iter()
            .all(|c| !c.back.contains("zzzx")),
        "none of them is kept"
    );
}

async fn chat_and_garbage(api: &Api, fake: &Arc<Fake>) {
    let set = with_document(api, OWNER, "Chat set").await;
    let path = format!("/api/v1/sets/{}/chat", set.id);
    let (status, body) = api
        .post(
            OWNER,
            &path,
            &ChatForm {
                question: "What do mitochondria produce?".into(),
                history: vec![],
            },
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let answer: ChatAnswer = read(&body);
    assert!(answer.answer.contains("ATP"));
    assert!(
        !answer.citations.is_empty() && answer.citations[0].source == "cells.md",
        "{:?}",
        answer.citations
    );
    assert!(
        answer.citations[0].text.contains("Mitochondria"),
        "the passage found by meaning: {:?}",
        answer.citations[0]
    );

    // A follow-up is rewritten to stand alone before the passages are looked up.
    let (_, body) = api
        .post(
            OWNER,
            &path,
            &ChatForm {
                question: "and where?".into(),
                history: vec![
                    ChatTurn {
                        role: "user".into(),
                        text: "What do mitochondria produce?".into(),
                    },
                    ChatTurn {
                        role: "assistant".into(),
                        text: "ATP [1]".into(),
                    },
                ],
            },
        )
        .await;
    assert!(read::<ChatAnswer>(&body).answer.contains("ATP"));
    assert!(
        fake.asked
            .lock()
            .unwrap()
            .iter()
            .any(|(n, _)| n == "standalone")
    );

    let (status, _) = api
        .post(
            OWNER,
            &path,
            &ChatForm {
                question: "  ".into(),
                history: vec![],
            },
        )
        .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    let (status, _) = api
        .post(
            OTHER,
            &path,
            &ChatForm {
                question: "hi".into(),
                history: vec![],
            },
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A model that answers with garbage once is asked again, and the second answer is used.
    *fake.garble_once.lock().unwrap() = Some("summary".to_string());
    fake.asked.lock().unwrap().clear();
    let summary = make(api, OWNER, &set.id, "summary", 0).await;
    assert_eq!(summary.status, "ready");
    assert_eq!(
        fake.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|(n, _)| n == "summary")
            .count(),
        2
    );
    assert!(
        fake.asked
            .lock()
            .unwrap()
            .iter()
            .any(|(_, p)| p.contains("rejected")),
        "the repair says what was wrong"
    );
}

async fn sharing(api: &Api) {
    let set = with_document(api, OWNER, "Shared set").await;
    let path = format!("/api/v1/sets/{}", set.id);
    make(api, OWNER, &set.id, "flashcards", 6).await;
    make(api, OWNER, &set.id, "quiz", 6).await;
    // Sharing: a link shows the set, and copies it, and revoking stops both.
    let (status, body) = api
        .post(OWNER, &format!("{path}/shares"), &serde_empty())
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let link: ShareInfo = read(&body);
    let (_, body) = api.get(OWNER, &format!("{path}/shares")).await;
    assert_eq!(read::<Vec<ShareInfo>>(&body).len(), 1);
    let (status, body) = api
        .get(OTHER, &format!("/api/v1/shared/{}", link.token))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let shared: SharedSet = read(&body);
    assert_eq!(
        (shared.owner.as_str(), shared.mine, shared.detail.owner),
        (OWNER, false, false)
    );
    assert_eq!(shared.detail.materials.len(), 2);
    let quiz = shared
        .detail
        .materials
        .iter()
        .find(|m| m.kind == "quiz")
        .unwrap();
    let (status, _) = api
        .get(
            OTHER,
            &format!(
                "/api/v1/shared/{}/materials/{}/questions",
                link.token, quiz.id
            ),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, body) = api
        .get(OTHER, &format!("/api/v1/shared/{}/cards", link.token))
        .await;
    let shown: Vec<CardView> = read(&body);
    assert_eq!(shown.len(), 6);
    assert!(
        shown.iter().all(|c| c.reps == 0 && c.due.is_empty()),
        "the owner's schedule is not shown"
    );
    let (status, _) = api.get(OTHER, &format!("/api/v1/sets/{}", set.id)).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "a link shows the set only through itself"
    );
    let (status, _) = api.delete(OTHER, &format!("/api/v1/sets/{}", set.id)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, body) = api
        .post(
            OTHER,
            &format!("/api/v1/shared/{}/copy", link.token),
            &serde_empty(),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let copied: Copied = read(&body);
    let (_, body) = api.get(OTHER, &format!("/api/v1/sets/{}", copied.id)).await;
    let mine: SetDetail = read(&body);
    assert_eq!(mine.info.title, "Shared set (copy)");
    assert_eq!(
        (mine.sources.len(), mine.materials.len(), mine.info.cards),
        (1, 2, 6)
    );
    assert!(mine.owner);
    let (_, body) = api
        .get(OTHER, &format!("/api/v1/sets/{}/cards", copied.id))
        .await;
    let cards: Vec<CardView> = read(&body);
    assert!(
        cards
            .iter()
            .all(|c| c.reps == 0 && c.is_due && c.source == "cells.md"),
        "fresh schedules, still linked to the copied source"
    );
    // The copy has its own chunks with vectors, so its chat works.
    let (chunks, embedded) = store::sources::chunk_counts(&copied.id).await.unwrap();
    assert!(chunks > 0 && embedded == chunks);
    let (status, _) = api
        .post(
            OTHER,
            &format!("/api/v1/sets/{}/chat", copied.id),
            &ChatForm {
                question: "What do mitochondria produce?".into(),
                history: vec![],
            },
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    // Changing the copy leaves the original alone.
    let (status, _) = api
        .delete(OTHER, &format!("/api/v1/sets/{}", copied.id))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = api.get(OWNER, &format!("{path}/cards")).await;
    assert_eq!(status, StatusCode::OK);

    // Revoked: the link no longer works, and cannot be revoked twice.
    let (status, _) = api
        .delete(OWNER, &format!("/api/v1/shares/{}", link.token))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = api
        .get(OTHER, &format!("/api/v1/shared/{}", link.token))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = api
        .post(
            OTHER,
            &format!("/api/v1/shared/{}/copy", link.token),
            &serde_empty(),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = api
        .delete(OWNER, &format!("/api/v1/shares/{}", link.token))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = api
        .delete(OTHER, &format!("/api/v1/shares/{}", link.token))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = api.get(OTHER, "/api/v1/shared/not-a-token").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

async fn without_models(api: &Api) {
    // A set is read and listed even when there are no vectors: the chat then finds passages by words.
    models::set(Arc::new(Fake {
        no_embeddings: true,
        ..Fake::default()
    }));
    let set = with_document(api, OWNER, "No vectors").await;
    let (chunks, embedded) = store::sources::chunk_counts(&set.id).await.unwrap();
    assert!(chunks > 0 && embedded == 0);
    let (status, body) = api
        .post(
            OWNER,
            &format!("/api/v1/sets/{}/chat", set.id),
            &ChatForm {
                question: "How does photosynthesis convert light energy?".into(),
                history: vec![],
            },
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let answer: ChatAnswer = read(&body);
    assert!(
        answer.citations[0].text.contains("Photosynthesis"),
        "{answer:?}"
    );
}

#[tokio::main(flavor = "current_thread")]
async fn database_tests() {
    let Some(url) = support::url() else {
        println!("FOLIO_TEST_DATABASE_URL is not set: skipping the database tests");
        return;
    };
    support::connect(&url).await;
    let fake = Arc::new(Fake::default());
    models::set(fake.clone());
    let (open, enforced) = (Api::new(false).await, Api::new(true).await);
    // `open` is development: everybody is `dev`, so the tests use the enforced one for people.
    let _ = &open;
    clean(&enforced).await;
    sets_and_sources(&enforced, &enforced).await;
    materials_and_study(&enforced).await;
    quizzes_and_exams(&enforced, &fake).await;
    generate_everything(&enforced).await;
    a_long_document_is_read_in_one_pass(&enforced, &fake).await;
    borderline_items_are_checked_by_the_model(&enforced, &fake).await;
    chat_and_garbage(&enforced, &fake).await;
    sharing(&enforced).await;
    without_models(&enforced).await;
    clean(&enforced).await;
}

#[quench_test::test]
fn the_api_over_a_real_database() {
    database_tests();
}
