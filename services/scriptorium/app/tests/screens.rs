//! The screens with no host: mounted into a test tree, driven by events, read back as text.
#![allow(clippy::unwrap_used, clippy::too_many_lines)]

use std::cell::RefCell;
use std::rc::Rc;

use quench_ui::Event;
use quench_ui::prelude::*;
use quench_ui::router::MemoryHistory;
use quench_ui::test_renderer::NodeId;
use scriptorium_app::live::Kind;
use scriptorium_app::{Msg, Request, Scriptorium, Setup, scriptorium};
use scriptorium_core::{
    Book, BookDevice, BookPage, BookQuery, Device, DeviceDetail, Facet, Holding, NewDevice,
    ReaderInfo,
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

struct Live {
    r: Rc<TestRenderer>,
    asked: Asked,
    deliver: Rc<dyn Fn(Msg)>,
    _mount: quench_ui::Mount<TestRenderer>,
}

impl Live {
    fn click(&self, tag: &str, id: &str) {
        self.r.fire(find(&self.r, tag, ("id", id)), &Event::Click);
    }
    fn asked(&self) -> Vec<Request> {
        self.asked.borrow().clone()
    }
    fn send(&self, m: Msg) {
        (self.deliver)(m);
    }
    fn text(&self) -> String {
        self.r.text()
    }
}

fn live(path: &str) -> Live {
    let asked: Asked = Rc::default();
    let log = asked.clone();
    let history = Rc::new(MemoryHistory::new(path));
    let Scriptorium { view, deliver } = scriptorium(
        Rc::new(move |q| log.borrow_mut().push(q)),
        Setup {
            base: "/scriptorium".into(),
            language: "en-US".into(),
            login_url: "/scriptorium/ui/login".into(),
            history,
        },
    );
    let r = Rc::new(TestRenderer::new());
    let mount = mount(&r, &r.root(), view);
    Live {
        r,
        asked,
        deliver,
        _mount: mount,
    }
}

fn facet(id: &str, name: &str) -> Facet {
    Facet {
        id: id.into(),
        name: name.into(),
        count: 0,
    }
}

fn book(id: &str, title: &str, status: &str, percent: i32) -> Book {
    Book {
        id: id.into(),
        title: title.into(),
        authors: vec![facet("a1", "Vasily Mahanenko")],
        series: Some(facet("s1", "Solo")),
        series_index: Some(2),
        year: Some(2025),
        collection: facet("ebooks", "ebooks"),
        formats: vec!["epub".into(), "pdf".into()],
        tags: vec!["litrpg".into()],
        has_cover: false,
        status: status.into(),
        percent,
    }
}

#[quench_test::test]
fn the_app_starts_by_asking_who_and_for_the_books() {
    let app = live("/scriptorium/ui/home");
    let asked = app.asked();
    assert!(asked.contains(&Request::Startup));
    assert!(asked.contains(&Request::Books(BookQuery {
        page: 1,
        ..BookQuery::default()
    })));
}

#[quench_test::test]
fn the_address_names_what_is_asked_for() {
    let app = live("/scriptorium/ui/books?author=a1&status=reading");
    let want = BookQuery {
        author: "a1".into(),
        status: "reading".into(),
        page: 1,
        ..BookQuery::default()
    };
    assert!(app.asked().contains(&Request::Books(want)));
}

#[quench_test::test]
fn the_books_come_as_cards_with_their_state() {
    let app = live("/scriptorium/ui/home");
    app.send(Msg::Books(Box::new(BookPage {
        books: vec![
            book("b1", "Solo 2", "reading", 40),
            book("b2", "Solo 3", "read", 100),
        ],
        total: 2,
    })));
    let text = app.text();
    assert!(text.contains("Solo 2") && text.contains("Solo 3"), "{text}");
    assert!(text.contains("Solo #2"), "{text}");
    assert!(text.contains("Reading") && text.contains("Read"), "{text}");
    find(&app.r, "div", ("data-book", "b1"));
}

#[quench_test::test]
fn an_empty_answer_says_so() {
    let app = live("/scriptorium/ui/home");
    app.send(Msg::Books(Box::new(BookPage {
        books: vec![],
        total: 0,
    })));
    assert!(app.text().contains("No books match."));
}

#[quench_test::test]
fn the_lists_to_browse_by_link_to_their_books() {
    let app = live("/scriptorium/ui/authors");
    assert!(app.asked().contains(&Request::Facets(Kind::Authors)));
    app.send(Msg::Facets(
        Kind::Authors,
        vec![Facet {
            id: "a1".into(),
            name: "Vasily Mahanenko".into(),
            count: 5,
        }],
    ));
    let row = find(&app.r, "a", ("data-facet", "a1"));
    assert_eq!(
        app.r.attr(row, "href").as_deref(),
        Some("/scriptorium/ui/books?author=a1")
    );
}

#[quench_test::test]
fn a_book_offers_each_format_and_marking_it_read_reports_it() {
    let app = live("/scriptorium/ui/books/b1");
    assert!(app.asked().contains(&Request::Book("b1".into())));
    app.send(Msg::Book(Box::new(book("b1", "Solo 2", "unread", 0))));
    let epub = find(&app.r, "a", ("data-format", "epub"));
    assert_eq!(
        app.r.attr(epub, "href").as_deref(),
        Some("/scriptorium/api/v1/books/b1/file/epub")
    );
    find(&app.r, "a", ("data-format", "pdf"));
    app.click("button", "mark-read");
    let last = app.asked().pop().unwrap();
    assert!(
        matches!(&last, Request::Progress { book, body } if book == "b1" && body.status.as_deref() == Some("read"))
    );
    app.send(Msg::Progress(Box::new(scriptorium_core::Progress {
        book_id: "b1".into(),
        status: "read".into(),
        percent: 100,
        locator: None,
        updated_at: "2026-12-20".into(),
    })));
    find(&app.r, "button", ("id", "mark-unread"));
}

#[quench_test::test]
fn a_missing_book_and_a_lost_session_are_said() {
    let app = live("/scriptorium/ui/books/zzz");
    app.send(Msg::NotFound);
    assert!(app.text().contains("There is nothing here."));
    app.send(Msg::SignedOut);
    find(&app.r, "a", ("id", "sign-in"));
}

fn info() -> ReaderInfo {
    ReaderInfo {
        title: "Solo 2".into(),
        chapters: vec![
            "OEBPS/a.xhtml".into(),
            "OEBPS/text/ch 2.xhtml".into(),
            "OEBPS/c.xhtml".into(),
        ],
        chapter: 1,
        at: 500,
    }
}

#[quench_test::test]
fn the_reader_opens_where_the_person_stopped_and_jumps_by_chapter() {
    let app = live("/scriptorium/ui/read/b1");
    assert!(app.asked().contains(&Request::Reader("b1".into())));
    app.send(Msg::Reader(Box::new(info())));
    let frame = find(&app.r, "iframe", ("id", "reader-frame"));
    assert_eq!(
        app.r.attr(frame, "src").as_deref(),
        Some("/scriptorium/api/v1/books/b1/epub/OEBPS/text/ch%202.xhtml?at=0.5")
    );
    app.r.fire(
        find(&app.r, "select", ("id", "chapter")),
        &Event::Input("2".into()),
    );
    assert_eq!(
        app.r.attr(frame, "src").as_deref(),
        Some("/scriptorium/api/v1/books/b1/epub/OEBPS/c.xhtml?at=0")
    );
    let back = find(&app.r, "a", ("id", "reader-back"));
    assert_eq!(
        app.r.attr(back, "href").as_deref(),
        Some("/scriptorium/ui/books/b1")
    );
}

#[quench_test::test]
fn a_book_with_an_epub_offers_to_read_it_and_one_in_progress_to_continue() {
    let app = live("/scriptorium/ui/books/b1");
    app.send(Msg::Book(Box::new(book("b1", "Solo 2", "unread", 0))));
    let read = find(&app.r, "a", ("id", "read"));
    assert_eq!(
        app.r.attr(read, "href").as_deref(),
        Some("/scriptorium/ui/read/b1")
    );
    assert!(app.text().contains("Read"));
    let pdf = find(&app.r, "a", ("id", "open-pdf"));
    assert_eq!(
        app.r.attr(pdf, "href").as_deref(),
        Some("/scriptorium/api/v1/books/b1/file/pdf?inline=1")
    );
    app.send(Msg::Book(Box::new(book("b1", "Solo 2", "reading", 40))));
    assert!(app.text().contains("Continue reading"));
}

#[quench_test::test]
fn a_book_that_is_not_an_epub_has_no_reader_link() {
    let app = live("/scriptorium/ui/books/b9");
    let mut only_pdf = book("b9", "Paper", "unread", 0);
    only_pdf.formats = vec!["pdf".into()];
    app.send(Msg::Book(Box::new(only_pdf)));
    assert!(
        !app.r
            .document_order()
            .into_iter()
            .any(|n| app.r.attr(n, "id").as_deref() == Some("read"))
    );
}

fn boox(books: i64, queued: i64) -> Device {
    Device {
        id: "d1".into(),
        name: "Boox Go 7".into(),
        kind: "eink".into(),
        last_seen: Some("2026-12-20 19:09:11.7+00".into()),
        books,
        queued,
    }
}

#[quench_test::test]
fn the_devices_are_listed_and_one_is_added_by_name_and_kind() {
    let app = live("/scriptorium/ui/devices");
    assert!(app.asked().contains(&Request::Devices));
    app.send(Msg::Devices(vec![]));
    assert!(app.text().contains("No devices yet"));
    app.send(Msg::Devices(vec![boox(3, 1)]));
    let text = app.text();
    assert!(
        text.contains("Boox Go 7") && text.contains("E-ink reader"),
        "{text}"
    );
    assert!(text.contains("3 on it · 1 waiting"), "{text}");
    let card = find(&app.r, "a", ("data-device", "d1"));
    assert_eq!(
        app.r.attr(card, "href").as_deref(),
        Some("/scriptorium/ui/devices/d1")
    );

    app.r.fire(
        find(&app.r, "input", ("id", "device-name")),
        &Event::Input(" Pixel ".into()),
    );
    app.r.fire(
        find(&app.r, "select", ("id", "device-kind")),
        &Event::Input("phone".into()),
    );
    app.r.fire(
        find(&app.r, "form", ("id", "add-device-form")),
        &Event::Submit,
    );
    assert!(app.asked().contains(&Request::AddDevice(NewDevice {
        name: "Pixel".into(),
        kind: "phone".into(),
    })));
}

#[quench_test::test]
fn a_nameless_device_is_not_added() {
    let app = live("/scriptorium/ui/devices");
    app.send(Msg::Devices(vec![]));
    app.r.fire(
        find(&app.r, "form", ("id", "add-device-form")),
        &Event::Submit,
    );
    assert!(
        !app.asked()
            .iter()
            .any(|r| matches!(r, Request::AddDevice(_)))
    );
}

fn held(book: &str, state: &str, percent: i32) -> Holding {
    Holding {
        book_id: book.into(),
        title: format!("Title {book}"),
        format: "epub".into(),
        state: state.into(),
        percent,
        status: "reading".into(),
        updated_at: "2026-12-20".into(),
    }
}

#[quench_test::test]
fn a_device_shows_what_it_holds_and_what_waits_and_lets_either_go() {
    let app = live("/scriptorium/ui/devices/d1");
    assert!(app.asked().contains(&Request::Device("d1".into())));
    app.send(Msg::Device(Box::new(DeviceDetail {
        device: boox(1, 1),
        books: vec![held("b2", "queued", 0), held("b1", "present", 42)],
    })));
    let text = app.text();
    assert!(
        text.contains("Waiting for sync") && text.contains("On the device"),
        "{text}"
    );
    assert!(text.contains("42%"), "{text}");
    let present = find(&app.r, "button", ("data-remove", "b1"));
    app.r.fire(present, &Event::Click);
    assert!(app.asked().contains(&Request::Unqueue {
        device: "d1".into(),
        book: "b1".into()
    }));
    let waiting = find(&app.r, "button", ("data-remove", "b2"));
    assert!(app.r.text().contains("Cancel"));
    app.r.fire(waiting, &Event::Click);
    assert!(app.asked().contains(&Request::Unqueue {
        device: "d1".into(),
        book: "b2".into()
    }));
}

#[quench_test::test]
fn forgetting_a_device_asks_and_goes_back_to_the_list() {
    let app = live("/scriptorium/ui/devices/d1");
    app.send(Msg::Device(Box::new(DeviceDetail {
        device: boox(0, 0),
        books: vec![],
    })));
    assert!(app.text().contains("Nothing on this device yet"));
    app.click("button", "delete-device");
    assert!(app.asked().contains(&Request::RemoveDevice("d1".into())));
    assert!(
        app.asked().contains(&Request::Devices),
        "the list is asked for when the route changes"
    );
}

#[quench_test::test]
fn a_book_page_sends_the_book_to_a_device_or_takes_it_off() {
    let app = live("/scriptorium/ui/books/b1");
    assert!(app.asked().contains(&Request::BookDevices("b1".into())));
    app.send(Msg::Book(Box::new(book("b1", "Solo 2", "unread", 0))));
    app.send(Msg::BookDevices(
        "b1".into(),
        vec![
            BookDevice {
                id: "d1".into(),
                name: "Boox".into(),
                kind: "eink".into(),
                state: None,
            },
            BookDevice {
                id: "d2".into(),
                name: "Pixel".into(),
                kind: "phone".into(),
                state: Some("queued".into()),
            },
        ],
    ));
    assert!(app.text().contains("Waiting for sync"));
    app.r
        .fire(find(&app.r, "button", ("data-device", "d1")), &Event::Click);
    assert!(app.asked().contains(&Request::Queue {
        device: "d1".into(),
        book: "b1".into()
    }));
    app.r
        .fire(find(&app.r, "button", ("data-device", "d2")), &Event::Click);
    assert!(app.asked().contains(&Request::Unqueue {
        device: "d2".into(),
        book: "b1".into()
    }));
}

#[quench_test::test]
fn a_book_page_without_devices_points_to_adding_one() {
    let app = live("/scriptorium/ui/books/b1");
    app.send(Msg::Book(Box::new(book("b1", "Solo 2", "unread", 0))));
    app.send(Msg::BookDevices("b1".into(), vec![]));
    let link = find(&app.r, "a", ("id", "add-first-device"));
    assert_eq!(
        app.r.attr(link, "href").as_deref(),
        Some("/scriptorium/ui/devices")
    );
    // What came for another book is not shown on this one.
    app.send(Msg::BookDevices(
        "other".into(),
        vec![BookDevice {
            id: "d1".into(),
            name: "Boox".into(),
            kind: "eink".into(),
            state: None,
        }],
    ));
    assert!(!app.text().contains("Boox"));
}

quench_test::main!();
