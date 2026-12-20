#![allow(clippy::unwrap_used, clippy::too_many_lines, clippy::type_complexity)]

use std::cell::RefCell;
use std::rc::Rc;

use quench_core::future::block_on;
use scriptorium_app::live::Kind;
use scriptorium_app::{Msg, Request};
use scriptorium_core::{BookQuery, SetProgress};
use scriptorium_web::client::{
    Boxed, Client, HttpRequest, HttpResponse, Transport, base_of, segment,
};

type Handler = Box<dyn Fn(&HttpRequest) -> (u16, String)>;
type Seen = Rc<RefCell<Vec<(String, String)>>>;

/// A service that answers from a function and remembers what it was asked.
struct Standin {
    seen: Seen,
    handler: Handler,
}

impl Transport for Standin {
    fn send(&self, request: HttpRequest) -> Boxed<'_, Result<HttpResponse, String>> {
        let (status, body) = (self.handler)(&request);
        self.seen
            .borrow_mut()
            .push((request.method.to_string(), request.path));
        Box::pin(async move { Ok(HttpResponse { status, body }) })
    }
}

fn standin(handler: impl Fn(&HttpRequest) -> (u16, String) + 'static) -> (Client<Standin>, Seen) {
    let seen: Seen = Rc::default();
    (
        Client::new(Standin {
            seen: seen.clone(),
            handler: Box::new(handler),
        }),
        seen,
    )
}

const BOOK: &str = r#"{"id":"b1","title":"Solo","authors":[{"id":"a1","name":"Vasily Mahanenko","count":0}],"series":null,"series_index":null,"year":2025,"collection":{"id":"ebooks","name":"ebooks","count":0},"formats":["epub"],"tags":[],"has_cover":false,"cover_rev":0,"status":"unread","percent":0}"#;

#[quench_test::test]
fn the_prefix_is_what_comes_before_ui() {
    assert_eq!(base_of("/scriptorium/ui/home"), "/scriptorium");
    assert_eq!(base_of("/ui/books/b1"), "");
    assert_eq!(base_of("/scriptorium/ui"), "/scriptorium");
}

#[quench_test::test]
fn a_segment_is_percent_encoded() {
    assert_eq!(segment("a/b c"), "a%2Fb%20c");
}

#[quench_test::test]
fn startup_asks_who_the_person_is() {
    let (client, seen) = standin(|_| (200, r#"{"username":"ola"}"#.to_string()));
    let out = block_on(client.execute(Request::Startup));
    assert_eq!(out, [Msg::Me("ola".into())]);
    assert_eq!(
        seen.borrow()[0],
        ("GET".to_string(), "/api/v1/me".to_string())
    );
}

#[quench_test::test]
fn a_query_is_sent_with_its_page() {
    let (client, seen) = standin(|_| (200, r#"{"books":[],"total":0}"#.to_string()));
    let query = BookQuery {
        author: "a1".into(),
        status: "reading".into(),
        page: 2,
        ..BookQuery::default()
    };
    let out = block_on(client.execute(Request::Books(query)));
    assert!(matches!(out.as_slice(), [Msg::Books(_)]));
    assert_eq!(
        seen.borrow()[0].1,
        "/api/v1/books?author=a1&status=reading&page=2&per_page=48"
    );
    let (client, seen) = standin(|_| (200, r#"{"books":[],"total":0}"#.to_string()));
    block_on(client.execute(Request::Books(BookQuery {
        page: 1,
        ..BookQuery::default()
    })));
    assert_eq!(seen.borrow()[0].1, "/api/v1/books?page=1&per_page=48");
}

#[quench_test::test]
fn a_book_is_read_by_its_id() {
    let (client, seen) = standin(|_| (200, BOOK.to_string()));
    let out = block_on(client.execute(Request::Book("b1".into())));
    assert!(matches!(out.as_slice(), [Msg::Book(b)] if b.title == "Solo"));
    assert_eq!(seen.borrow()[0].1, "/api/v1/books/b1");
}

#[quench_test::test]
fn the_lists_to_browse_by_each_have_their_path() {
    for (kind, path) in [
        (Kind::Authors, "/api/v1/authors"),
        (Kind::Series, "/api/v1/series"),
        (Kind::Collections, "/api/v1/collections"),
        (Kind::Tags, "/api/v1/tags"),
    ] {
        let (client, seen) = standin(|_| (200, "[]".to_string()));
        let out = block_on(client.execute(Request::Facets(kind, String::new())));
        let expected = match kind {
            Kind::Authors => Msg::Authors(vec![]),
            Kind::Series => Msg::Series(vec![]),
            Kind::Collections | Kind::Tags => Msg::Facets(kind, vec![]),
        };
        assert_eq!(out, [expected]);
        assert_eq!(seen.borrow()[0].1, path);
    }
}

#[quench_test::test]
fn the_job_is_read_from_an_offset_and_started_by_a_post() {
    let (client, seen) = standin(|r| {
        if r.method == "POST" {
            (200, r#"{"started":true}"#.to_string())
        } else {
            (
                200,
                r#"{"name":"metadata","running":true,"error":null,"log":"x\n","offset":2}"#
                    .to_string(),
            )
        }
    });
    let out = block_on(client.execute(Request::Job { from: 7 }));
    assert!(matches!(out.as_slice(), [Msg::Job(j)] if j.running && j.offset == 2));
    assert_eq!(
        seen.borrow()[0],
        ("GET".to_string(), "/api/v1/job?from=7".to_string())
    );
    let start = scriptorium_core::StartJob {
        name: "metadata".into(),
        retry: true,
    };
    let out = block_on(client.execute(Request::StartJob(start.clone())));
    assert_eq!(out, [Msg::Started(true)]);
    assert_eq!(
        seen.borrow()[1],
        ("POST".to_string(), "/api/v1/jobs".to_string())
    );

    // One that is running already answers 409: the app is told it was not started.
    let (busy, _) = standin(|_| (409, r#"{"started":false}"#.to_string()));
    assert_eq!(
        block_on(busy.execute(Request::StartJob(start))),
        [Msg::Started(false)]
    );
}

#[quench_test::test]
fn marking_a_book_read_puts_the_state() {
    let (client, seen) = standin(|_| {
        (200, r#"{"book_id":"b1","status":"read","percent":100,"locator":null,"updated_at":"2026-12-20"}"#.to_string())
    });
    let body = SetProgress {
        status: Some("read".into()),
        ..SetProgress::default()
    };
    let out = block_on(client.execute(Request::Progress {
        book: "b1".into(),
        body,
    }));
    assert!(matches!(out.as_slice(), [Msg::Progress(p)] if p.status == "read"));
    assert_eq!(
        seen.borrow()[0],
        ("PUT".to_string(), "/api/v1/books/b1/progress".to_string())
    );
}

#[quench_test::test]
fn the_services_words_reach_the_person_when_a_change_is_refused() {
    let (client, _) = standin(|_| {
        (
            400,
            r#"{"error":"percent is a number from 0 to 100"}"#.to_string(),
        )
    });
    let out = block_on(client.execute(Request::Progress {
        book: "b1".into(),
        body: SetProgress::default(),
    }));
    assert_eq!(
        out,
        [Msg::Rejected("percent is a number from 0 to 100".into())]
    );
}

#[quench_test::test]
fn a_missing_session_and_a_missing_book_are_told_apart() {
    let (client, _) = standin(|_| (401, String::new()));
    assert_eq!(
        block_on(client.execute(Request::Book("b1".into()))),
        [Msg::SignedOut]
    );
    let (client, _) = standin(|_| (404, String::new()));
    assert_eq!(
        block_on(client.execute(Request::Book("b1".into()))),
        [Msg::NotFound]
    );
}

#[quench_test::test]
fn the_reader_asks_for_the_chapters_of_the_epub() {
    let (client, seen) = standin(|_| {
        (
            200,
            r#"{"title":"Tiny","chapters":["a.xhtml","b.xhtml"],"chapter":1,"at":250}"#.to_string(),
        )
    });
    let out = block_on(client.execute(Request::Reader("b1".into())));
    assert!(
        matches!(out.as_slice(), [Msg::Reader(info)] if info.chapter == 1 && info.chapters.len() == 2)
    );
    assert_eq!(seen.borrow()[0].1, "/api/v1/books/b1/epub");
    let (client, _) = standin(|_| (404, String::new()));
    assert_eq!(
        block_on(client.execute(Request::Reader("b1".into()))),
        [Msg::NotFound]
    );
}

const DEVICE: &str =
    r#"{"id":"d1","name":"Boox","kind":"eink","last_seen":null,"books":0,"queued":1}"#;
const DETAIL: &str = r#"{"device":{"id":"d1","name":"Boox","kind":"eink","last_seen":null,"books":0,"queued":1},"books":[]}"#;

#[quench_test::test]
fn adding_a_device_posts_it_and_asks_for_the_list_again() {
    let (client, seen) = standin(|request| {
        if request.method == "POST" {
            (200, DEVICE.to_string())
        } else {
            (200, format!("[{DEVICE}]"))
        }
    });
    let new = scriptorium_core::NewDevice {
        name: "Boox".into(),
        kind: "eink".into(),
    };
    let out = block_on(client.execute(Request::AddDevice(new)));
    assert!(matches!(out.as_slice(), [Msg::Devices(list)] if list.len() == 1));
    let sent = seen.borrow();
    assert_eq!(
        (sent[0].0.as_str(), sent[0].1.as_str()),
        ("POST", "/api/v1/devices")
    );
    assert_eq!(
        (sent[1].0.as_str(), sent[1].1.as_str()),
        ("GET", "/api/v1/devices")
    );
}

#[quench_test::test]
fn a_refused_device_is_said_in_the_services_words() {
    let (client, _) = standin(|_| {
        (
            400,
            r#"{"error":"you have a device with that name already"}"#.to_string(),
        )
    });
    let new = scriptorium_core::NewDevice {
        name: "Boox".into(),
        kind: "eink".into(),
    };
    assert_eq!(
        block_on(client.execute(Request::AddDevice(new))),
        [Msg::Rejected(
            "you have a device with that name already".into()
        )]
    );
}

#[quench_test::test]
fn sending_a_book_refreshes_the_book_and_the_device() {
    let (client, seen) = standin(|request| {
        match (request.method, request.path.as_str()) {
        ("POST", _) => (200, r#"{"book_id":"b1","title":"T","format":"epub","state":"queued","percent":0,"status":"unread","updated_at":"x"}"#.to_string()),
        (_, "/api/v1/books/b1/devices") => (200, r#"[{"id":"d1","name":"Boox","kind":"eink","state":"queued"}]"#.to_string()),
        _ => (200, DETAIL.to_string()),
    }
    });
    let out = block_on(client.execute(Request::Queue {
        device: "d1".into(),
        book: "b1".into(),
    }));
    assert!(
        matches!(out.as_slice(), [Msg::BookDevices(book, list), Msg::Device(_)] if book == "b1" && list.len() == 1)
    );
    let sent = seen.borrow();
    assert_eq!(sent[0].1, "/api/v1/devices/d1/books");
}

#[quench_test::test]
fn taking_a_book_off_and_forgetting_a_device_use_delete() {
    let (client, seen) = standin(|request| match (request.method, request.path.as_str()) {
        ("DELETE", _) => (204, String::new()),
        (_, "/api/v1/devices" | "/api/v1/books/b1/devices") => (200, "[]".to_string()),
        _ => (200, DETAIL.to_string()),
    });
    let out = block_on(client.execute(Request::Unqueue {
        device: "d1".into(),
        book: "b1".into(),
    }));
    assert!(matches!(
        out.as_slice(),
        [Msg::BookDevices(..), Msg::Device(_)]
    ));
    let out = block_on(client.execute(Request::RemoveDevice("d1".into())));
    assert!(matches!(out.as_slice(), [Msg::Devices(list)] if list.is_empty()));
    let sent = seen.borrow();
    assert_eq!(
        (sent[0].0.as_str(), sent[0].1.as_str()),
        ("DELETE", "/api/v1/devices/d1/books/b1")
    );
    assert!(
        sent.iter()
            .any(|s| s.0 == "DELETE" && s.1 == "/api/v1/devices/d1")
    );
}

quench_test::main!();

#[quench_test::test]
fn the_lists_ask_for_the_library_chosen() {
    for (kind, path) in [
        (Kind::Authors, "/api/v1/authors?collection=ebooks%20a"),
        (Kind::Series, "/api/v1/series?collection=ebooks%20a"),
        (Kind::Tags, "/api/v1/tags?collection=ebooks%20a"),
    ] {
        let (client, seen) = standin(|_| (200, "[]".to_string()));
        block_on(client.execute(Request::Facets(kind, "ebooks a".into())));
        assert_eq!(seen.borrow()[0].1, path);
    }
    // Choosing a library is the host's own business (it keeps it); nothing is sent.
    let (client, seen) = standin(|_| (200, "[]".to_string()));
    let out = block_on(client.execute(Request::Library("ebooks".into())));
    assert_eq!(out.len(), 0);
    assert!(seen.borrow().is_empty());
}

#[quench_test::test]
fn an_author_is_renamed_with_a_put_and_the_answer_replaces_them() {
    let (client, seen) = standin(|_| {
        (
            200,
            r#"{"id":"a1","name":"Le Guin, Ursula K.","given":"Ursula K.","surname":"Le Guin","count":2,"has_photo":false}"#.to_string(),
        )
    });
    let out = block_on(client.execute(Request::RenameAuthor {
        id: "a1".into(),
        given: "Ursula K.".into(),
        surname: "Le Guin".into(),
    }));
    assert!(matches!(out.as_slice(), [Msg::Author(a)] if a.surname == "Le Guin"));
    assert_eq!(
        seen.borrow()[0],
        ("PUT".to_string(), "/api/v1/authors/a1".to_string())
    );
    // Refused (no write access): the service's words reach the person.
    let (refused, _) = standin(|_| (403, r#"{"error":"no write access here"}"#.to_string()));
    let out = block_on(refused.execute(Request::RenameAuthor {
        id: "a1".into(),
        given: String::new(),
        surname: "X".into(),
    }));
    assert!(matches!(out.as_slice(), [Msg::Rejected(why)] if why.contains("no write access")));
}

#[quench_test::test]
fn a_cover_is_sent_as_it_is_and_taken_off_with_a_delete() {
    let (client, seen) = standin(|_| (200, BOOK.to_string()));
    let out = block_on(client.execute(Request::SetCover {
        book: "b1".into(),
        bytes: vec![0xFF, 0xD8, 0xFF, 9],
    }));
    assert!(matches!(out.as_slice(), [Msg::Book(b)] if b.title == "Solo"));
    assert_eq!(
        seen.borrow()[0],
        ("PUT".to_string(), "/api/v1/books/b1/cover".to_string())
    );
    let out = block_on(client.execute(Request::RemoveCover("b1".into())));
    assert!(matches!(out.as_slice(), [Msg::Book(_)]));
    assert_eq!(
        seen.borrow()[1],
        ("DELETE".to_string(), "/api/v1/books/b1/cover".to_string())
    );
    // Refused (not a picture): the service's words reach the person.
    let (refusing, _) = standin(|_| {
        (
            400,
            r#"{"error":"that is not a JPEG or PNG picture"}"#.to_string(),
        )
    });
    let out = block_on(refusing.execute(Request::SetCover {
        book: "b1".into(),
        bytes: vec![1],
    }));
    assert!(matches!(out.as_slice(), [Msg::Rejected(why)] if why.contains("not a JPEG")));
}
