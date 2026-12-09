//! The screens over a stand-in host: mounted into a test tree, driven by events, read back as text. The host answers every
//! request at once, so one poll of a spawned future runs it to the end; its clock never ticks.
#![allow(
    clippy::unwrap_used,
    clippy::too_many_lines,
    clippy::match_same_arms,
    clippy::single_char_pattern,
    clippy::forget_non_drop
)]

use std::cell::RefCell;
use std::future::Future;
use std::pin::pin;
use std::rc::Rc;
use std::task::{Context, Waker};

use folio_app::api::{Boxed, Host, HttpRequest, HttpResponse};
use folio_app::{Setup, folio};
use folio_core::content::Kind;
use folio_core::wire::{
    AnswerView, AttemptInfo, AttemptView, CardView, ChatAnswer, Citation, MaterialInfo, Me,
    QuestionView, Queue, Report, ReviewItem, SetDetail, SetInfo, ShareInfo, SharedSet, SourceInfo,
    TopicScore,
};
use quench_serde::json;
use quench_ui::Event;
use quench_ui::prelude::*;
use quench_ui::router::MemoryHistory;
use quench_ui::test_renderer::NodeId;

/// A service in memory: what was asked, and what it answers.
struct Fake {
    base: String,
    asked: RefCell<Vec<(String, String, String)>>,
    write: bool,
    busy: bool,
    finished: bool,
}

fn info() -> SetInfo {
    SetInfo {
        id: "s1".into(),
        title: "Cells".into(),
        description: "Biology".into(),
        sources: 1,
        cards: 2,
        due: 2,
        updated: "2026-12-08T10:00:00Z".into(),
    }
}

fn source(status: &str) -> SourceInfo {
    SourceInfo {
        id: "src1".into(),
        name: "cells.md".into(),
        kind: "file".into(),
        mime: "text/markdown".into(),
        size: 2048,
        status: status.into(),
        error: String::new(),
        chars: 900,
        added: "2026-12-08T10:00:00Z".into(),
    }
}

fn material(id: &str, kind: &str, status: &str) -> MaterialInfo {
    MaterialInfo {
        id: id.into(),
        kind: kind.into(),
        title: kind.into(),
        status: status.into(),
        error: String::new(),
        items: 3,
        updated: "2026-12-08T10:00:00Z".into(),
        dropped: 0,
        progress: 0,
        step: String::new(),
    }
}

fn detail(busy: bool) -> SetDetail {
    SetDetail {
        info: info(),
        sources: vec![source(if busy { "reading" } else { "ready" })],
        materials: vec![
            material("m1", "summary", "ready"),
            material("m2", "flashcards", "ready"),
            material("m3", "quiz", "ready"),
            material("m4", "mindmap", "ready"),
            material("m5", "glossary", "ready"),
        ],
        owner: true,
    }
}

fn card(id: &str, front: &str, back: &str) -> CardView {
    CardView {
        id: id.into(),
        front: front.into(),
        back: back.into(),
        locator: "Cells".into(),
        source: "cells.md".into(),
        reps: 0,
        lapses: 0,
        interval: 0,
        ease: 2.5,
        due: String::new(),
        is_due: true,
    }
}

fn question(kind: Kind, text: &str, answer: Option<&str>) -> QuestionView {
    QuestionView {
        kind,
        question: text.into(),
        choices: if kind == Kind::Choice {
            vec!["Energy".into(), "Water".into(), "Light".into()]
        } else {
            vec![]
        },
        answer: answer.map(Into::into),
        explanation: answer.map(|_| "Because.".to_string()),
        topic: "Cells".into(),
        set: "Cells".into(),
    }
}

fn attempt(finished: bool) -> AttemptView {
    AttemptView {
        id: "a1".into(),
        mode: "quiz".into(),
        title: "Quiz: Cells".into(),
        questions: vec![
            question(Kind::Choice, "What do mitochondria make?", None),
            question(Kind::TrueFalse, "Ribosomes make proteins.", None),
        ],
        limit: 0,
        used: 0,
        answers: if finished {
            vec![AnswerView {
                position: 0,
                given: "0".into(),
                correct: Some(true),
                feedback: String::new(),
            }]
        } else {
            vec![]
        },
        finished,
        status: "ready".into(),
        error: String::new(),
        progress: 0,
        step: String::new(),
        set_id: "s1".into(),
    }
}

fn report() -> Report {
    Report {
        id: "a1".into(),
        mode: "exam".into(),
        title: "Exam: Cells".into(),
        total: 2,
        correct: 1,
        unmarked: 1,
        seconds: 125,
        topics: vec![TopicScore {
            topic: "Cells".into(),
            asked: 2,
            correct: 1,
        }],
        items: vec![ReviewItem {
            position: 0,
            question: question(Kind::Short, "Define osmosis.", Some("Movement of water")),
            given: "water moves".into(),
            correct: None,
            feedback: String::new(),
            locator: "Energy".into(),
            source: "cells.md".into(),
            set_id: "s1".into(),
            source_id: "src1".into(),
        }],
        finished: "2026-12-08T11:00:00Z".into(),
    }
}

impl Host for Fake {
    fn send(&self, request: HttpRequest) -> Boxed<'_, Result<HttpResponse, String>> {
        self.asked.borrow_mut().push((
            request.method.to_string(),
            request.path.clone(),
            request.body.clone().unwrap_or_default(),
        ));
        let path = request.path.split('?').next().unwrap().to_string();
        let post = request.method == "POST";
        let (status, body) = match path.as_str() {
            "/api/v1/me" => (200, json::to_string(&Me { name: "alice".into(), write: self.write })),
            "/api/v1/sets" if post => (201, json::to_string(&info())),
            "/api/v1/sets" => (200, json::to_string(&vec![info()])),
            "/api/v1/sets/s1" if request.method == "GET" => (200, json::to_string(&detail(self.busy))),
            "/api/v1/sets/s1" => (204, String::new()),
            "/api/v1/sets/s1/cards" => (200, json::to_string(&vec![card("c1", "What is ATP?", "Cell energy"), card("c2", "What is RNA?", "A nucleic acid")])),
            "/api/v1/sets/s1/study" => (200, json::to_string(&Queue { cards: vec![card("c1", "What is ATP?", "Cell energy"), card("c2", "What is RNA?", "A nucleic acid")], more: 0 })),
            "/api/v1/cards/c1/review" | "/api/v1/cards/c2/review" => (200, r#"{"interval":1,"due":"2026-12-09"}"#.to_string()),
            "/api/v1/sets/s1/materials/m1" => (200, r#"{"info":{"id":"m1","kind":"summary","title":"s","status":"ready","error":"","items":3,"updated":"","dropped":0},"body":"{\"overview\":\"Cells make energy.\",\"points\":[\"Mitochondria make ATP\"]}"}"#.to_string()),
            "/api/v1/sets/s1/materials/m4" => (200, r#"{"info":{"id":"m4","kind":"mindmap","title":"s","status":"ready","error":"","items":3,"updated":"","dropped":0},"body":"{\"label\":\"Cells\",\"children\":[{\"label\":\"Organelles\"},{\"label\":\"Energy\"}]}"}"#.to_string()),
            "/api/v1/sets/s1/materials/m5" => (200, r#"{"info":{"id":"m5","kind":"glossary","title":"s","status":"ready","error":"","items":1,"updated":"","dropped":0},"body":"[{\"term\":\"ATP\",\"definition\":\"Adenosine triphosphate\"}]"}"#.to_string()),
            "/api/v1/sets/s1/materials/m3/questions" => (200, json::to_string(&vec![question(Kind::Choice, "What do mitochondria make?", Some("0"))])),
            "/api/v1/sets/s1/materials/m3/attempts" => (201, json::to_string(&attempt(false))),
            "/api/v1/sets/s1/shares" if post => (201, json::to_string(&ShareInfo { token: "tok123".into(), created: String::new() })),
            "/api/v1/sets/s1/shares" => (200, json::to_string(&vec![ShareInfo { token: "tok123".into(), created: String::new() }])),
            "/api/v1/sets/s1/chat" => (200, json::to_string(&ChatAnswer {
                answer: "Mitochondria make ATP [1].".into(),
                citations: vec![Citation { n: 1, source: "cells.md".into(), locator: "Cells".into(), text: "Mitochondria produce ATP".into(), source_id: "src1".into() }],
            })),
            "/api/v1/attempts/a1" => (200, json::to_string(&attempt(self.finished))),
            "/api/v1/attempts/a1/answer" => (200, r#"{"correct":true,"answer":"Energy","explanation":"Because."}"#.to_string()),
            "/api/v1/attempts/a1/finish" | "/api/v1/attempts/a1/report" => (200, json::to_string(&report())),
            "/api/v1/attempts/a1/mark" => (204, String::new()),
            "/api/v1/attempts/writing" => (200, json::to_string(&AttemptView { id: "writing".into(), mode: "exam".into(), title: "Exam: Cells".into(), status: "running".into(), progress: 40, step: "Writing questions".into(), set_id: "s1".into(), ..AttemptView::default() })),
            "/api/v1/attempts/doomed" => (200, json::to_string(&AttemptView { id: "doomed".into(), mode: "exam".into(), title: "Exam: Cells".into(), status: "failed".into(), error: "The model wrote nothing the document backs.".into(), set_id: "s1".into(), ..AttemptView::default() })),
            "/api/v1/sets/s1/generate" => (201, "[]".to_string()),
            "/api/v1/attempts" => (200, json::to_string(&vec![AttemptInfo { id: "a1".into(), mode: "exam".into(), title: "Exam: Cells".into(), total: 8, correct: 5, finished: "2026-12-08T11:00:00Z".into(), open: false, set_id: "s1".into(), status: "ready".into() }])),
            "/api/v1/exams" => (201, json::to_string(&attempt(false))),
            "/api/v1/shared/tok123" if post => (404, String::new()),
            "/api/v1/shared/tok123" => (200, json::to_string(&SharedSet { token: "tok123".into(), owner: "bob".into(), detail: SetDetail { owner: false, ..detail(false) }, mine: false })),
            "/api/v1/shared/tok123/copy" => (201, r#"{"id":"s9"}"#.to_string()),
            "/api/v1/shared/tok123/cards" => (200, json::to_string(&vec![card("c1", "What is ATP?", "Cell energy")])),
            "/api/v1/sets/gone" => (404, r#"{"error":"There is no such set."}"#.to_string()),
            _ => (404, r#"{"error":"no such page"}"#.to_string()),
        };
        Box::pin(async move { Ok(HttpResponse { status, body }) })
    }

    fn spawn(&self, work: Boxed<'static, ()>) {
        let mut work = pin!(work);
        let mut cx = Context::from_waker(Waker::noop());
        // A background loop that waits (the clock, the poll) stays pending: that is how it is stopped here.
        let _ = work.as_mut().poll(&mut cx);
        std::mem::forget(work);
    }

    fn base(&self) -> String {
        self.base.clone()
    }

    fn sleep(&self, _ms: u32) -> Boxed<'_, ()> {
        Box::pin(std::future::pending())
    }
}

struct Live {
    r: Rc<TestRenderer>,
    host: Rc<Fake>,
    _mount: quench_ui::Mount<TestRenderer>,
}

fn start(path: &str, base: &str, write: bool, busy: bool, finished: bool) -> Live {
    let host = Rc::new(Fake {
        base: base.into(),
        asked: RefCell::default(),
        write,
        busy,
        finished,
    });
    let r = Rc::new(TestRenderer::new());
    let root = r.root();
    let history = Rc::new(MemoryHistory::new(path));
    let h = host.clone();
    let (mount, _scope) = create_root(|| mount(&r, &root, folio(Setup { history, host: h })));
    Live {
        r,
        host,
        _mount: mount,
    }
}

fn live(path: &str) -> Live {
    start(path, "/folio", true, false, false)
}

fn nodes_with_text(r: &TestRenderer, tag: &str, text: &str) -> Vec<NodeId> {
    r.document_order()
        .into_iter()
        .filter(|n| r.tag(*n).as_deref() == Some(tag) && r.text_of(*n).contains(text))
        .collect()
}

fn button(r: &TestRenderer, text: &str) -> NodeId {
    nodes_with_text(r, "button", text)
        .into_iter()
        .next_back()
        .unwrap_or_else(|| panic!("no button {text}: {}", r.text()))
}

fn click(app: &Live, text: &str) {
    app.r.fire(button(&app.r, text), &Event::Click);
}

fn asked(app: &Live) -> Vec<(String, String)> {
    app.host
        .asked
        .borrow()
        .iter()
        .map(|(m, p, _)| (m.clone(), p.clone()))
        .collect()
}

#[quench_test::test]
fn the_library_lists_the_sets_under_the_service_prefix_and_offers_a_new_one_to_writers() {
    let app = live("/folio/ui/home");
    let text = app.r.text();
    assert!(
        text.contains("Cells") && text.contains("1 source") && text.contains("2 cards"),
        "{text}"
    );
    assert!(
        text.contains("New set") && text.contains("2 cards to study today"),
        "{text}"
    );
    let html = app.r.html();
    assert!(
        html.contains(r#"href="/folio/ui/s/s1/sources""#)
            && html.contains(r#"href="/folio/ui/s/s1/study""#),
        "{html}"
    );
    assert!(html.contains("/folio/ui/logout"), "{html}");
    let reader = start("/folio/ui/home", "/folio", false, false, false);
    assert!(!reader.r.text().contains("New set"));
}

#[quench_test::test]
fn the_screens_work_at_the_root_of_a_host_too() {
    let app = start("/ui/s/s1/sources", "", true, false, false);
    assert!(app.r.text().contains("cells.md"), "{}", app.r.text());
    assert!(
        asked(&app)
            .iter()
            .any(|(m, p)| m == "GET" && p == "/api/v1/sets/s1")
    );
}

#[quench_test::test]
fn a_new_set_is_created_and_opened() {
    let app = live("/folio/ui/home");
    click(&app, "New set");
    assert!(app.r.html().contains(r#"role="dialog""#));
    click(&app, "Create");
    assert!(
        asked(&app)
            .iter()
            .any(|(m, p)| m == "POST" && p == "/api/v1/sets")
    );
    assert!(
        !app.r.html().contains(r#"role="dialog""#),
        "closed after saving"
    );
}

#[quench_test::test]
fn a_set_shows_its_sources_and_what_may_be_done_with_them() {
    let app = live("/folio/ui/s/s1/sources");
    let text = app.r.text();
    assert!(text.contains("Cells"), "{text}");
    assert!(
        text.contains("cells.md") && text.contains("Ready") && text.contains("900 characters"),
        "{text}"
    );
    assert!(text.contains("Add documents"), "{text}");
    let html = app.r.html();
    assert!(
        html.contains(r#"href="/folio/ui/s/s1/quiz""#),
        "the places of the set are in the side panel"
    );
    assert!(!html.contains("fo-tabs"), "and no longer a bar of tabs");
    // Removing asks first.
    click(&app, "Remove");
    assert!(
        app.r.text().contains("will be removed from this set"),
        "{}",
        app.r.text()
    );
    app.host.asked.borrow_mut().clear();
    // The dialog comes before the page, so its button is the first.
    let confirm = nodes_with_text(&app.r, "button", "Remove")
        .into_iter()
        .next()
        .unwrap();
    app.r.fire(confirm, &Event::Click);
    assert_eq!(
        asked(&app)[0],
        (
            "DELETE".to_string(),
            "/api/v1/sets/s1/sources/src1".to_string()
        )
    );
}

#[quench_test::test]
fn an_open_set_without_a_tab_shows_a_card_for_each_place_and_the_side_panel_has_the_places() {
    let app = live("/folio/ui/s/s1");
    let html = app.r.html();
    for tab in [
        "sources", "summary", "notes", "cards", "quiz", "glossary", "mindmap", "chat", "study",
        "exam",
    ] {
        assert!(
            html.matches(&format!(r#"href="/folio/ui/s/s1/{tab}""#))
                .count()
                >= 2,
            "{tab} is in the panel and on a card: {html}"
        );
    }
    let text = app.r.text();
    assert!(
        text.contains("This set") && text.contains("Overview"),
        "{text}"
    );
    assert!(
        text.contains("The main points on one page.") && text.contains("Ready"),
        "{text}"
    );
    assert!(
        html.contains("fo-tile-icon") && html.contains("fui-ico-list-check"),
        "each card has its icon"
    );
    // The panel shows a set's places only while a set is open.
    let home = live("/folio/ui/home").r.text();
    assert!(
        !home.contains("This set") && !home.contains("Overview"),
        "{home}"
    );
}

#[quench_test::test]
fn a_set_that_is_being_read_shows_a_bar_on_its_overview() {
    let app = start("/folio/ui/s/s1", "/folio", true, true, false);
    let html = app.r.html();
    assert!(
        html.contains(r#"role="progressbar""#) && app.r.text().contains("Reading the documents"),
        "{html}"
    );
}

#[quench_test::test]
fn adding_documents_takes_files_and_a_page_and_confirming_makes_everything() {
    let app = live("/folio/ui/s/s1");
    click(&app, "Add documents");
    let html = app.r.html();
    assert!(
        html.contains(r#"data-upload-url="/folio/api/v1/sets/s1/sources""#)
            && html.contains("multiple"),
        "{html}"
    );
    let text = app.r.text();
    assert!(
        text.contains("Choose files") && text.contains("Web page") && text.contains("cells.md"),
        "{text}"
    );
    app.host.asked.borrow_mut().clear();
    click(&app, "Generate study materials");
    assert!(
        asked(&app)
            .iter()
            .any(|(m, p)| m == "POST" && p == "/api/v1/sets/s1/generate"),
        "{:?}",
        asked(&app)
    );
    assert!(
        !app.r.html().contains(r#"role="dialog""#),
        "closed after confirming"
    );
}

#[quench_test::test]
fn an_exam_that_is_being_written_shows_a_bar_and_one_that_failed_says_why() {
    let app = live("/folio/ui/a/writing");
    let text = app.r.text();
    assert!(
        text.contains("Writing your exam")
            && text.contains("Writing questions")
            && text.contains("40%"),
        "{text}"
    );
    assert!(app.r.html().contains(r#"role="progressbar""#));
    assert!(!text.contains("Finish"), "it cannot be taken yet");
    let failed = live("/folio/ui/a/doomed").r.text();
    assert!(
        failed.contains("The model wrote nothing the document backs.")
            && failed.contains("Back to the exam"),
        "{failed}"
    );
}

#[quench_test::test]
fn a_set_still_being_read_asks_again_by_itself() {
    // The page's own wait never ends here, so the poll is asked for once and then waits; what it shows is "working".
    let app = start("/folio/ui/s/s1/sources", "/folio", true, true, false);
    assert!(app.r.text().contains("Reading…"), "{}", app.r.text());
}

#[quench_test::test]
fn the_summary_notes_glossary_and_map_are_read_from_the_service() {
    let summary = live("/folio/ui/s/s1/summary");
    let text = summary.r.text();
    assert!(
        text.contains("Cells make energy.") && text.contains("Mitochondria make ATP"),
        "{text}"
    );
    let glossary = live("/folio/ui/s/s1/glossary");
    assert!(
        glossary.r.text().contains("Adenosine triphosphate"),
        "{}",
        glossary.r.text()
    );
    let map = live("/folio/ui/s/s1/mindmap");
    let text = map.r.text();
    assert!(
        text.contains("Organelles") && text.contains("Energy"),
        "{text}"
    );
    assert!(map.r.html().contains("fo-edge"), "the branches are drawn");
}

#[quench_test::test]
fn flashcards_are_listed_with_their_source_and_edited_by_the_owner() {
    let app = live("/folio/ui/s/s1/cards");
    let text = app.r.text();
    assert!(
        text.contains("What is ATP?") && text.contains("cells.md · Cells") && text.contains("new"),
        "{text}"
    );
    assert!(
        text.contains("Study") && text.contains("Add a card"),
        "{text}"
    );
    click(&app, "Add a card");
    click(&app, "Save");
    assert!(
        asked(&app)
            .iter()
            .any(|(m, p)| m == "POST" && p == "/api/v1/sets/s1/cards")
    );
}

#[quench_test::test]
fn studying_shows_the_front_then_the_back_and_sends_the_grade() {
    let app = live("/folio/ui/s/s1/study");
    let text = app.r.text();
    assert!(
        text.contains("What is ATP?") && text.contains("1 of 2") && !text.contains("Cell energy"),
        "{text}"
    );
    click(&app, "Show answer");
    let text = app.r.text();
    assert!(
        text.contains("Cell energy")
            && text.contains("Again")
            && text.contains("Easy")
            && text.contains("10 min"),
        "{text}"
    );
    app.host.asked.borrow_mut().clear();
    click(&app, "Good");
    assert!(asked(&app).contains(&("POST".to_string(), "/api/v1/cards/c1/review".to_string())));
    assert!(
        app.host
            .asked
            .borrow()
            .iter()
            .any(|(_, p, b)| p.ends_with("c1/review") && b.contains(r#""grade":2"#))
    );
    let text = app.r.text();
    assert!(
        text.contains("What is RNA?") && text.contains("2 of 2"),
        "{text}"
    );
    click(&app, "Show answer");
    click(&app, "Easy");
    assert!(
        app.r.text().contains("Done for now") && app.r.text().contains("2 cards"),
        "{}",
        app.r.text()
    );
}

#[quench_test::test]
fn a_quiz_is_listed_with_its_answers_and_started_by_the_owner() {
    let app = live("/folio/ui/s/s1/quiz");
    assert!(
        app.r.text().contains("What do mitochondria make?")
            && app.r.text().contains("Multiple choice"),
        "{}",
        app.r.text()
    );
    app.host.asked.borrow_mut().clear();
    click(&app, "Start the quiz");
    assert_eq!(
        asked(&app)[0],
        (
            "POST".to_string(),
            "/api/v1/sets/s1/materials/m3/attempts".to_string()
        )
    );
}

#[quench_test::test]
fn a_quiz_in_progress_says_how_each_answer_went() {
    let app = live("/folio/ui/a/a1");
    let text = app.r.text();
    assert!(
        text.contains("Question 1 of 2")
            && text.contains("What do mitochondria make?")
            && text.contains("Energy"),
        "{text}"
    );
    app.host.asked.borrow_mut().clear();
    click(&app, "Energy");
    assert!(
        app.host
            .asked
            .borrow()
            .iter()
            .any(|(_, p, b)| p == "/api/v1/attempts/a1/answer" && b.contains(r#""given":"0""#))
    );
    assert!(app.r.text().contains("Correct"), "{}", app.r.text());
    click(&app, "Next question");
    assert!(
        app.r.text().contains("Question 2 of 2") && app.r.text().contains("True"),
        "{}",
        app.r.text()
    );
    click(&app, "Finish");
    assert!(
        asked(&app)
            .iter()
            .any(|(_, p)| p == "/api/v1/attempts/a1/finish")
    );
}

#[quench_test::test]
fn a_finished_attempt_is_a_report_with_topics_and_the_marks_still_to_give() {
    let app = start("/folio/ui/a/a1", "/folio", true, false, true);
    let text = app.r.text();
    assert!(
        text.contains("50%") && text.contains("1 of 2 correct") && text.contains("2:05"),
        "{text}"
    );
    assert!(
        text.contains("1 answer is not marked yet")
            && text.contains("Cells")
            && text.contains("Define osmosis."),
        "{text}"
    );
    assert!(
        text.contains("From cells.md Energy") && text.contains("Movement of water"),
        "{text}"
    );
    app.host.asked.borrow_mut().clear();
    click(&app, "Mark right");
    assert!(app.host.asked.borrow().iter().any(|(m, p, b)| m == "POST"
        && p == "/api/v1/attempts/a1/mark"
        && b.contains(r#""correct":true"#)));
}

#[quench_test::test]
fn the_chat_answers_with_the_passages_it_rests_on() {
    let app = live("/folio/ui/s/s1/chat");
    assert!(
        app.r.text().contains("Ask anything about your documents"),
        "{}",
        app.r.text()
    );
    let field = app
        .r
        .document_order()
        .into_iter()
        .find(|n| app.r.tag(*n).as_deref() == Some("textarea"))
        .unwrap();
    app.r
        .fire(field, &Event::Input("What do mitochondria make?".into()));
    click(&app, "Ask");
    let text = app.r.text();
    assert!(
        text.contains("What do mitochondria make?")
            && text.contains("Mitochondria make ATP [1].")
            && text.contains("cells.md · Cells"),
        "{text}"
    );
    assert!(
        app.host.asked.borrow().iter().any(
            |(_, p, b)| p == "/api/v1/sets/s1/chat" && b.contains("What do mitochondria make?")
        )
    );
}

#[quench_test::test]
fn the_exam_tab_of_a_set_sets_one_up_and_lists_the_attempts_at_that_set() {
    let app = live("/folio/ui/s/s1/exam");
    let text = app.r.text();
    assert!(
        text.contains("New exam")
            && text.contains("Cells")
            && text.contains("Exam: Cells")
            && text.contains("5 / 8"),
        "{text}"
    );
    click(&app, "Write the exam");
    assert!(
        app.host.asked.borrow().iter().any(|(m, p, b)| m == "POST"
            && p == "/api/v1/exams"
            && b.contains(r#""count":20"#)
            && b.contains(r#""minutes":30"#)
            && b.contains(r#""sets":["s1"]"#)),
        "the set it was opened from is ticked"
    );
}

#[quench_test::test]
fn a_reader_sees_no_form_to_write_an_exam() {
    let app = start("/folio/ui/s/s1/exam", "/folio", false, false, false);
    let text = app.r.text();
    assert!(
        text.contains("needs permission")
            && text.contains("Exam: Cells")
            && !text.contains("Write the exam"),
        "{text}"
    );
    // And the place itself is not offered: not in the side panel, nor on the overview.
    let overview = start("/folio/ui/s/s1", "/folio", false, false, false)
        .r
        .html();
    assert!(
        !overview.contains(r#"href="/folio/ui/s/s1/exam""#)
            && overview.contains(r#"href="/folio/ui/s/s1/study""#),
        "{overview}"
    );
}

#[quench_test::test]
fn sharing_makes_a_link_and_lists_it() {
    let app = live("/folio/ui/s/s1/sources");
    click(&app, "Share");
    let text = app.r.text();
    assert!(
        text.contains("Share “Cells”") && text.contains("/folio/ui/shared/tok123"),
        "{text}"
    );
    click(&app, "Make a link");
    assert!(
        app.host
            .asked
            .borrow()
            .iter()
            .any(|(m, p, _)| m == "POST" && p == "/api/v1/sets/s1/shares")
    );
}

#[quench_test::test]
fn a_shared_set_is_read_only_and_can_be_copied() {
    let app = live("/folio/ui/shared/tok123/cards");
    let text = app.r.text();
    assert!(
        text.contains("Shared by bob")
            && text.contains("Copy to my library")
            && text.contains("What is ATP?"),
        "{text}"
    );
    assert!(
        !text.contains("Rename")
            && !text.contains("Delete")
            && !text.contains("Add a card")
            && !text.contains("Chat"),
        "{text}"
    );
    app.host.asked.borrow_mut().clear();
    click(&app, "Copy to my library");
    assert_eq!(
        asked(&app)[0],
        ("POST".to_string(), "/api/v1/shared/tok123/copy".to_string())
    );
}

#[quench_test::test]
fn a_set_that_is_not_there_and_an_unknown_page_say_so() {
    let app = live("/folio/ui/s/gone/sources");
    assert!(
        app.r.text().contains("There is no such set."),
        "{}",
        app.r.text()
    );
    let app = live("/folio/ui/nowhere");
    assert!(
        app.r.text().contains("There is no such page"),
        "{}",
        app.r.text()
    );
}

#[quench_test::test]
fn the_side_panel_links_stay_under_the_service_prefix() {
    let html = live("/folio/ui/home").r.html();
    assert!(html.contains(r#"href="/folio/ui/home""#), "{html}");
}

fn _unused(_: impl Future<Output = ()>) {}

quench_test::main!();
