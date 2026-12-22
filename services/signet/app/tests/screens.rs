//! The screens with no host: mounted into a test tree, driven by events, read back as text.
#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::rc::Rc;

use quench_ui::Event;
use quench_ui::prelude::*;
use quench_ui::test_renderer::NodeId;
use signet_app::codes::spaced;
use signet_app::i18n::{LANGUAGES, Say, Words, locale_for};
use signet_app::live::{CodeRow, Info, Look, Msg, Request, Signet, signet};

fn find(r: &TestRenderer, id: &str) -> NodeId {
    r.document_order()
        .into_iter()
        .find(|n| r.attr(*n, "id").as_deref() == Some(id))
        .unwrap_or_else(|| panic!("no #{id}: {}", r.html()))
}

fn present(r: &TestRenderer, id: &str) -> bool {
    r.document_order()
        .into_iter()
        .any(|n| r.attr(n, "id").as_deref() == Some(id))
}

struct Live {
    r: Rc<TestRenderer>,
    asked: Rc<RefCell<Vec<Request>>>,
    app: Signet,
    _mount: quench_ui::Mount<TestRenderer>,
}

fn live(start: Option<Info>) -> Live {
    live_in(start, "en-US")
}

fn live_in(start: Option<Info>, language: &str) -> Live {
    let asked: Rc<RefCell<Vec<Request>>> = Rc::default();
    let log = asked.clone();
    let mut app = signet(
        Rc::new(move |q| log.borrow_mut().push(q)),
        start,
        Words::new(language),
    );
    let r = Rc::new(TestRenderer::new());
    let view = std::mem::replace(&mut app.view, View::Empty);
    let mount = mount(&r, &r.root(), view);
    Live {
        r,
        asked,
        app,
        _mount: mount,
    }
}

fn info() -> Info {
    Info {
        name: "Pixel".into(),
        username: "alice".into(),
        server: "https://gate.test".into(),
    }
}

fn look() -> Look {
    Look {
        server: "https://gate.test".into(),
        username: "alice".into(),
        ip: "203.0.113.5".into(),
        user_agent: "Firefox on Linux".into(),
        expires_in: 100,
        note: None,
    }
}

#[quench_test::test]
fn a_phone_that_is_not_set_up_says_how_to_set_it_up() {
    let l = live(None);
    assert!(present(&l.r, "empty"));
    assert!(l.r.text().contains("Add a phone"));
    assert!(!present(&l.r, "approve"), "nothing to approve");
}

#[quench_test::test]
fn a_set_up_phone_says_whose_it_is_and_can_be_forgotten() {
    let l = live(Some(info()));
    assert!(l.r.text().contains("alice on https://gate.test"));
    l.r.fire(find(&l.r, "forget"), &Event::Click);
    assert_eq!(*l.asked.borrow(), [Request::Forget]);
}

#[quench_test::test]
fn adding_asks_first_and_names_the_server() {
    let l = live(None);
    (l.app.deliver)(Msg::Enrol {
        server: "https://gate.test".into(),
    });
    assert_eq!(l.r.text_of(find(&l.r, "server")), "https://gate.test");
    assert!(
        l.asked.borrow().is_empty(),
        "nothing is done before the person agrees"
    );
    l.r.fire(find(&l.r, "confirm"), &Event::Click);
    assert_eq!(*l.asked.borrow(), [Request::ConfirmEnrol]);
}

#[quench_test::test]
fn cancelling_an_add_asks_nothing_and_goes_back() {
    let l = live(None);
    (l.app.deliver)(Msg::Enrol {
        server: "https://gate.test".into(),
    });
    l.r.fire(find(&l.r, "cancel"), &Event::Click);
    assert!(present(&l.r, "empty"));
    assert!(l.asked.borrow().is_empty());
    (l.app.deliver)(Msg::Enrol {
        server: "https://gate.test".into(),
    });
    assert!((l.app.back)(), "Back leaves a request");
    assert!(present(&l.r, "empty"));
    assert!(
        !(l.app.back)(),
        "and has nothing to leave on the start page"
    );
}

#[quench_test::test]
fn a_sign_in_shows_who_asks_and_sends_the_number_typed() {
    let l = live(Some(info()));
    (l.app.deliver)(Msg::Ask(look()));
    let text = l.r.text();
    for shown in [
        "alice on https://gate.test",
        "203.0.113.5",
        "Firefox on Linux",
    ] {
        assert!(text.contains(shown), "{shown}: {text}");
    }
    l.r.fire(find(&l.r, "number"), &Event::Input(" 42 ".into()));
    l.r.fire(find(&l.r, "approve"), &Event::Click);
    assert_eq!(
        *l.asked.borrow(),
        [Request::Answer {
            approve: true,
            number: "42".into()
        }]
    );
}

#[quench_test::test]
fn what_the_server_could_not_see_is_not_shown() {
    let l = live(Some(info()));
    let mut unseen = look();
    unseen.ip = "unknown".into();
    unseen.user_agent = "  ".into();
    (l.app.deliver)(Msg::Ask(unseen));
    assert!(
        !present(&l.r, "ip") && !present(&l.r, "agent"),
        "{}",
        l.r.text()
    );
    assert!(present(&l.r, "who") && present(&l.r, "warning"));
}

#[quench_test::test]
fn refusing_sends_no_number_even_when_one_was_typed() {
    let l = live(Some(info()));
    (l.app.deliver)(Msg::Ask(look()));
    l.r.fire(find(&l.r, "number"), &Event::Input("42".into()));
    l.r.fire(find(&l.r, "deny"), &Event::Click);
    assert_eq!(
        *l.asked.borrow(),
        [Request::Answer {
            approve: false,
            number: String::new()
        }]
    );
}

#[quench_test::test]
fn a_new_request_starts_with_an_empty_number() {
    let l = live(Some(info()));
    (l.app.deliver)(Msg::Ask(look()));
    l.r.fire(find(&l.r, "number"), &Event::Input("42".into()));
    (l.app.deliver)(Msg::Done(Say::new("m_approved")));
    (l.app.deliver)(Msg::Ask(look()));
    l.r.fire(find(&l.r, "approve"), &Event::Click);
    assert_eq!(
        *l.asked.borrow(),
        [Request::Answer {
            approve: true,
            number: String::new()
        }]
    );
}

#[quench_test::test]
fn the_outcome_is_shown_and_back_returns_home() {
    let l = live(Some(info()));
    (l.app.deliver)(Msg::Working);
    assert!(present(&l.r, "working"));
    (l.app.deliver)(Msg::Failed(Say::new("m_wrong_number")));
    assert!(l.r.text().contains("not the number on the screen"));
    assert!(present(&l.r, "failed"));
    assert!((l.app.back)());
    assert!(present(&l.r, "ready"));
    (l.app.deliver)(Msg::Done(Say::with("m_unreachable", "x")));
    assert!(present(&l.r, "done"));
}

#[quench_test::test]
fn the_host_can_change_what_is_set_up() {
    let l = live(None);
    (l.app.deliver)(Msg::Home(Some(info())));
    assert!(present(&l.r, "ready"));
    (l.app.deliver)(Msg::Home(None));
    assert!(present(&l.r, "empty"));
}

fn row(id: &str, code: &str, left: u64) -> CodeRow {
    CodeRow {
        id: id.into(),
        issuer: format!("Issuer {id}"),
        name: format!("name-{id}"),
        code: code.into(),
        left,
    }
}

#[quench_test::test]
fn the_start_page_offers_the_codes_with_or_without_a_phone_set_up() {
    for start in [None, Some(info())] {
        let l = live(start);
        assert!(present(&l.r, "codes"));
        l.r.fire(find(&l.r, "codes"), &Event::Click);
        assert_eq!(*l.asked.borrow(), [Request::OpenCodes]);
    }
}

#[quench_test::test]
fn codes_are_shown_in_two_halves_and_count_down_without_redrawing_the_list() {
    let l = live(None);
    (l.app.deliver)(Msg::Codes(vec![
        row("a", "123456", 20),
        row("b", "12345678", 20),
    ]));
    let text = l.r.text();
    for shown in ["Issuer a", "name-a", "123 456", "1234 5678", "20 s"] {
        assert!(text.contains(shown), "{shown}: {text}");
    }
    let button = find(&l.r, "remove-a");
    (l.app.deliver)(Msg::Tick(vec![
        row("a", "654321", 19),
        row("b", "87654321", 19),
    ]));
    let text = l.r.text();
    assert!(text.contains("654 321") && text.contains("19 s"), "{text}");
    assert!(!text.contains("123 456"));
    assert_eq!(
        find(&l.r, "remove-a"),
        button,
        "the list was not drawn again"
    );
}

#[quench_test::test]
fn a_tick_that_arrives_after_the_codes_were_left_changes_nothing() {
    let l = live(None);
    (l.app.deliver)(Msg::Codes(vec![row("a", "123456", 20)]));
    l.r.fire(find(&l.r, "lock"), &Event::Click);
    assert_eq!(*l.asked.borrow(), [Request::Lock]);
    (l.app.deliver)(Msg::Home(None));
    (l.app.deliver)(Msg::Tick(vec![row("a", "111111", 5)]));
    assert!(present(&l.r, "empty"), "still on the start page");
    assert!(!l.r.text().contains("111 111"));
}

#[quench_test::test]
fn an_account_is_removed_only_by_a_second_tap() {
    let l = live(None);
    (l.app.deliver)(Msg::Codes(vec![
        row("a", "123456", 20),
        row("b", "222222", 20),
    ]));
    l.r.fire(find(&l.r, "remove-a"), &Event::Click);
    assert!(l.asked.borrow().is_empty(), "one tap only asks again");
    assert!(l.r.text().contains("Tap again to remove"));
    l.r.fire(find(&l.r, "remove-b"), &Event::Click);
    assert!(
        l.asked.borrow().is_empty(),
        "a tap on another account starts over"
    );
    l.r.fire(find(&l.r, "remove-b"), &Event::Click);
    assert_eq!(*l.asked.borrow(), [Request::RemoveAccount("b".into())]);
}

#[quench_test::test]
fn back_from_the_codes_locks_them_and_goes_home() {
    let l = live(Some(info()));
    (l.app.deliver)(Msg::Codes(vec![row("a", "123456", 20)]));
    assert!((l.app.back)());
    assert_eq!(*l.asked.borrow(), [Request::Lock]);
    assert!(present(&l.r, "ready"));
}

#[quench_test::test]
fn an_account_is_added_by_hand_with_what_was_typed() {
    let l = live(None);
    (l.app.deliver)(Msg::Codes(vec![]));
    assert!(l.r.text().contains("No accounts yet"));
    l.r.fire(find(&l.r, "by-hand"), &Event::Click);
    l.r.fire(find(&l.r, "issuer"), &Event::Input(" Forge ".into()));
    l.r.fire(find(&l.r, "name"), &Event::Input("alice".into()));
    l.r.fire(
        find(&l.r, "secret"),
        &Event::Input("JBSW Y3DP EHPK 3PXP".into()),
    );
    l.r.fire(find(&l.r, "add-account"), &Event::Click);
    assert_eq!(
        *l.asked.borrow(),
        [Request::AddAccount {
            issuer: "Forge".into(),
            name: "alice".into(),
            secret: "JBSW Y3DP EHPK 3PXP".into()
        }]
    );
}

#[quench_test::test]
fn cancelling_a_hand_added_account_goes_back_to_the_codes_and_asks_nothing() {
    let l = live(None);
    (l.app.deliver)(Msg::Codes(vec![row("a", "123456", 20)]));
    l.r.fire(find(&l.r, "by-hand"), &Event::Click);
    l.r.fire(find(&l.r, "cancel"), &Event::Click);
    assert!(present(&l.r, "accounts"));
    assert!(l.asked.borrow().is_empty());
}

#[quench_test::test]
fn an_account_from_a_link_is_added_only_after_the_person_agrees() {
    let l = live(None);
    (l.app.deliver)(Msg::Account {
        issuer: "Forge".into(),
        name: "alice".into(),
    });
    let text = l.r.text();
    assert!(
        text.contains("Forge") && text.contains("alice") && text.contains("Add this account?"),
        "{text}"
    );
    assert!(l.asked.borrow().is_empty());
    l.r.fire(find(&l.r, "confirm"), &Event::Click);
    assert_eq!(*l.asked.borrow(), [Request::ConfirmAccount]);
}

#[quench_test::test]
fn declining_an_account_from_a_link_closes_the_codes_and_goes_home() {
    let l = live(None);
    (l.app.deliver)(Msg::Account {
        issuer: "Forge".into(),
        name: "alice".into(),
    });
    l.r.fire(find(&l.r, "cancel"), &Event::Click);
    assert!(present(&l.r, "empty"));
    assert!(!l.asked.borrow().contains(&Request::ConfirmAccount));
}

#[quench_test::test]
fn the_code_is_spaced_in_the_middle() {
    assert_eq!(spaced("123456"), "123 456");
    assert_eq!(spaced("1234567"), "1234 567");
    assert_eq!(spaced("12345678"), "1234 5678");
    assert_eq!(spaced(""), "");
}

#[quench_test::test]
fn the_codes_speak_the_language_of_the_phone() {
    for (tag, word) in [
        ("pl-PL", "Dodaj ręcznie"),
        ("de-DE", "Von Hand hinzufügen"),
        ("fr-FR", "Ajouter à la main"),
        ("es-ES", "Añadir a mano"),
        ("en-US", "Add by hand"),
    ] {
        let l = live_in(None, tag);
        (l.app.deliver)(Msg::Codes(vec![row("a", "123456", 20)]));
        assert!(l.r.text().contains(word), "{tag}: {}", l.r.text());
    }
}

#[quench_test::test]
fn every_language_has_every_message() {
    let keys: Vec<String> = include_str!("../i18n/en-US.ftl")
        .lines()
        .filter_map(|l| l.split_once(" = ").map(|(k, _)| k.trim().to_string()))
        .collect();
    assert!(keys.len() > 40);
    for tag in LANGUAGES {
        let words = Words::new(tag);
        assert_eq!(words.language(), tag);
        for key in &keys {
            let text = words.with(key, &[("detail", "D")]);
            assert!(
                !text.is_empty() && !text.contains("{ $"),
                "{tag} {key}: {text}"
            );
            assert_ne!(text, *key, "{tag} {key} is missing");
        }
    }
}

#[quench_test::test]
fn the_language_comes_from_the_system_tag() {
    assert_eq!(locale_for("pl"), "pl-PL");
    assert_eq!(locale_for("de_AT.UTF-8"), "de-DE");
    assert_eq!(locale_for("fr-CA"), "fr-FR");
    assert_eq!(locale_for("es-MX"), "es-ES");
    assert_eq!(locale_for("ja-JP"), "en-US");
    assert_eq!(locale_for(""), "en-US");
}

#[quench_test::test]
fn the_screens_speak_the_language_of_the_phone() {
    for (tag, word) in [
        ("pl-PL", "Zatwierdź"),
        ("de-DE", "Bestätigen"),
        ("fr-FR", "Approuver"),
        ("es-ES", "Aprobar"),
        ("en-US", "Approve"),
    ] {
        let l = live_in(Some(info()), tag);
        (l.app.deliver)(Msg::Ask(look()));
        assert!(l.r.text().contains(word), "{tag}: {}", l.r.text());
        (l.app.deliver)(Msg::Failed(Say::with("m_unreachable", "boom")));
        assert!(l.r.text().contains("boom"), "{tag}");
    }
}

quench_test::main!();
