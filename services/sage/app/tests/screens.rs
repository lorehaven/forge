//! The screens with no host: mounted into a test tree, driven by events, the clock and the host's messages (the answer of a turn
//! arrives as a fake stream), read back as text.
#![allow(clippy::unwrap_used, clippy::too_many_lines)]

use std::cell::RefCell;
use std::rc::Rc;

use quench_ui::Event;
use quench_ui::event::KeyEvent;
use quench_ui::prelude::*;
use quench_ui::router::{History, MemoryHistory};
use quench_ui::test_renderer::NodeId;
use sage_app::{Msg, Request, Sage, Setup, sage};
use sage_core::{
    ConversationItem, ConversationView, DefaultModelState, Done, FileInfo, MessageNode,
    ModelOption, ModelsView, Project, SearchProviderOption, Source, Status, StreamEvent,
};

type Asked = Rc<RefCell<Vec<Request>>>;

fn find(r: &TestRenderer, tag: &str, attr: (&str, &str)) -> NodeId {
    r.document_order()
        .into_iter()
        .find(|n| {
            r.tag(*n).as_deref() == Some(tag) && r.attr(*n, attr.0).as_deref() == Some(attr.1)
        })
        .unwrap_or_else(|| panic!("no <{tag} {}={}>: {}", attr.0, attr.1, r.html()))
}

fn descendants(r: &TestRenderer, node: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    for child in r.children(node) {
        out.push(child);
        out.extend(descendants(r, child));
    }
    out
}

fn present(r: &TestRenderer, id: &str) -> bool {
    r.document_order()
        .into_iter()
        .any(|n| r.attr(n, "id").as_deref() == Some(id))
}

/// The elements whose `class` has `class` among its words.
fn with_class(r: &TestRenderer, class: &str) -> Vec<NodeId> {
    r.document_order()
        .into_iter()
        .filter(|n| {
            r.attr(*n, "class")
                .is_some_and(|c| c.split_whitespace().any(|w| w == class))
        })
        .collect()
}

thread_local! {
    static CLOCK: RefCell<Option<Rc<quench_ui::platform::ManualPlatform>>> = const { RefCell::new(None) };
}

/// Moves this test's clock on. Every test gets a clock of its own: the platform is per thread and the runner reuses threads.
fn tick(ms: f64) {
    CLOCK
        .with(|c| c.borrow().clone())
        .expect("a test that ticks starts with `live`")
        .advance(ms);
}

struct Live {
    r: Rc<TestRenderer>,
    asked: Asked,
    deliver: Rc<dyn Fn(Msg)>,
    history: Rc<MemoryHistory>,
    _mount: quench_ui::Mount<TestRenderer>,
}

impl Live {
    fn click(&self, tag: &str, id: &str) {
        self.r.fire(find(&self.r, tag, ("id", id)), &Event::Click);
    }

    fn type_into(&self, tag: &str, id: &str, text: &str) {
        self.r
            .fire(find(&self.r, tag, ("id", id)), &Event::Input(text.into()));
    }

    fn submit(&self, id: &str) {
        self.r
            .fire(find(&self.r, "form", ("id", id)), &Event::Submit);
    }

    fn asked(&self) -> Vec<Request> {
        self.asked.borrow().clone()
    }

    fn forget(&self) {
        self.asked.borrow_mut().clear();
    }

    fn send(&self, m: Msg) {
        (self.deliver)(m);
    }

    fn stream(&self, e: StreamEvent) {
        self.send(Msg::Stream(e));
    }

    fn text(&self) -> String {
        self.r.text()
    }

    fn path(&self) -> String {
        self.history.location().url()
    }
}

fn live(url: &str) -> Live {
    let fresh = Rc::new(quench_ui::platform::ManualPlatform::new());
    quench_ui::platform::install(fresh.clone());
    CLOCK.with(|c| *c.borrow_mut() = Some(fresh));
    let asked: Asked = Rc::default();
    let log = asked.clone();
    let history = Rc::new(MemoryHistory::new(url));
    let Sage { view, deliver, .. } = sage(
        Rc::new(move |q| log.borrow_mut().push(q)),
        Setup {
            now_ms: || 1_796_558_400_000,
            base: "/sage".into(),
            language: "en-US".into(),
            login_url: "/sage/ui/login".into(),
            history: history.clone(),
            mobile: None,
        },
    );
    let r = Rc::new(TestRenderer::new());
    let mount = mount(&r, &r.root(), view);
    Live {
        r,
        asked,
        deliver,
        history,
        _mount: mount,
    }
}

fn models(ready: bool) -> ModelsView {
    ModelsView {
        switchboard_ok: true,
        ready,
        instances: vec![
            ModelOption {
                id: "i1".into(),
                model: "qwen".into(),
            },
            ModelOption {
                id: "i2".into(),
                model: "bielik".into(),
            },
        ],
        defaults: vec![
            DefaultModelState {
                name: "qwen".into(),
                embedding: false,
                state: "running".into(),
            },
            DefaultModelState {
                name: "embed".into(),
                embedding: true,
                state: if ready { "running" } else { "starting" }.into(),
            },
        ],
        search_providers: vec![
            SearchProviderOption {
                id: "duckduckgo".into(),
                label: "DuckDuckGo".into(),
            },
            SearchProviderOption {
                id: "brave".into(),
                label: "Brave Search".into(),
            },
        ],
        default_search_provider: "duckduckgo".into(),
        accept: ".txt,.pdf".into(),
    }
}

fn node(
    id: &str,
    parent: Option<&str>,
    role: &str,
    content: &str,
    siblings: &[&str],
) -> MessageNode {
    MessageNode {
        id: id.into(),
        parent_id: parent.map(Into::into),
        role: role.into(),
        content: content.into(),
        created_at: "2026-10-29T10:00:00Z".into(),
        siblings: siblings.iter().map(ToString::to_string).collect(),
        sources: Vec::new(),
        attachments: Vec::new(),
    }
}

fn conversation(id: &str, project: Option<&str>, messages: Vec<MessageNode>) -> ConversationView {
    ConversationView {
        id: id.into(),
        title: "t".into(),
        project_id: project.map(Into::into),
        messages,
    }
}

fn item(id: &str, title: &str, project: Option<&str>) -> ConversationItem {
    ConversationItem {
        id: id.into(),
        title: title.into(),
        project_id: project.map(Into::into),
        updated_at: "2026-10-29T10:00:00Z".into(),
    }
}

fn project(id: &str, name: &str) -> Project {
    Project {
        id: id.into(),
        name: name.into(),
        updated_at: "2026-10-29T10:00:00Z".into(),
        instructions: String::new(),
    }
}

fn file(id: &str, name: &str, status: &str) -> FileInfo {
    FileInfo {
        id: id.into(),
        file_name: name.into(),
        mime_type: if name.rsplit_once('.').is_some_and(|(_, ext)| ext == "png") {
            "image/png".into()
        } else {
            "text/plain".into()
        },
        file_size: 1536,
        conversation_id: Some("c1".into()),
        project_id: None,
        message_id: None,
        status: status.into(),
        error_message: None,
    }
}

/// A fresh chat, with the models and an id from the service.
fn fresh() -> Live {
    let l = live("/sage/ui/home");
    l.send(Msg::Models(models(true)));
    l.send(Msg::NewId("fresh-1".into()));
    l.send(Msg::Projects(vec![project("p1", "Atlas")]));
    l.send(Msg::Conversations(vec![
        item("c1", "First chat", None),
        item("c2", "", None),
        item("c3", "In Atlas", Some("p1")),
    ]));
    l
}

/// `c1` with a question, two answers (the second shown) and the person's follow-up already answered.
fn thread() -> Vec<MessageNode> {
    vec![
        node("q1", None, "user", "How do I loop?", &["q1"]),
        node(
            "a2",
            Some("q1"),
            "assistant",
            "Use **for**:\n\n```rust\nfor i in 0..3 {}\n```\n\n- fast\n- clear",
            &["a1", "a2"],
        ),
    ]
}

fn open(url: &str, view: ConversationView) -> Live {
    let l = live(url);
    l.send(Msg::Models(models(true)));
    l.send(Msg::Projects(vec![project("p1", "Atlas")]));
    l.send(Msg::Conversations(vec![
        item("c1", "First chat", None),
        item("c3", "In Atlas", Some("p1")),
    ]));
    l.send(Msg::Conversation(Box::new(view)));
    l
}

#[quench_test::test]
fn a_fresh_chat_asks_for_its_data_and_welcomes() {
    let l = live("/sage/ui/home");
    let asked = l.asked();
    assert!(asked.contains(&Request::Sidebar), "{asked:?}");
    assert!(asked.contains(&Request::Models), "{asked:?}");
    assert!(asked.contains(&Request::NewId), "{asked:?}");
    l.send(Msg::Models(models(true)));
    l.send(Msg::NewId("fresh-1".into()));
    assert!(l.text().contains("Hello! I am Sage"), "{}", l.text());
    assert!(present(&l.r, "chat-input"));
    assert!(l.text().contains("DuckDuckGo") && l.text().contains("Brave Search"));
    assert!(l.text().contains("qwen") && l.text().contains("bielik"));
    // the first model and the default provider are the choices
    let model = find(&l.r, "select", ("id", "model-select"));
    assert!(l.r.html().contains("selected"), "{}", l.r.html());
    let _ = model;
}

#[quench_test::test]
fn without_a_running_model_the_initializing_screen_waits_and_goes_home_when_ready() {
    let l = live("/sage/ui/home");
    l.send(Msg::Models(models(false)));
    assert_eq!(l.path(), "/sage/ui/initializing");
    assert!(l.text().contains("Preparing Sage"), "{}", l.text());
    assert!(l.text().contains("Starting…"), "{}", l.text());
    assert!(l.text().contains("(embedding)"), "{}", l.text());
    assert!(l.text().contains("Running"));
    // read again every few seconds while a model is not up
    l.forget();
    tick(3_000.0);
    assert!(l.asked().contains(&Request::Models), "{:?}", l.asked());
    l.send(Msg::Models(models(true)));
    assert_eq!(l.path(), "/sage/ui/home");
}

#[quench_test::test]
fn switchboard_down_says_so_on_the_initializing_screen() {
    let l = live("/sage/ui/initializing");
    let mut down = models(false);
    down.switchboard_ok = false;
    down.instances.clear();
    for d in &mut down.defaults {
        d.state = "unknown".into();
    }
    l.send(Msg::Models(down));
    assert!(l.text().contains("Connecting…"), "{}", l.text());
    assert!(present(&l.r, "init-waiting"));
    assert!(l.text().contains("Waiting for the model service"));
}

#[quench_test::test]
fn the_sidebar_lists_projects_history_and_untitled_chats() {
    let l = fresh();
    let text = l.text();
    for needle in [
        "New Chat",
        "Projects",
        "Atlas",
        "History",
        "First chat",
        "New chat",
        "In Atlas",
    ] {
        assert!(text.contains(needle), "{needle}: {text}");
    }
    // the conversation of a project is listed under the projects, the others under History
    assert_eq!(with_class(&l.r, "sg-nested").len(), 1);
    let projects_section = find(&l.r, "div", ("id", "projects"));
    assert!(
        descendants(&l.r, projects_section)
            .into_iter()
            .any(|n| l.r.attr(n, "id").as_deref() == Some("history-item-c3"))
    );
}

#[quench_test::test]
fn the_sections_collapse() {
    let l = fresh();
    l.click("button", "history-toggle");
    assert!(!present(&l.r, "history"), "{}", l.r.html());
    l.click("button", "history-toggle");
    assert!(present(&l.r, "history"));
    l.click("button", "projects-toggle");
    assert!(!present(&l.r, "projects"));
}

#[quench_test::test]
fn opening_a_conversation_asks_for_it_and_shows_its_markdown() {
    let l = live("/sage/ui/home?conversation_id=c1");
    assert!(l.asked().contains(&Request::Conversation("c1".into())));
    l.send(Msg::Models(models(true)));
    l.send(Msg::Conversation(Box::new(conversation(
        "c1",
        None,
        thread(),
    ))));
    let text = l.text();
    assert!(text.contains("How do I loop?"), "{text}");
    assert!(text.contains("Use "), "{text}");
    assert!(text.contains("for i in 0..3 {}"), "{text}");
    assert!(text.contains("fast") && text.contains("clear"), "{text}");
    let html = l.r.html();
    assert!(html.contains("<strong>for</strong>"), "{html}");
    assert!(html.contains("<li>fast</li>"), "{html}");
    // the code block has its language and a copy button the shell's script serves
    assert!(text.contains("rust") && text.contains("Copy"), "{text}");
    assert!(html.contains("data-copy-target=\"code-a2-1\""), "{html}");
    assert!(html.contains("id=\"code-a2-1\""), "{html}");
    // not the welcome
    assert!(!text.contains("Hello! I am Sage"));
}

#[quench_test::test]
fn answers_never_become_markup() {
    let l = open(
        "/sage/ui/home?conversation_id=c1",
        conversation(
            "c1",
            None,
            vec![
                node("q", None, "user", "<img src=x onerror=alert(1)>", &["q"]),
                node(
                    "a",
                    Some("q"),
                    "assistant",
                    "<script>alert(1)</script> [bad](javascript:alert(1)) [ok](https://example.com)",
                    &["a"],
                ),
            ],
        ),
    );
    let html = l.r.html();
    assert!(!html.contains("<script>"), "{html}");
    assert!(!html.contains("<img src=x"), "{html}");
    assert!(!html.contains("javascript:"), "{html}");
    assert!(html.contains("href=\"https://example.com\""), "{html}");
    assert!(html.contains("rel=\"noopener noreferrer\""), "{html}");
}

#[quench_test::test]
fn a_tool_result_card_is_shown_as_text() {
    let card = "<div class=\"tool-result tool-success\"><div class=\"tool-header\"><span class=\"tool-name\">web_search \"rust\"</span></div><div class=\"tool-content\"><p>Rust is a language.</p></div></div>";
    let l = open(
        "/sage/ui/home?conversation_id=c1",
        conversation(
            "c1",
            None,
            vec![
                node("q", None, "user", "look up rust", &["q"]),
                node(
                    "a",
                    Some("q"),
                    "assistant",
                    &format!("Let me look.\n\n{card}\n\nDone."),
                    &["a"],
                ),
            ],
        ),
    );
    let text = l.text();
    assert!(text.contains("web_search \"rust\""), "{text}");
    assert!(text.contains("Rust is a language."), "{text}");
    assert!(text.contains("Done."));
    assert!(!l.r.html().contains("tool-header"));
    assert_eq!(with_class(&l.r, "sg-tool").len(), 1);
}

#[quench_test::test]
fn sources_and_attachments_show_under_their_messages() {
    let mut question = node("q", None, "user", "read this", &["q"]);
    question.attachments = vec![
        file("f1", "notes.txt", "ready"),
        file("f2", "pic.png", "ready"),
    ];
    let mut answer = node("a", Some("q"), "assistant", "It says hi.", &["a"]);
    answer.sources = vec![
        Source {
            file_name: "notes.txt".into(),
            chunk_index: Some(2),
            detail: None,
            similarity: Some(0.876),
        },
        Source {
            file_name: "[1] example.com".into(),
            chunk_index: None,
            detail: Some("https://example.com/a".into()),
            similarity: None,
        },
    ];
    let l = open(
        "/sage/ui/home?conversation_id=c1",
        conversation("c1", None, vec![question, answer]),
    );
    let text = l.text();
    for needle in [
        "notes.txt",
        "pic.png",
        "1.5 KB",
        "Sources",
        "chunk 2",
        "88%",
        "[1] example.com",
    ] {
        assert!(text.contains(needle), "{needle}: {text}");
    }
    let html = l.r.html();
    assert!(html.contains("href=\"https://example.com/a\""), "{html}");
    assert!(
        html.contains("href=\"/sage/api/v1/files/f1/download\""),
        "{html}"
    );
    assert!(
        html.contains("src=\"/sage/api/v1/files/f2/download\""),
        "{html}"
    );
}

#[quench_test::test]
fn a_conversation_ending_with_the_persons_message_is_answered() {
    let l = live("/sage/ui/home?conversation_id=c1");
    l.send(Msg::Models(models(true)));
    l.forget();
    l.send(Msg::Conversation(Box::new(conversation(
        "c1",
        None,
        vec![node("q", None, "user", "unanswered", &["q"])],
    ))));
    assert_eq!(l.asked(), vec![Request::Resume("c1".into())]);
    l.send(Msg::TurnStarted("t1".into()));
    assert!(l.text().contains("Sage is thinking..."), "{}", l.text());
    // a conversation that ends with Sage's answer is left alone
    let l = open(
        "/sage/ui/home?conversation_id=c1",
        conversation("c1", None, thread()),
    );
    assert!(!l.asked().contains(&Request::Resume("c1".into())));
}

#[quench_test::test]
fn sending_shows_the_message_and_a_placeholder_then_the_answer_streams_in() {
    let l = fresh();
    l.forget();
    l.type_into("textarea", "chat-input", "  What is Rust?  ");
    l.submit("chat-form");
    let asked = l.asked();
    let Request::Send(body) = &asked[0] else {
        panic!("{asked:?}");
    };
    assert_eq!(body.message, "What is Rust?");
    assert_eq!(body.conversation_id, "fresh-1");
    assert_eq!(body.instance_id, "i1");
    assert_eq!(body.search_provider.as_deref(), Some("duckduckgo"));
    assert_eq!(body.file_ids, "");
    // the message and the placeholder are there at once; the box is empty again
    let text = l.text();
    assert!(text.contains("What is Rust?"), "{text}");
    assert!(text.contains("Sage is thinking..."), "{text}");
    assert!(!text.contains("Hello! I am Sage"));
    assert_eq!(
        l.r.attr(find(&l.r, "textarea", ("id", "chat-input")), "value")
            .unwrap_or_default(),
        ""
    );

    l.send(Msg::TurnStarted("t1".into()));
    l.stream(StreamEvent::Delta("Rust is ".into()));
    assert!(l.text().contains("Rust is"), "{}", l.text());
    assert!(!l.text().contains("Sage is thinking..."));
    l.stream(StreamEvent::Delta("a **language**.".into()));
    assert!(
        l.r.html().contains("<strong>language</strong>"),
        "{}",
        l.r.html()
    );

    // the end of the stream: the conversation and the sidebar are read again
    l.forget();
    l.stream(StreamEvent::Done(Done {
        conversation_id: "fresh-1".into(),
        user_message_id: Some("u1".into()),
        message_id: "a1".into(),
        title: "What is Rust?".into(),
    }));
    let asked = l.asked();
    assert!(
        asked.contains(&Request::Conversation("fresh-1".into())),
        "{asked:?}"
    );
    assert!(asked.contains(&Request::Sidebar), "{asked:?}");
    // the streamed answer stays until the stored one arrives
    assert!(l.text().contains("a language."));
    l.send(Msg::Conversation(Box::new(conversation(
        "fresh-1",
        None,
        vec![
            node("u1", None, "user", "What is Rust?", &["u1"]),
            node(
                "a1",
                Some("u1"),
                "assistant",
                "Rust is a **language**.",
                &["a1"],
            ),
        ],
    ))));
    let html = l.r.html();
    assert!(html.contains("id=\"msg-a1\""), "{html}");
    assert!(!html.contains("id=\"turn-ai\""), "{html}");
    assert!(present(&l.r, "regenerate"));
    // a new chat gets its own address once it is stored
    assert_eq!(l.path(), "/sage/ui/home?conversation_id=fresh-1");
}

#[quench_test::test]
fn enter_sends_and_shift_enter_does_not() {
    let l = fresh();
    l.forget();
    l.type_into("textarea", "chat-input", "hello");
    let area = find(&l.r, "textarea", ("id", "chat-input"));
    l.r.fire(
        area,
        &Event::KeyDown(KeyEvent {
            key: "Enter".into(),
            shift: true,
            ..KeyEvent::default()
        }),
    );
    assert_eq!(l.asked(), [] as [sage_app::Request; 0]);
    l.r.fire(area, &Event::KeyDown(KeyEvent::new("Enter")));
    assert!(
        matches!(l.asked().first(), Some(Request::Send(_))),
        "{:?}",
        l.asked()
    );
}

#[quench_test::test]
fn an_empty_message_is_not_sent_and_neither_is_a_second_while_one_is_answered() {
    let l = fresh();
    l.forget();
    l.type_into("textarea", "chat-input", "   ");
    l.submit("chat-form");
    assert_eq!(l.asked(), [] as [sage_app::Request; 0]);
    l.type_into("textarea", "chat-input", "one");
    l.submit("chat-form");
    l.type_into("textarea", "chat-input", "two");
    l.submit("chat-form");
    let sends = l
        .asked()
        .iter()
        .filter(|r| matches!(r, Request::Send(_)))
        .count();
    assert_eq!(sends, 1);
}

#[quench_test::test]
fn the_send_button_becomes_a_stop_button_while_an_answer_is_written() {
    let l = fresh();
    l.type_into("textarea", "chat-input", "Tell me a story");
    l.submit("chat-form");
    l.send(Msg::TurnStarted("t1".into()));
    l.stream(StreamEvent::Delta("Once upon".into()));
    l.forget();
    l.click("button", "stop");
    assert_eq!(l.asked(), [Request::Stop("t1".into())]);
    // pressed once: it cannot be pressed again while the service ends the turn
    assert!(
        l.r.attr(find(&l.r, "button", ("id", "stop")), "disabled")
            .is_some()
    );
    l.stream(StreamEvent::Done(Done {
        conversation_id: "c".into(),
        user_message_id: None,
        message_id: "m".into(),
        title: "t".into(),
    }));
    assert!(l.text().contains("Once upon"));
}

#[quench_test::test]
fn progress_lines_show_while_the_pipeline_works() {
    let l = fresh();
    l.type_into("textarea", "chat-input", "How high is the tower?");
    l.submit("chat-form");
    l.send(Msg::TurnStarted("t1".into()));
    for (stage, detail, shown) in [
        ("planning", None, "Deciding what to look up…"),
        (
            "searching",
            Some("tower height · eiffel"),
            "Searching the web…",
        ),
        ("reading", None, "Reading sources…"),
    ] {
        l.stream(StreamEvent::Status(Status {
            stage: stage.into(),
            detail: detail.map(Into::into),
        }));
        let text = l.text();
        assert!(text.contains(shown), "{shown}: {text}");
        if let Some(d) = detail {
            assert!(text.contains(d));
        }
        assert!(
            !text.contains("Sage is thinking..."),
            "the status replaces the placeholder"
        );
    }
    l.stream(StreamEvent::Delta("330 m [1].".into()));
    l.stream(StreamEvent::Status(Status {
        stage: "checking".into(),
        detail: None,
    }));
    let text = l.text();
    assert!(text.contains("330 m [1]."), "{text}");
    assert!(
        text.contains("Checking the answer against the sources…"),
        "{text}"
    );
    // the checked answer replaces what streamed, and the status goes
    l.stream(StreamEvent::Replace(
        "330 m [1]. Not in the sources: pink.".into(),
    ));
    let text = l.text();
    assert!(text.contains("Not in the sources: pink."), "{text}");
    assert!(!text.contains("Checking the answer"));
}

#[quench_test::test]
fn a_failure_replaces_the_placeholder_with_the_error() {
    let l = fresh();
    l.type_into("textarea", "chat-input", "hi");
    l.submit("chat-form");
    l.send(Msg::TurnStarted("t1".into()));
    l.stream(StreamEvent::Failure(
        "api_error_switchboard_unavailable".into(),
    ));
    let text = l.text();
    assert!(
        text.contains("Error: The model service is unavailable"),
        "{text}"
    );
    assert!(!text.contains("Sage is thinking..."));
    assert!(text.contains("hi"), "the message stays: {text}");
    l.stream(StreamEvent::Failure("503 overloaded".into()));
    assert!(l.text().contains("Error: 503 overloaded"), "{}", l.text());
}

#[quench_test::test]
fn a_stream_that_ends_without_saying_how_is_an_error_and_a_finished_one_is_not() {
    let l = fresh();
    l.type_into("textarea", "chat-input", "hi");
    l.submit("chat-form");
    l.send(Msg::TurnStarted("t1".into()));
    l.send(Msg::StreamEnded);
    assert!(
        l.text().contains("The connection to the answer was lost."),
        "{}",
        l.text()
    );

    let l = fresh();
    l.type_into("textarea", "chat-input", "hi");
    l.submit("chat-form");
    l.send(Msg::TurnStarted("t1".into()));
    l.stream(StreamEvent::Done(Done {
        conversation_id: "fresh-1".into(),
        user_message_id: None,
        message_id: "a".into(),
        title: "hi".into(),
    }));
    l.send(Msg::StreamEnded);
    assert!(!l.text().contains("connection"));
}

#[quench_test::test]
fn a_refused_turn_leaves_no_placeholder_and_says_why() {
    let l = fresh();
    l.type_into("textarea", "chat-input", "hi");
    l.submit("chat-form");
    l.send(Msg::Rejected("api_error_empty_message".into()));
    let text = l.text();
    assert!(text.contains("The message is empty"), "{text}");
    assert!(!text.contains("Sage is thinking..."), "{text}");
}

#[quench_test::test]
fn the_navigator_has_a_dot_per_message_that_scrolls_to_it() {
    let l = open(
        "/sage/ui/home?conversation_id=c1",
        conversation("c1", None, thread()),
    );
    let dots = with_class(&l.r, "sg-dot");
    assert_eq!(dots.len(), 2);
    assert_eq!(
        l.r.attr(dots[0], "data-scroll-to").as_deref(),
        Some("msg-q1")
    );
    assert_eq!(
        l.r.attr(dots[1], "data-scroll-to").as_deref(),
        Some("msg-a2")
    );
    assert_eq!(
        l.r.attr(dots[0], "title").as_deref(),
        Some("How do I loop?")
    );
    // the newest is the active one until another is chosen
    assert_eq!(with_class(&l.r, "sg-dot-active"), vec![dots[1]]);
    l.r.fire(dots[0], &Event::Click);
    let dots = with_class(&l.r, "sg-dot");
    assert_eq!(with_class(&l.r, "sg-dot-active"), vec![dots[0]]);
    // the message the dot names is in the page
    assert!(present(&l.r, "msg-q1") && present(&l.r, "msg-a2"));
    // a turn adds its two dots
    l.type_into("textarea", "chat-input", "next");
    l.submit("chat-form");
    assert_eq!(with_class(&l.r, "sg-dot").len(), 4);
}

#[quench_test::test]
fn regenerate_replaces_the_last_answer_with_a_placeholder_and_asks_for_a_new_one() {
    let l = open(
        "/sage/ui/home?conversation_id=c1",
        conversation("c1", None, thread()),
    );
    l.forget();
    l.click("button", "regenerate");
    assert_eq!(l.asked(), vec![Request::Regenerate("a2".into())]);
    let text = l.text();
    assert!(text.contains("Sage is regenerating..."), "{text}");
    assert!(!text.contains("Use "), "the old answer gives way: {text}");
    assert!(text.contains("How do I loop?"));
    assert!(!present(&l.r, "regenerate"));
    l.send(Msg::TurnStarted("t2".into()));
    l.stream(StreamEvent::Delta("Try iterators.".into()));
    assert!(l.text().contains("Try iterators."));
}

#[quench_test::test]
fn alternatives_are_counted_and_switch_through_the_host() {
    let l = open(
        "/sage/ui/home?conversation_id=c1",
        conversation("c1", None, thread()),
    );
    assert!(l.text().contains("2/2"), "{}", l.text());
    l.forget();
    l.click("button", "prev-a2");
    assert_eq!(
        l.asked(),
        vec![Request::Switch {
            conversation_id: "c1".into(),
            target: "a1".into()
        }]
    );
    l.forget();
    l.click("button", "next-a2");
    // the last wraps around to the first
    assert_eq!(
        l.asked(),
        vec![Request::Switch {
            conversation_id: "c1".into(),
            target: "a1".into()
        }]
    );
    // a message with no alternatives has no arrows
    assert!(!present(&l.r, "prev-q1"));
}

#[quench_test::test]
fn the_last_message_of_the_person_can_be_edited_and_resubmitted() {
    let l = open(
        "/sage/ui/home?conversation_id=c1",
        conversation("c1", None, thread()),
    );
    l.click("button", "edit");
    let area = find(&l.r, "textarea", ("id", "edit-input"));
    assert_eq!(l.r.attr(area, "value").as_deref(), Some("How do I loop?"));
    // cancel puts the message back
    l.click("button", "edit-cancel");
    assert!(!present(&l.r, "edit-form"));
    l.click("button", "edit");
    l.type_into("textarea", "edit-input", "How do I iterate?");
    l.forget();
    l.submit("edit-form");
    assert_eq!(
        l.asked(),
        vec![Request::Edit {
            conversation_id: "c1".into(),
            message_id: "q1".into(),
            text: "How do I iterate?".into()
        }]
    );
    assert!(l.text().contains("Sage is thinking..."));
    // the host shows the edited message and starts the answer
    l.send(Msg::Conversation(Box::new(conversation(
        "c1",
        None,
        vec![node("q3", None, "user", "How do I iterate?", &["q1", "q3"])],
    ))));
    l.send(Msg::TurnStarted("t3".into()));
    assert!(l.text().contains("How do I iterate?"));
    assert!(l.text().contains("Sage is thinking..."));
    assert!(!present(&l.r, "edit"), "no editing while Sage answers");
}

#[quench_test::test]
fn a_conversation_is_deleted_after_a_confirmation() {
    let l = fresh();
    let menu = find(&l.r, "div", ("id", "history-item-c1"));
    let delete = descendants(&l.r, menu)
        .into_iter()
        .find(|n| {
            l.r.attr(*n, "class")
                .is_some_and(|c| c.contains("sg-delete"))
        })
        .unwrap();
    l.r.fire(delete, &Event::Click);
    let text = l.text();
    assert!(text.contains("Confirm Delete"), "{text}");
    assert!(
        text.contains("Are you sure you want to delete this conversation?"),
        "{text}"
    );
    assert!(text.contains("\"First chat\""), "{text}");
    // cancel closes it without asking
    l.forget();
    l.click("button", "dialog-cancel");
    assert!(!present(&l.r, "dialog"));
    assert_eq!(l.asked(), [] as [sage_app::Request; 0]);
    // the confirmation asks
    l.r.fire(delete_button(&l, "history-item-c1"), &Event::Click);
    l.click("button", "dialog-confirm");
    assert_eq!(l.asked(), vec![Request::DeleteConversation("c1".into())]);
    l.send(Msg::ConversationDeleted("c1".into()));
    assert!(!present(&l.r, "dialog"));
    assert!(!present(&l.r, "history-item-c1"));
}

fn delete_button(l: &Live, row: &str) -> NodeId {
    let menu = find(&l.r, "div", ("id", row));
    descendants(&l.r, menu)
        .into_iter()
        .find(|n| {
            l.r.attr(*n, "class")
                .is_some_and(|c| c.contains("sg-delete"))
        })
        .unwrap()
}

#[quench_test::test]
fn deleting_the_open_conversation_goes_to_a_new_chat() {
    let l = open(
        "/sage/ui/home?conversation_id=c1",
        conversation("c1", None, thread()),
    );
    l.send(Msg::ConversationDeleted("c1".into()));
    assert_eq!(l.path(), "/sage/ui/home");
    assert!(l.asked().contains(&Request::NewId));
}

#[quench_test::test]
fn a_project_is_created_from_a_dialog() {
    let l = fresh();
    l.click("button", "new-project");
    assert!(l.text().contains("Create New Project"), "{}", l.text());
    // a name is needed
    l.forget();
    l.submit("new-project-form");
    assert_eq!(l.asked(), [] as [sage_app::Request; 0]);
    assert!(present(&l.r, "project-error"));
    assert!(l.text().contains("A project needs a name"), "{}", l.text());
    l.type_into("input", "project-name", "  Notes ");
    l.submit("new-project-form");
    let asked = l.asked();
    let [Request::CreateProject(body)] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert_eq!(body.name, "Notes");
    l.send(Msg::ProjectCreated(project("p9", "Notes")));
    assert_eq!(l.path(), "/sage/ui/home?project_id=p9");
    assert!(!present(&l.r, "dialog"));
    assert!(l.text().contains("Notes"));
}

#[quench_test::test]
fn an_open_project_is_deleted_after_a_confirmation_and_the_page_leaves_it() {
    let l = live("/sage/ui/home?project_id=p1");
    l.send(Msg::Models(models(true)));
    l.send(Msg::NewId("n".into()));
    l.send(Msg::Projects(vec![
        project("p1", "Atlas"),
        project("p2", "Borealis"),
    ]));
    assert!(present(&l.r, "project-delete-open"));
    l.forget();
    l.click("button", "project-delete-open");
    let text = l.text();
    assert!(
        text.contains("This deletes the project with all its chats and files"),
        "{text}"
    );
    assert!(text.contains("\"Atlas\""), "{text}");
    // cancel closes it without asking
    l.click("button", "dialog-cancel");
    assert!(!present(&l.r, "dialog"));
    assert_eq!(l.asked(), [] as [sage_app::Request; 0]);
    // the confirmation asks
    l.click("button", "project-delete-open");
    l.click("button", "dialog-confirm");
    assert_eq!(l.asked(), vec![Request::DeleteProject("p1".into())]);
    l.send(Msg::ProjectDeleted("p1".into()));
    assert!(!present(&l.r, "dialog"));
    assert!(!present(&l.r, "project-p1") && present(&l.r, "project-p2"));
    assert_eq!(l.path(), "/sage/ui/home");
}

#[quench_test::test]
fn the_open_project_lists_its_files_which_can_be_deleted() {
    let l = live("/sage/ui/home?project_id=p1");
    assert!(
        l.asked().contains(&Request::ProjectFiles("p1".into())),
        "{:?}",
        l.asked()
    );
    l.send(Msg::Models(models(true)));
    l.send(Msg::NewId("n".into()));
    l.send(Msg::Projects(vec![project("p1", "Atlas")]));
    l.send(Msg::ProjectFiles {
        project_id: "p1".into(),
        files: vec![
            file("f1", "spec.txt", "ready"),
            file("f2", "draft.pdf", "processing"),
        ],
    });
    // collapsed, with a count
    assert!(present(&l.r, "project-files"));
    assert!(
        l.text().contains("Files") && l.text().contains('2'),
        "{}",
        l.text()
    );
    assert!(!present(&l.r, "file-item-f1"));
    l.click("button", "files-toggle");
    assert!(present(&l.r, "file-item-f1") && present(&l.r, "file-item-f2"));
    let html = l.r.html();
    assert!(
        html.contains("href=\"/sage/api/v1/files/f1/download\""),
        "{html}"
    );
    // a file that is not ready wears its status
    assert!(l.text().contains("processing"), "{}", l.text());
    l.r.fire(delete_button(&l, "file-item-f1"), &Event::Click);
    assert!(
        l.text()
            .contains("Are you sure you want to delete this file?")
    );
    assert!(l.text().contains("\"spec.txt\""));
    l.forget();
    l.click("button", "dialog-confirm");
    assert_eq!(l.asked(), vec![Request::DeleteFile("f1".into())]);
    l.send(Msg::FileGone("f1".into()));
    assert!(!present(&l.r, "file-item-f1"));
    assert!(!present(&l.r, "dialog"));
}

#[quench_test::test]
fn an_empty_project_says_so() {
    let l = live("/sage/ui/home?project_id=p1");
    l.send(Msg::Models(models(true)));
    l.send(Msg::Projects(vec![project("p1", "Atlas")]));
    l.send(Msg::ProjectFiles {
        project_id: "p1".into(),
        files: vec![],
    });
    l.click("button", "files-toggle");
    assert!(
        l.text().contains("No files uploaded for this project."),
        "{}",
        l.text()
    );
}

fn uploaded(name: &str, status: u16, body: &str) -> String {
    quench_serde::json::to_string(
        &quench_serde::json!({"name": name, "status": status, "body": body}),
    )
}

#[quench_test::test]
fn the_shells_upload_report_stages_a_chip_that_is_polled_and_sent_with_the_message() {
    let l = fresh();
    // the picker carries what the shell's script needs
    let picker = find(&l.r, "input", ("id", "composer-file-input"));
    assert_eq!(
        l.r.attr(picker, "data-upload-url").as_deref(),
        Some("/sage/api/v1/files/staged")
    );
    assert_eq!(
        l.r.attr(picker, "data-upload-fields").as_deref(),
        Some(r#"{"conversation_id":"fresh-1"}"#)
    );
    assert_eq!(
        l.r.attr(picker, "data-upload-result").as_deref(),
        Some("upload-result")
    );
    assert_eq!(l.r.attr(picker, "accept").as_deref(), Some(".txt,.pdf"));

    let body = quench_serde::json::to_string(&file("f1", "notes.txt", "uploaded"));
    l.type_into("input", "upload-result", &uploaded("notes.txt", 201, &body));
    let text = l.text();
    assert!(
        text.contains("notes.txt") && text.contains("queued"),
        "{text}"
    );
    // a file being processed is asked after every two seconds until it is ready
    l.forget();
    tick(2_000.0);
    assert_eq!(l.asked(), vec![Request::FileStatus("f1".into())]);
    l.send(Msg::File(file("f1", "notes.txt", "processing")));
    assert!(l.text().contains("processing"));
    l.forget();
    tick(2_000.0);
    assert_eq!(l.asked(), vec![Request::FileStatus("f1".into())]);
    l.send(Msg::File(file("f1", "notes.txt", "ready")));
    assert!(l.text().contains("ready"));
    l.forget();
    tick(2_000.0);
    assert!(l.asked().is_empty(), "a ready file is left alone");
    // it goes with the message, and the composer is empty again
    l.type_into("textarea", "chat-input", "summarise it");
    l.submit("chat-form");
    let Request::Send(body) = &l.asked()[0] else {
        panic!("{:?}", l.asked());
    };
    assert_eq!(body.file_ids, "f1");
    assert!(
        !present(&l.r, "chip-f1")
            || with_class(&l.r, "sg-pending")
                .iter()
                .all(|p| descendants(&l.r, *p).is_empty())
    );
}

#[quench_test::test]
fn a_staged_chip_can_be_retried_and_removed_and_a_refused_upload_says_why() {
    let l = fresh();
    let mut failed = file("f1", "bad.pdf", "failed");
    failed.error_message = Some("no text".into());
    let body = quench_serde::json::to_string(&failed);
    l.type_into("input", "upload-result", &uploaded("bad.pdf", 201, &body));
    assert!(l.text().contains("failed"));
    l.forget();
    let retry = with_class(&l.r, "sg-retry");
    assert_eq!(retry.len(), 1);
    l.r.fire(retry[0], &Event::Click);
    assert_eq!(l.asked(), vec![Request::Reprocess("f1".into())]);
    l.forget();
    l.r.fire(with_class(&l.r, "sg-remove")[0], &Event::Click);
    assert_eq!(l.asked(), vec![Request::DeleteFile("f1".into())]);
    l.send(Msg::FileGone("f1".into()));
    assert_eq!(
        with_class(&l.r, "sg-chip"),
        [] as [quench_ui::test_renderer::NodeId; 0]
    );

    l.type_into(
        "input",
        "upload-result",
        &uploaded("big.zip", 400, "api_error_unsupported_file_type"),
    );
    assert!(l.text().contains("Unsupported file type"), "{}", l.text());
}

#[quench_test::test]
fn without_a_model_the_composer_is_disabled_and_says_so() {
    let l = live("/sage/ui/home");
    let mut none = models(true);
    none.instances.clear();
    l.send(Msg::Models(none));
    l.send(Msg::NewId("n".into()));
    assert!(present(&l.r, "no-model"));
    assert!(
        l.text()
            .contains("No model is currently selected or available.")
    );
    assert!(l.text().contains("No models available"));
    assert!(
        l.r.attr(find(&l.r, "button", ("id", "send")), "disabled")
            .is_some()
    );
}

#[quench_test::test]
fn switching_conversation_resets_the_screen_and_asks_for_the_new_one() {
    let l = open(
        "/sage/ui/home?conversation_id=c1",
        conversation("c1", None, thread()),
    );
    l.forget();
    l.r.fire(
        find(
            &l.r,
            "a",
            ("href", "/sage/ui/home?conversation_id=c3&project_id=p1"),
        ),
        &Event::Click,
    );
    assert_eq!(l.path(), "/sage/ui/home?conversation_id=c3&project_id=p1");
    let asked = l.asked();
    assert!(asked.contains(&Request::StopStream), "{asked:?}");
    assert!(
        asked.contains(&Request::Conversation("c3".into())),
        "{asked:?}"
    );
    assert!(
        asked.contains(&Request::ProjectFiles("p1".into())),
        "{asked:?}"
    );
    assert!(!l.text().contains("How do I loop?"));
    // the new chat button starts a clean one
    l.forget();
    l.r.fire(find(&l.r, "a", ("id", "new-chat")), &Event::Click);
    assert!(l.asked().contains(&Request::NewId), "{:?}", l.asked());
}

#[quench_test::test]
fn the_banner_shows_a_lost_session_a_failure_and_a_refusal() {
    let l = fresh();
    l.send(Msg::Rejected("api_error_file_too_large".into()));
    assert!(
        l.text().contains("File exceeds the maximum allowed size"),
        "{}",
        l.text()
    );
    l.send(Msg::Failed("cannot reach the service: down".into()));
    assert!(l.text().contains("cannot reach the service: down"));
    l.send(Msg::SignedOut);
    assert!(l.text().contains("Your session ended."));
    let sign_in = find(&l.r, "a", ("id", "sign-in"));
    assert_eq!(l.r.attr(sign_in, "href").as_deref(), Some("/sage/ui/login"));
}

#[quench_test::test]
fn the_language_follows_the_picker_and_is_kept_by_the_host() {
    let l = fresh();
    l.forget();
    l.r.fire(
        find(&l.r, "select", ("id", "language")),
        &Event::Input("de-DE".into()),
    );
    assert_eq!(l.asked(), vec![Request::Language("de-DE".into())]);
    assert!(
        l.text().contains("Neuer Chat") || l.text().contains("Neu"),
        "{}",
        l.text()
    );
}

#[quench_test::test]
fn an_unknown_address_is_not_found() {
    let l = live("/sage/ui/nowhere");
    assert!(present(&l.r, "not-found"));
}

quench_test::main!();

fn menu_action(l: &Live, row: &str, action: &str) -> NodeId {
    let menu = find(&l.r, "div", ("id", row));
    descendants(&l.r, menu)
        .into_iter()
        .find(|n| l.r.attr(*n, "data-action").as_deref() == Some(action))
        .unwrap_or_else(|| panic!("no {action} in {row}"))
}

#[quench_test::test]
fn history_is_listed_under_how_long_ago_each_chat_was_used() {
    let l = fresh();
    let mut recent = item("c9", "Today's chat", None);
    recent.updated_at = "2026-12-06T08:00:00Z".into();
    let mut yesterday = item("c8", "Yesterday's chat", None);
    yesterday.updated_at = "2026-12-05T08:00:00Z".into();
    l.send(Msg::Conversations(vec![
        recent,
        yesterday,
        item("c1", "First chat", None),
    ]));
    let text = l.text();
    let at = |needle: &str| {
        text.find(needle)
            .unwrap_or_else(|| panic!("{needle}: {text}"))
    };
    assert!(at("Today") < at("Today's chat"));
    assert!(at("Today's chat") < at("Yesterday"));
    assert!(at("Yesterday's chat") < at("Older"));
    assert!(at("Older") < at("First chat"));
}

#[quench_test::test]
fn a_chat_is_renamed_from_its_menu() {
    let l = fresh();
    l.r.fire(menu_action(&l, "history-item-c1", "rename"), &Event::Click);
    assert!(l.text().contains("Rename chat"));
    // the input starts with the current title
    assert_eq!(
        l.r.attr(find(&l.r, "input", ("id", "rename-input")), "value")
            .as_deref(),
        Some("First chat")
    );
    l.forget();
    l.type_into("input", "rename-input", "   ");
    l.submit("rename-form");
    assert_eq!(l.asked(), [] as [Request; 0], "a blank title is not sent");
    l.type_into("input", "rename-input", "Trip to Gdańsk");
    l.submit("rename-form");
    assert_eq!(
        l.asked(),
        vec![Request::Rename {
            id: "c1".into(),
            title: "Trip to Gdańsk".into()
        }]
    );
    l.send(Msg::Renamed(item("c1", "Trip to Gdańsk", None)));
    assert!(!present(&l.r, "dialog"));
    assert!(l.text().contains("Trip to Gdańsk"));
    assert!(!l.text().contains("First chat"));
}

#[quench_test::test]
fn searching_filters_at_once_and_asks_the_service_after_a_pause() {
    let l = fresh();
    l.forget();
    l.type_into("input", "search-input", "x");
    tick(400.0);
    assert_eq!(
        l.asked(),
        [] as [Request; 0],
        "one character is not a search"
    );
    l.type_into("input", "search-input", "first");
    // the titles that match show at once
    assert!(l.text().contains("First chat"));
    assert!(!l.text().contains("In Atlas"));
    tick(100.0);
    assert_eq!(l.asked(), [] as [Request; 0], "typing is not a request");
    tick(300.0);
    assert_eq!(l.asked(), vec![Request::Search("first".into())]);
    // what the service found (a chat whose messages contain the text) replaces the list
    l.send(Msg::Found {
        query: "first".into(),
        items: vec![item("c3", "In Atlas", Some("p1"))],
    });
    assert!(l.text().contains("In Atlas"));
    assert!(!l.text().contains("First chat"));
    // an answer to an earlier text is not shown
    l.send(Msg::Found {
        query: "fir".into(),
        items: vec![],
    });
    assert!(l.text().contains("In Atlas"));
    // nothing found says so; clearing the box brings the history back
    l.type_into("input", "search-input", "zzz");
    assert!(l.text().contains("No chats found"));
    l.type_into("input", "search-input", "");
    assert!(l.text().contains("First chat") && l.text().contains("In Atlas"));
}

#[quench_test::test]
fn a_citation_links_to_its_source_and_code_is_highlighted() {
    let mut answer = node(
        "a",
        Some("q"),
        "assistant",
        "The tower is 330 m [1], some say more [2, 3].\n\n```rust\nfn main() { let x = 1; }\n```",
        &["a"],
    );
    answer.sources = vec![
        Source {
            file_name: "[2] b.example".into(),
            chunk_index: None,
            detail: Some("https://b.example/page".into()),
            similarity: None,
        },
        Source {
            file_name: "[10] j.example".into(),
            chunk_index: None,
            detail: Some("https://j.example/".into()),
            similarity: None,
        },
        Source {
            file_name: "[1] a.example".into(),
            chunk_index: None,
            detail: Some("https://a.example/".into()),
            similarity: None,
        },
    ];
    let l = open(
        "/sage/ui/home?conversation_id=c1",
        conversation(
            "c1",
            None,
            vec![node("q", None, "user", "How tall?", &["q"]), answer],
        ),
    );
    let html = l.r.html();
    // [1] and [2] link to their pages; [3] has no source and stays text; the shape of the text is kept
    assert!(html.contains("href=\"https://a.example/\""), "{html}");
    assert!(html.contains("href=\"https://b.example/page\""), "{html}");
    assert!(l.text().contains("[1]"), "{}", l.text());
    assert!(l.text().contains("[2, 3]"), "{}", l.text());
    assert_eq!(with_class(&l.r, "sg-cite").len(), 2);
    // the sources are listed in the order they are cited
    let text = l.text();
    assert!(text.find("[1] a.example") < text.find("[2] b.example"));
    assert!(text.find("[2] b.example") < text.find("[10] j.example"));
    // code: the keywords and the number are coloured, the copy source is still the plain code
    assert_ne!(with_class(&l.r, "sg-tk-kw").len(), 0);
    assert_ne!(with_class(&l.r, "sg-tk-num").len(), 0);
    assert!(text.contains("fn main() { let x = 1; }"), "{text}");
}

#[quench_test::test]
fn custom_instructions_are_edited_for_the_person_and_for_a_project() {
    let l = fresh();
    l.send(Msg::Instructions(sage_core::Instructions {
        instructions: "Call me Captain.".into(),
    }));
    // the person's own: the dialog starts with what is stored and saves what is typed
    l.click("button", "instructions-open");
    assert!(l.text().contains("Custom instructions"));
    assert_eq!(
        l.r.attr(
            find(&l.r, "textarea", ("id", "instructions-input")),
            "value"
        )
        .as_deref(),
        Some("Call me Captain.")
    );
    l.forget();
    l.type_into("textarea", "instructions-input", "Be brief.");
    l.submit("instructions-form");
    assert_eq!(
        l.asked(),
        vec![Request::SaveInstructions {
            project_id: None,
            text: "Be brief.".into()
        }]
    );
    l.send(Msg::Instructions(sage_core::Instructions {
        instructions: "Be brief.".into(),
    }));
    assert!(!present(&l.r, "dialog"));
    l.click("button", "instructions-open");
    assert_eq!(
        l.r.attr(
            find(&l.r, "textarea", ("id", "instructions-input")),
            "value"
        )
        .as_deref(),
        Some("Be brief.")
    );
    l.click("button", "dialog-cancel");
    assert!(!present(&l.r, "project-instructions-open"));
}

#[quench_test::test]
fn a_project_has_instructions_of_its_own() {
    let l = live("/sage/ui/home?project_id=p1");
    l.send(Msg::Models(models(true)));
    l.send(Msg::NewId("n".into()));
    let mut atlas = project("p1", "Atlas");
    atlas.instructions = "Metric units.".into();
    l.send(Msg::Projects(vec![atlas.clone()]));
    l.click("button", "project-instructions-open");
    assert!(l.text().contains("Project instructions"));
    assert_eq!(
        l.r.attr(
            find(&l.r, "textarea", ("id", "instructions-input")),
            "value"
        )
        .as_deref(),
        Some("Metric units.")
    );
    l.forget();
    l.type_into("textarea", "instructions-input", "Use bullet points.");
    l.submit("instructions-form");
    assert_eq!(
        l.asked(),
        vec![Request::SaveInstructions {
            project_id: Some("p1".into()),
            text: "Use bullet points.".into()
        }]
    );
    atlas.instructions = "Use bullet points.".into();
    l.send(Msg::ProjectUpdated(atlas));
    assert!(!present(&l.r, "dialog"));
}

#[quench_test::test]
fn a_conversation_is_exported_as_markdown_or_printed_as_pdf() {
    let mut answer = node("a", Some("q"), "assistant", "It is **330 m** [1].", &["a"]);
    answer.sources = vec![Source {
        file_name: "[1] example.com".into(),
        chunk_index: None,
        detail: Some("https://example.com/a".into()),
        similarity: None,
    }];
    let l = open(
        "/sage/ui/home?conversation_id=c1",
        conversation(
            "c1",
            None,
            vec![node("q", None, "user", "How tall?", &["q"]), answer],
        ),
    );
    // PDF is the browser's print of the page: the button only carries the hook the shell's script reads
    assert!(
        l.r.attr(find(&l.r, "button", ("id", "export-pdf")), "data-print")
            .is_some()
    );
    l.click("button", "export-markdown");
    let downloads = CLOCK.with(|c| c.borrow().clone().unwrap().downloads());
    assert_eq!(downloads.len(), 1);
    let (name, mime, bytes) = &downloads[0];
    assert_eq!(name, "First-chat-2026-12-06.md");
    assert!(mime.starts_with("text/markdown"));
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(text.starts_with("# First chat\n"), "{text}");
    assert!(text.contains("## You\n\nHow tall?"), "{text}");
    assert!(
        text.contains("**330 m** [\\[1\\]](https://example.com/a)"),
        "{text}"
    );
    assert!(text.contains("**Sources**"), "{text}");

    l.click("button", "export-json");
    let downloads = CLOCK.with(|c| c.borrow().clone().unwrap().downloads());
    let (name, mime, bytes) = downloads.last().unwrap();
    assert_eq!(name, "First-chat-2026-12-06.json");
    assert_eq!(mime, "application/json");
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(text.contains("\"title\": \"First chat\""), "{text}");
    assert!(text.contains("\"content\": \"How tall?\""), "{text}");
}

#[quench_test::test]
fn an_empty_chat_has_nothing_to_export() {
    let l = fresh();
    assert!(!present(&l.r, "export-markdown"));
}

fn page_chat(answers: &[&str]) -> Live {
    let mut nodes = vec![node("q", None, "user", "make a page", &["q"])];
    let mut parent = "q".to_string();
    for (i, text) in answers.iter().enumerate() {
        let id = format!("a{i}");
        nodes.push(node(&id, Some(&parent), "assistant", text, &[&id]));
        parent = id;
    }
    open(
        "/sage/ui/home?conversation_id=c1",
        conversation("c1", None, nodes),
    )
}

fn open_buttons(l: &Live) -> Vec<NodeId> {
    with_class(&l.r, "sg-open")
}

fn data_page(l: &Live) -> String {
    l.r.attr(find(&l.r, "iframe", ("id", "canvas-preview")), "data-page")
        .expect("the page the frame runs")
}

#[quench_test::test]
fn a_page_opens_in_the_canvas_in_a_sandbox_and_a_snippet_does_not() {
    let l = page_chat(&["Here:\n\n```html\n<h1>Hi</h1>\n```\n\nand\n\n```rust\nfn main() {}\n```"]);
    assert_eq!(open_buttons(&l).len(), 1, "only the page can be opened");
    assert!(!present(&l.r, "canvas"));
    l.r.fire(open_buttons(&l)[0], &Event::Click);
    assert!(present(&l.r, "canvas"));
    let frame = find(&l.r, "iframe", ("id", "canvas-preview"));
    // no same-origin right: the page has no way into the app
    assert_eq!(l.r.attr(frame, "sandbox").as_deref(), Some("allow-scripts"));
    assert!(l.r.attr(frame, "data-sandbox").is_some());
    assert_eq!(
        l.r.attr(frame, "src").as_deref(),
        Some("/sage/ui/assets/sandbox.html")
    );
    assert_eq!(data_page(&l), "<h1>Hi</h1>");
    l.click("button", "canvas-close");
    assert!(!present(&l.r, "canvas"));
}

#[quench_test::test]
fn versions_are_the_pages_of_the_conversation_and_can_be_stepped_through() {
    let l = page_chat(&[
        "```html\n<p>one</p>\n```",
        "Better:\n\n```html\n<p>two</p>\n```",
    ]);
    l.r.fire(open_buttons(&l)[1], &Event::Click);
    assert_eq!(data_page(&l), "<p>two</p>");
    assert!(l.text().contains("Version 2/2"), "{}", l.text());
    assert!(
        l.r.attr(find(&l.r, "button", ("id", "canvas-next")), "disabled")
            .is_some()
    );
    l.click("button", "canvas-prev");
    assert_eq!(data_page(&l), "<p>one</p>");
    assert!(l.text().contains("Version 1/2"));
    l.click("button", "canvas-next");
    assert_eq!(data_page(&l), "<p>two</p>");
}

#[quench_test::test]
fn the_code_can_be_edited_run_again_downloaded_and_quoted_into_the_message() {
    let l = page_chat(&["```html\n<p>one</p>\n```"]);
    l.r.fire(open_buttons(&l)[0], &Event::Click);
    l.click("button", "canvas-tab-code");
    assert!(!present(&l.r, "canvas-preview"));
    assert_eq!(
        l.r.attr(find(&l.r, "textarea", ("id", "canvas-text")), "value")
            .as_deref(),
        Some("<p>one</p>")
    );
    l.type_into("textarea", "canvas-text", "<p>mine</p>");
    // back to the preview: it runs what was typed
    l.click("button", "canvas-tab-preview");
    assert_eq!(data_page(&l), "<p>mine</p>");
    // quoting it into the message being written
    l.type_into("textarea", "chat-input", "make the text red");
    l.click("button", "canvas-quote");
    let said =
        l.r.attr(find(&l.r, "textarea", ("id", "chat-input")), "value")
            .unwrap();
    assert!(
        said.starts_with("make the text red\n\nHere is my current version:"),
        "{said}"
    );
    assert!(said.contains("```html\n<p>mine</p>\n```"), "{said}");
    // downloading
    l.click("button", "canvas-download");
    let downloads = CLOCK.with(|c| c.borrow().clone().unwrap().downloads());
    assert_eq!(downloads.len(), 1);
    assert_eq!(downloads[0].0, "artifact.html");
    assert_eq!(downloads[0].2, b"<p>mine</p>");
}

#[quench_test::test]
fn a_document_is_drawn_as_text_and_long_code_opens_without_a_preview() {
    let long = "let x = 1;\n".repeat(14);
    let l = page_chat(&[&format!(
        "```markdown\n# Plan\n\n- one\n```\n\n```rust\n{long}```"
    )]);
    assert_eq!(open_buttons(&l).len(), 2);
    l.r.fire(open_buttons(&l)[0], &Event::Click);
    assert!(!present(&l.r, "iframe-none"));
    assert!(
        with_class(&l.r, "sg-canvas-frame").is_empty(),
        "a document is not run"
    );
    assert!(present(&l.r, "canvas-preview"));
    l.r.fire(open_buttons(&l)[1], &Event::Click);
    assert!(
        !present(&l.r, "canvas-tab-preview"),
        "long code has only its text"
    );
    assert!(present(&l.r, "canvas-text"));
}

#[quench_test::test]
fn an_artifact_being_written_opens_the_canvas_as_growing_text_and_shows_the_page_when_stored() {
    let l = fresh();
    l.type_into("textarea", "chat-input", "make a page");
    l.submit("chat-form");
    l.send(Msg::TurnStarted("t1".into()));
    l.stream(StreamEvent::Delta("Sure:\n\n```html\n<h1>H".into()));
    assert!(present(&l.r, "canvas"), "{}", l.r.html());
    let code = find(&l.r, "textarea", ("id", "canvas-text"));
    assert_eq!(l.r.attr(code, "value").as_deref(), Some("<h1>H"));
    l.stream(StreamEvent::Delta("i</h1>\n```".into()));
    assert_eq!(
        l.r.attr(find(&l.r, "textarea", ("id", "canvas-text")), "value")
            .as_deref(),
        Some("<h1>Hi</h1>")
    );
    // closing the panel is respected for the rest of the answer
    l.click("button", "canvas-close");
    l.stream(StreamEvent::Delta("\n\nDone.".into()));
    assert!(!present(&l.r, "canvas"));
    // stored: the page itself shows
    l.stream(StreamEvent::Done(Done {
        conversation_id: "fresh-1".into(),
        user_message_id: Some("u1".into()),
        message_id: "a1".into(),
        title: "t".into(),
    }));
    l.send(Msg::Conversation(Box::new(conversation(
        "fresh-1",
        None,
        vec![
            node("u1", None, "user", "make a page", &["u1"]),
            node(
                "a1",
                Some("u1"),
                "assistant",
                "Sure:\n\n```html\n<h1>Hi</h1>\n```\n\nDone.",
                &["a1"],
            ),
        ],
    ))));
    assert_eq!(data_page(&l), "<h1>Hi</h1>");
}

#[quench_test::test]
fn an_edit_answer_becomes_the_next_version_and_opens() {
    let l = page_chat(&["```html\n<p>one</p>\n```"]);
    l.send(Msg::Conversation(Box::new(conversation(
        "c1",
        None,
        vec![
            node("q", None, "user", "make a page", &["q"]),
            node(
                "a0",
                Some("q"),
                "assistant",
                "```html\n<p>one</p>\n```",
                &["a0"],
            ),
            node("q2", Some("a0"), "user", "change it", &["q2"]),
            node(
                "a1",
                Some("q2"),
                "assistant",
                "```edit:html\n<<<<<<< SEARCH\none\n=======\ntwo\n>>>>>>> REPLACE\n```",
                &["a1"],
            ),
        ],
    ))));
    // not a finished turn: nothing opens by itself, but the version is there to step to
    l.r.fire(open_buttons(&l)[0], &Event::Click);
    assert!(l.text().contains("Version 1/2"), "{}", l.text());
    l.click("button", "canvas-next");
    assert_eq!(data_page(&l), "<p>two</p>");
}

#[quench_test::test]
fn a_diagram_opens_as_a_drawing_and_an_unnamed_page_is_found() {
    let l = page_chat(&[
        "```mermaid\ngraph TD\nA[Start] --> B[End]\n```\n\n```\n<!doctype html><p>x</p>\n```",
    ]);
    assert_eq!(open_buttons(&l).len(), 2);
    l.r.fire(open_buttons(&l)[0], &Event::Click);
    let page = data_page(&l);
    assert!(page.contains("<svg") && page.contains("Start"), "{page}");
    l.r.fire(open_buttons(&l)[1], &Event::Click);
    assert_eq!(data_page(&l), "<!doctype html><p>x</p>");
}

fn share_info(token: &str, conversation: &str, title: &str) -> sage_core::ShareInfo {
    sage_core::ShareInfo {
        token: token.into(),
        conversation_id: conversation.into(),
        title: title.into(),
        created_at: "2026-12-06T10:00:00Z".into(),
    }
}

#[quench_test::test]
fn a_chat_is_shared_by_a_link_that_is_copied_updated_and_stopped() {
    let l = page_chat(&["hello"]);
    l.forget();
    l.click("button", "share-open");
    // the links are read, and with none yet the dialog offers to make one
    assert!(l.asked().contains(&Request::Shares), "{:?}", l.asked());
    assert!(present(&l.r, "share-create") && !present(&l.r, "share-link"));
    l.forget();
    l.click("button", "share-create");
    assert_eq!(l.asked(), vec![Request::Share("c1".into())]);
    // the host answers with the links: the dialog shows the address and offers copy, update and stop
    l.send(Msg::Shares(vec![share_info("tok123", "c1", "t")]));
    let link = find(&l.r, "a", ("id", "share-link"));
    assert_eq!(
        l.r.attr(link, "href").as_deref(),
        Some("/sage/ui/shared/tok123")
    );
    let copy = find(&l.r, "button", ("id", "share-copy"));
    assert_eq!(
        l.r.attr(copy, "data-copy-path").as_deref(),
        Some("/sage/ui/shared/tok123")
    );
    assert!(l.text().contains("2026-12-06"), "{}", l.text());
    l.forget();
    l.click("button", "share-update");
    l.click("button", "share-stop");
    assert_eq!(
        l.asked(),
        vec![Request::Share("c1".into()), Request::Unshare("c1".into())]
    );
    l.send(Msg::Shares(Vec::new()));
    assert!(present(&l.r, "share-create"));
}

#[quench_test::test]
fn links_are_listed_and_stopped_one_by_one_or_in_bulk() {
    let l = fresh();
    l.forget();
    l.click("button", "links-open");
    assert!(l.asked().contains(&Request::Shares));
    assert!(present(&l.r, "links-empty"));
    l.send(Msg::Shares(vec![
        share_info("aaa", "c1", "First"),
        share_info("bbb", "c2", "Second"),
        share_info("ccc", "c3", "Third"),
    ]));
    assert!(l.text().contains("Second"), "{}", l.text());
    // nothing ticked: the bulk button does nothing yet
    assert!(
        l.r.attr(find(&l.r, "button", ("id", "links-stop")), "disabled")
            .is_some()
    );
    let picks = with_class(&l.r, "sg-pick");
    assert_eq!(picks.len(), 3);
    l.r.fire(picks[0], &Event::Click);
    l.r.fire(picks[2], &Event::Click);
    l.forget();
    l.click("button", "links-stop");
    assert_eq!(
        l.asked(),
        vec![Request::UnshareMany(vec!["aaa".into(), "ccc".into()])]
    );
    // select all ticks everything, and again clears it
    l.click("button", "select-all");
    l.forget();
    l.click("button", "links-stop");
    assert_eq!(
        l.asked(),
        vec![Request::UnshareMany(vec![
            "aaa".into(),
            "bbb".into(),
            "ccc".into()
        ])]
    );
    // a link stopped by the host leaves the list and the ticks
    l.send(Msg::Shares(vec![share_info("bbb", "c2", "Second")]));
    assert_eq!(with_class(&l.r, "sg-pick").len(), 1);
}

#[quench_test::test]
fn memory_is_shown_switched_added_and_forgotten() {
    let l = fresh();
    l.forget();
    l.click("button", "memory-open");
    assert!(l.asked().contains(&Request::Memory));
    assert!(l.text().contains("Loading"), "{}", l.text());
    let item = |id: &str, text: &str| sage_core::MemoryItem {
        id: id.into(),
        text: text.into(),
        created_at: "2026-12-06T10:00:00Z".into(),
    };
    l.send(Msg::Memory(sage_core::MemoryView {
        enabled: true,
        items: vec![
            item("m1", "The user writes Rust."),
            item("m2", "The user keeps bees."),
        ],
    }));
    assert!(l.text().contains("The user keeps bees."), "{}", l.text());
    l.forget();
    l.click("input", "memory-switch");
    assert_eq!(l.asked(), vec![Request::SwitchMemory(false)]);
    // adding: the text goes to the host, an empty one does not
    l.forget();
    l.submit("memory-form");
    assert_eq!(l.asked(), Vec::<Request>::new());
    l.type_into("input", "memory-input", "  I live in Gdansk ");
    l.submit("memory-form");
    assert_eq!(
        l.asked(),
        vec![Request::AddMemory("  I live in Gdansk ".into())]
    );
    // forgetting one, the ticked ones, and all
    l.forget();
    l.r.fire(with_class(&l.r, "sg-icon-btn")[0], &Event::Click);
    assert_eq!(l.asked(), vec![Request::ForgetMemories(vec!["m1".into()])]);
    l.forget();
    l.r.fire(with_class(&l.r, "sg-pick")[1], &Event::Click);
    l.click("button", "memory-forget-selected");
    l.click("button", "memory-forget-all");
    assert_eq!(
        l.asked(),
        vec![
            Request::ForgetMemories(vec!["m2".into()]),
            Request::ForgetMemories(vec!["m1".into(), "m2".into()]),
        ]
    );
    // the host's answer replaces the list and clears the box
    l.send(Msg::Memory(sage_core::MemoryView {
        enabled: false,
        items: Vec::new(),
    }));
    assert!(present(&l.r, "memory-empty"));
}

#[quench_test::test]
fn chats_are_chosen_and_deleted_in_bulk_after_a_confirmation() {
    let l = fresh();
    l.click("button", "select-chats");
    assert!(present(&l.r, "selection-toolbar"));
    // rows get a checkbox instead of a menu; nothing ticked, nothing to delete
    let picks = with_class(&l.r, "sg-pick");
    assert!(picks.len() >= 3, "{}", picks.len());
    assert!(
        l.r.attr(find(&l.r, "button", ("id", "delete-selected")), "disabled")
            .is_some()
    );
    l.r.fire(picks[0], &Event::Click);
    l.click("button", "delete-selected");
    assert!(present(&l.r, "delete-many-text"));
    assert!(l.text().contains("Delete 1 chats?"), "{}", l.text());
    // cancelling deletes nothing
    l.forget();
    l.click("button", "dialog-cancel");
    assert_eq!(l.asked(), Vec::<Request>::new());
    // select all, delete: one request with every chat
    l.click("button", "select-all");
    l.click("button", "delete-selected");
    l.click("button", "dialog-confirm");
    let asked = l.asked();
    let Some(Request::DeleteConversations(ids)) = asked.last() else {
        panic!("{asked:?}");
    };
    assert!(ids.len() >= 3 && ids.contains(&"c1".to_string()), "{ids:?}");
    // leaving selection mode shows the menus again
    assert!(!present(&l.r, "selection-toolbar"));
}
