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
    Author, Book, BookDevice, BookPage, BookQuery, Device, DeviceDetail, Facet, Holding, Job,
    NewDevice, ReaderInfo, SeriesCard,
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
    platform: Rc<quench_ui::platform::ManualPlatform>,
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
    live_in(path, "")
}

fn live_in(path: &str, library: &str) -> Live {
    // Timers move only when told to: the metadata page polls the job, and with none installed a timer runs at once.
    let platform = Rc::new(quench_ui::platform::ManualPlatform::new());
    quench_ui::platform::install(platform.clone());
    let asked: Asked = Rc::default();
    let log = asked.clone();
    let history = Rc::new(MemoryHistory::new(path));
    let Scriptorium { view, deliver } = scriptorium(
        Rc::new(move |q| log.borrow_mut().push(q)),
        Setup {
            base: "/scriptorium".into(),
            language: "en-US".into(),
            library: library.into(),
            login_url: "/scriptorium/ui/login".into(),
            history,
        },
    );
    let r = Rc::new(TestRenderer::new());
    let mount = mount(&r, &r.root(), view);
    Live {
        platform,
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
        cover_rev: 0,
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
fn the_authors_are_cards_with_a_photo_or_initials_and_a_filter_narrows_them() {
    let app = live("/scriptorium/ui/authors");
    assert!(
        app.asked()
            .contains(&Request::Facets(Kind::Authors, String::new()))
    );
    let author = |id: &str, given: &str, surname: &str, has_photo: bool| Author {
        id: id.into(),
        name: format!("{surname}, {given}"),
        given: given.into(),
        surname: surname.into(),
        count: 5,
        has_photo,
    };
    app.send(Msg::Authors(vec![
        author("a1", "Vasily", "Mahanenko", true),
        author("a2", "Ann", "Leckie", false),
    ]));
    let card = find(&app.r, "a", ("data-author", "a1"));
    assert_eq!(
        app.r.attr(card, "href").as_deref(),
        Some("/scriptorium/ui/books?author=a1")
    );
    let photo = find(&app.r, "img", ("alt", "Mahanenko, Vasily"));
    assert_eq!(
        app.r.attr(photo, "src").as_deref(),
        Some("/scriptorium/api/v1/authors/a1/photo")
    );
    // No photo: the initials stand in.
    assert!(app.text().contains("AL"));
    app.r.fire(
        find(&app.r, "input", ("id", "filter")),
        &Event::Input("leck".into()),
    );
    assert!(app.text().contains("Leckie, Ann"));
    assert!(!app.text().contains("Mahanenko, Vasily"));
}

#[quench_test::test]
fn a_name_is_put_right_by_hand_and_the_list_follows_the_answer() {
    let app = live("/scriptorium/ui/authors");
    let author = |id: &str, given: &str, surname: &str| Author {
        id: id.into(),
        name: format!("{surname}, {given}"),
        given: given.into(),
        surname: surname.into(),
        count: 1,
        has_photo: false,
    };
    app.send(Msg::Authors(vec![
        author("a1", "Ursula K. Le", "Guin"),
        author("a2", "Ann", "Leckie"),
    ]));
    app.click("button", "edit-names");
    // Each card is a form with the two parts; the surname box and the given-names box.
    let form = find(&app.r, "form", ("data-author-edit", "a1"));
    let boxes = app.r.find_by_tag("input");
    let surname = *boxes
        .iter()
        .find(|n| {
            app.r.attr(**n, "name").as_deref() == Some("surname") && app.r.parent(**n) == Some(form)
        })
        .unwrap();
    let given = *boxes
        .iter()
        .find(|n| {
            app.r.attr(**n, "name").as_deref() == Some("given") && app.r.parent(**n) == Some(form)
        })
        .unwrap();
    app.r.fire(surname, &Event::Input("Le Guin".into()));
    app.r.fire(given, &Event::Input("Ursula K.".into()));
    app.r.fire(form, &Event::Submit);
    assert!(app.asked().contains(&Request::RenameAuthor {
        id: "a1".into(),
        given: "Ursula K.".into(),
        surname: "Le Guin".into(),
    }));
    // The answer replaces the card and the list stays in surname order.
    app.send(Msg::Author(Box::new(author("a1", "Ursula K.", "Le Guin"))));
    app.click("button", "edit-names");
    let text = app.text();
    let (guin, leckie) = (
        text.find("Le Guin, Ursula K.").unwrap(),
        text.find("Leckie, Ann").unwrap(),
    );
    assert!(guin < leckie, "{text}");
}

#[quench_test::test]
fn a_series_is_a_card_with_its_author_and_a_stack_of_covers() {
    let app = live("/scriptorium/ui/series");
    assert!(
        app.asked()
            .contains(&Request::Facets(Kind::Series, String::new()))
    );
    app.send(Msg::Series(vec![
        SeriesCard {
            id: "s1".into(),
            name: "Solo".into(),
            author: Some(facet("a1", "Vasily Mahanenko")),
            count: 3,
            covers: vec!["b1".into(), "b2".into()],
        },
        SeriesCard {
            id: "s2".into(),
            name: "Other".into(),
            author: None,
            count: 1,
            covers: vec![],
        },
    ]));
    let card = find(&app.r, "div", ("data-series", "s1"));
    let html = app.r.outer_html(card);
    assert!(
        html.contains("/scriptorium/api/v1/books/b1/cover"),
        "{html}"
    );
    assert!(
        html.contains("/scriptorium/api/v1/books/b2/cover"),
        "{html}"
    );
    assert!(html.contains("Vasily Mahanenko") && html.contains("/scriptorium/ui/books?author=a1"));
    assert!(html.contains("/scriptorium/ui/books?series=s1"));
    // A filter finds a series by its author as well.
    app.r.fire(
        find(&app.r, "input", ("id", "filter")),
        &Event::Input("mahanenko".into()),
    );
    assert!(app.text().contains("Solo") && !app.text().contains("Other"));
}

#[quench_test::test]
fn the_tags_link_to_their_books() {
    let app = live("/scriptorium/ui/tags");
    assert!(
        app.asked()
            .contains(&Request::Facets(Kind::Tags, String::new()))
    );
    app.send(Msg::Facets(Kind::Tags, vec![facet("litrpg", "litrpg")]));
    let row = find(&app.r, "a", ("data-facet", "litrpg"));
    assert_eq!(
        app.r.attr(row, "href").as_deref(),
        Some("/scriptorium/ui/books?tag=litrpg")
    );
}

#[quench_test::test]
fn the_library_chosen_narrows_the_books_and_every_list_and_is_kept() {
    // The one chosen last time is the one used from the start.
    let app = live_in("/scriptorium/ui/books", "psychology");
    let asked = app.asked();
    assert!(asked.contains(&Request::Facets(Kind::Collections, String::new())));
    assert!(
        asked
            .iter()
            .any(|r| matches!(r, Request::Books(q) if q.collection == "psychology"))
    );
    app.send(Msg::Facets(
        Kind::Collections,
        vec![
            Facet {
                id: "ebooks".into(),
                name: "ebooks".into(),
                count: 3,
            },
            Facet {
                id: "psychology".into(),
                name: "psychology".into(),
                count: 1,
            },
        ],
    ));
    let picker = find(&app.r, "select", ("id", "library"));
    assert!(app.r.text_of(picker).contains("All libraries"));
    assert!(app.r.text_of(picker).contains("ebooks (3)"));

    // Choosing another asks for its books and is handed to the host to keep.
    app.r.fire(picker, &Event::Input("ebooks".into()));
    let asked = app.asked();
    assert!(asked.contains(&Request::Library("ebooks".into())));
    assert!(
        asked
            .iter()
            .any(|r| matches!(r, Request::Books(q) if q.collection == "ebooks"))
    );

    // The lists ask for the library too, and again when it changes.
    let nav = live_in("/scriptorium/ui/authors", "ebooks");
    assert!(
        nav.asked()
            .contains(&Request::Facets(Kind::Authors, "ebooks".into()))
    );
    nav.send(Msg::Facets(
        Kind::Collections,
        vec![Facet {
            id: "ebooks".into(),
            name: "ebooks".into(),
            count: 3,
        }],
    ));
    nav.r.fire(
        find(&nav.r, "select", ("id", "library")),
        &Event::Input(String::new()),
    );
    let asked = nav.asked();
    assert!(asked.contains(&Request::Library(String::new())));
    assert_eq!(
        asked.last(),
        Some(&Request::Facets(Kind::Authors, String::new()))
    );

    // A library that is gone is dropped from the choice.
    let gone = live_in("/scriptorium/ui/books", "removed");
    gone.send(Msg::Facets(
        Kind::Collections,
        vec![Facet {
            id: "ebooks".into(),
            name: "ebooks".into(),
            count: 3,
        }],
    ));
    assert!(gone.asked().contains(&Request::Library(String::new())));

    // There is no tab of libraries any more.
    assert!(!app.r.html().contains("data-nav=\"collections\""));
}

#[quench_test::test]
fn the_metadata_page_starts_the_sync_and_shows_its_log_as_it_grows() {
    let app = live("/scriptorium/ui/metadata");
    assert!(app.asked().contains(&Request::Job { from: 0 }));
    app.click("button", "run-metadata");
    let asked = app.asked();
    assert!(
        asked
            .iter()
            .any(|r| matches!(r, Request::StartJob(j) if j.name == "metadata" && !j.retry))
    );
    app.click("button", "retry-metadata");
    assert!(
        app.asked()
            .iter()
            .any(|r| matches!(r, Request::StartJob(j) if j.retry))
    );
    let job = |log: &str, offset: u64, running: bool| Job {
        name: Some("metadata".into()),
        running,
        error: None,
        log: log.into(),
        offset,
    };
    app.send(Msg::Job(Box::new(job("one\n", 4, true))));
    app.send(Msg::Job(Box::new(job("two\n", 8, false))));
    let log = app.r.text_of(find(&app.r, "pre", ("id", "job-log")));
    assert_eq!(log, "one\ntwo\n");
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

#[quench_test::test]
fn a_cover_is_chosen_from_a_file_and_one_found_online_can_be_taken_off() {
    let app = live("/scriptorium/ui/books/b1");
    let mut plain = book("b1", "Solo 2", "unread", 0);
    app.send(Msg::Book(Box::new(plain.clone())));
    // Without a cover of ours nothing is offered to take off.
    assert_eq!(app.r.find_by_attr("id", "remove-cover").len(), 0);
    app.click("button", "change-cover");
    assert_eq!(
        app.platform.pending_picks(),
        [("image/jpeg,image/png".to_string(), false)]
    );
    app.platform
        .answer_pick(vec![quench_ui::platform::PickedFile {
            name: "c.jpg".into(),
            mime: "image/jpeg".into(),
            bytes: vec![0xFF, 0xD8, 0xFF, 1, 2, 3],
        }]);
    assert!(app.asked().iter().any(
        |r| matches!(r, Request::SetCover { book, bytes } if book == "b1" && bytes.len() == 6)
    ));
    // A cancelled picker asks for nothing.
    let before = app.asked().len();
    app.click("button", "change-cover");
    app.platform.answer_pick(vec![]);
    assert_eq!(app.asked().len(), before);

    // The book with its new cover: shown with its version, and it can be taken off.
    plain.has_cover = true;
    plain.cover_rev = 1_700_000_000;
    app.send(Msg::Book(Box::new(plain)));
    let image = find(&app.r, "img", ("alt", "Solo 2"));
    assert_eq!(
        app.r.attr(image, "src").as_deref(),
        Some("/scriptorium/api/v1/books/b1/cover?v=1700000000")
    );
    app.click("button", "remove-cover");
    assert_eq!(app.asked().last(), Some(&Request::RemoveCover("b1".into())));
}
