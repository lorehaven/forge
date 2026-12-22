#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::rc::Rc;

use forge_signin::{Credentials, SignIn, form};
use quench_ui::Event;
use quench_ui::prelude::*;
use quench_ui::test_renderer::NodeId;

type Seen = Rc<RefCell<Vec<Credentials>>>;

struct Page {
    r: Rc<TestRenderer>,
    seen: Seen,
    busy: Signal<bool>,
    error: Signal<String>,
    _mounted: quench_ui::Mount<TestRenderer>,
}

fn page(ask_server: bool) -> Page {
    let seen: Seen = Rc::default();
    let log = Rc::clone(&seen);
    let (busy, error) = (create_signal(false), create_signal(String::new()));
    let (b, e) = (busy.clone(), error.clone());
    let view = form(
        SignIn {
            app: "Daybook",
            server: "https://ennor.example",
            ask_server,
        },
        b,
        e,
        Rc::new(move |c| log.borrow_mut().push(c)),
    );
    let r = Rc::new(TestRenderer::new());
    let mounted = mount(&r, &r.root(), view);
    Page {
        r,
        seen,
        busy,
        error,
        _mounted: mounted,
    }
}

fn inputs(r: &TestRenderer) -> Vec<NodeId> {
    r.document_order()
        .into_iter()
        .filter(|n| r.tag(*n).as_deref() == Some("input"))
        .collect()
}

fn submit(r: &TestRenderer) {
    let form = r
        .document_order()
        .into_iter()
        .find(|n| r.attr(*n, "id").as_deref() == Some("login-form"))
        .unwrap();
    r.fire(form, &Event::Submit);
}

struct PhonePage {
    page: Page,
    number: Signal<String>,
    link: Signal<String>,
    asked: Rc<RefCell<Vec<String>>>,
    cancelled: Rc<RefCell<u32>>,
    opened: Rc<RefCell<Vec<String>>>,
}

fn phone_page(ask_server: bool) -> PhonePage {
    let link = create_signal(String::new());
    let opened: Rc<RefCell<Vec<String>>> = Rc::default();
    let o = Rc::clone(&opened);
    let asked: Rc<RefCell<Vec<String>>> = Rc::default();
    let cancelled: Rc<RefCell<u32>> = Rc::default();
    let (busy, error) = (create_signal(false), create_signal(String::new()));
    let number = create_signal(String::new());
    let (a, c) = (Rc::clone(&asked), Rc::clone(&cancelled));
    let view = forge_signin::form_with_phone(
        SignIn {
            app: "Daybook",
            server: "https://ennor.example/",
            ask_server,
        },
        busy.clone(),
        error.clone(),
        Rc::new(|_| {}),
        Some(forge_signin::Phone {
            text: forge_signin::PhoneText::for_language("en-US"),
            link: link.clone(),
            open: Some(Rc::new(move |url| o.borrow_mut().push(url))),
            number: number.clone(),
            start: Rc::new(move |s| a.borrow_mut().push(s)),
            cancel: Rc::new(move || *c.borrow_mut() += 1),
        }),
    );
    let r = Rc::new(TestRenderer::new());
    let mounted = mount(&r, &r.root(), view);
    PhonePage {
        page: Page {
            r,
            seen: Rc::default(),
            busy,
            error,
            _mounted: mounted,
        },
        number,
        link,
        asked,
        cancelled,
        opened,
    }
}

fn by_id(r: &TestRenderer, id: &str) -> Option<NodeId> {
    r.document_order()
        .into_iter()
        .find(|n| r.attr(*n, "id").as_deref() == Some(id))
}

#[quench_test::test]
fn the_phone_button_asks_with_the_server_and_waits_showing_the_number() {
    let PhonePage {
        page,
        number,
        asked,
        cancelled,
        ..
    } = phone_page(true);
    assert!(by_id(&page.r, "phone-waiting").is_none());
    page.r
        .fire(by_id(&page.r, "sign-in-phone").unwrap(), &Event::Click);
    assert_eq!(*asked.borrow(), ["https://ennor.example"]);
    assert!(page.busy.get(), "the form is busy while the phone is asked");

    number.set("42".into());
    assert!(by_id(&page.r, "phone-waiting").is_some());
    assert!(page.r.text().contains("42"));
    assert!(
        by_id(&page.r, "phone-open").is_none(),
        "no link yet, nothing to open"
    );

    page.r
        .fire(by_id(&page.r, "phone-cancel").unwrap(), &Event::Click);
    assert_eq!(*cancelled.borrow(), 1);
    number.set(String::new());
    assert!(by_id(&page.r, "phone-waiting").is_none());
}

#[quench_test::test]
fn the_card_opens_the_phone_app_when_there_is_one_to_open() {
    let PhonePage {
        page,
        number,
        link,
        opened,
        ..
    } = phone_page(true);
    number.set("42".into());
    link.set("forge-phone://signin?c=abc".into());
    // (the card was drawn before the link: it is drawn again when the number changes)
    number.set("43".into());
    page.r
        .fire(by_id(&page.r, "phone-open").unwrap(), &Event::Click);
    assert_eq!(*opened.borrow(), ["forge-phone://signin?c=abc"]);
}

#[quench_test::test]
fn the_phone_button_checks_the_server_first_and_is_absent_without_a_phone() {
    let PhonePage {
        page: ph, asked, ..
    } = phone_page(true);
    // Replace the address with a wrong one.
    ph.r.fire(inputs(&ph.r)[0], &Event::Input("ennor".into()));
    ph.r.fire(by_id(&ph.r, "sign-in-phone").unwrap(), &Event::Click);
    assert!(asked.borrow().is_empty());
    assert_ne!(ph.error.get(), "");
    assert!(!ph.busy.get());

    let plain = page(true);
    assert!(
        by_id(&plain.r, "sign-in-phone").is_none(),
        "the password-only form is unchanged"
    );
}

#[quench_test::test]
fn the_phone_words_come_in_all_five_languages_and_english_for_any_other() {
    use forge_signin::PhoneText;
    let english = PhoneText::for_language("en-US");
    let mut seen = vec![english.button];
    for tag in ["pl-PL", "de-DE", "fr-FR", "es-ES"] {
        let words = PhoneText::for_language(tag);
        for (name, text) in [
            ("button", words.button),
            ("waiting", words.waiting),
            ("cancel", words.cancel),
            ("open", words.open),
        ] {
            assert!(!text.is_empty(), "{tag} {name}");
        }
        assert_ne!(words, english, "{tag} is its own language");
        assert!(
            !seen.contains(&words.button),
            "{tag} differs from the others"
        );
        seen.push(words.button);
    }
    // The first part of a tag decides; case and separators do not matter.
    assert_eq!(
        PhoneText::for_language("pl_PL.UTF-8"),
        PhoneText::for_language("pl")
    );
    assert_eq!(
        PhoneText::for_language("DE"),
        PhoneText::for_language("de-AT")
    );
    assert_eq!(PhoneText::for_language("sv-SE"), english);
    assert_eq!(PhoneText::for_language(""), english);
}

#[quench_test::test]
fn the_title_names_the_app_and_the_server_is_offered() {
    let p = page(true);
    let text = p.r.text();
    assert!(text.contains("Sign in to Daybook"), "{text}");
    for want in ["Server URL", "Username", "Password", "Authenticator code"] {
        assert!(text.contains(want), "{want} in {text}");
    }
    assert_eq!(inputs(&p.r).len(), 4);
    assert_eq!(
        p.r.attr(inputs(&p.r)[0], "value").as_deref(),
        Some("https://ennor.example")
    );
}

#[quench_test::test]
fn a_page_on_its_own_server_does_not_ask_for_it() {
    let p = page(false);
    assert!(!p.r.text().contains("Server URL"));
    assert_eq!(inputs(&p.r).len(), 3);
    let both = inputs(&p.r);
    p.r.fire(both[0], &Event::Input("ann".into()));
    p.r.fire(both[1], &Event::Input("hunter2".into()));
    submit(&p.r);
    assert_eq!(
        *p.seen.borrow(),
        [Credentials {
            server: String::new(),
            username: "ann".into(),
            password: "hunter2".into(),
            code: String::new(),
        }]
    );
}

#[quench_test::test]
fn the_form_checks_before_it_hands_anything_over() {
    let p = page(true);
    submit(&p.r);
    assert!(p.seen.borrow().is_empty(), "an empty form is not sent");
    assert!(!p.busy.get_untracked());
    let all = inputs(&p.r);
    p.r.fire(all[0], &Event::Input("ennor.example".into()));
    p.r.fire(all[1], &Event::Input("ann".into()));
    p.r.fire(all[2], &Event::Input("hunter2".into()));
    submit(&p.r);
    assert!(
        p.seen.borrow().is_empty(),
        "a server with no scheme is not sent"
    );
    assert!(p.r.text().contains("The address starts with https://"));
}

#[quench_test::test]
fn what_is_typed_is_cleaned_and_the_form_is_busy_until_the_app_says_otherwise() {
    let p = page(true);
    let all = inputs(&p.r);
    p.r.fire(all[0], &Event::Input("  https://ennor.example/ ".into()));
    p.r.fire(all[1], &Event::Input(" ann ".into()));
    p.r.fire(all[2], &Event::Input(" hunter 2 ".into()));
    p.r.fire(all[3], &Event::Input(" 123456 ".into()));
    submit(&p.r);
    assert_eq!(
        *p.seen.borrow(),
        [Credentials {
            server: "https://ennor.example".into(),
            username: "ann".into(),
            // The password is exactly what was typed.
            password: " hunter 2 ".into(),
            code: "123456".into(),
        }]
    );
    assert!(p.busy.get_untracked());
    // A second press while a try is going on sends nothing more.
    submit(&p.r);
    assert_eq!(p.seen.borrow().len(), 1);
    let button =
        p.r.document_order()
            .into_iter()
            .find(|n| p.r.attr(*n, "id").as_deref() == Some("sign-in"))
            .unwrap();
    assert_eq!(p.r.attr(button, "aria-busy").as_deref(), Some("true"));
    // The app answers: the form is ready again, and says why it failed.
    p.error.set("the user name or password is wrong".into());
    p.busy.set(false);
    assert!(p.r.text().contains("the user name or password is wrong"));
    assert_eq!(p.r.attr(button, "aria-busy").as_deref(), Some("false"));
}

#[quench_test::test]
fn the_password_is_hidden_until_the_eye_is_pressed_and_hidden_again() {
    let p = page(true);
    let by_id = |id: &str| {
        p.r.document_order()
            .into_iter()
            .find(|n| p.r.attr(*n, "id").as_deref() == Some(id))
            .unwrap()
    };
    let (password, eye) = (by_id("password"), by_id("show-password"));
    assert_eq!(p.r.attr(password, "type").as_deref(), Some("password"));
    p.r.fire(eye, &Event::Click);
    assert_eq!(p.r.attr(password, "type").as_deref(), Some("text"), "shown");
    p.r.fire(eye, &Event::Click);
    assert_eq!(
        p.r.attr(password, "type").as_deref(),
        Some("password"),
        "hidden"
    );
}

#[quench_test::test]
fn the_stylesheet_styles_what_the_form_builds() {
    for class in [
        ".fsi-login",
        ".fsi-title",
        ".fsi-form",
        ".fsi-error",
        ".fsi-submit",
    ] {
        assert!(forge_signin::STYLE.contains(class), "{class}");
    }
}

#[quench_test::test]
fn the_fields_say_what_they_take_so_a_password_manager_fills_them() {
    let p = page(true);
    let attr = |id: &str, name: &str| {
        let n =
            p.r.document_order()
                .into_iter()
                .find(|n| p.r.attr(*n, "id").as_deref() == Some(id))
                .unwrap();
        p.r.attr(n, name)
    };
    assert_eq!(
        attr("username", "autocomplete").as_deref(),
        Some("username")
    );
    assert_eq!(
        attr("password", "autocomplete").as_deref(),
        Some("current-password")
    );
    assert_eq!(attr("password", "type").as_deref(), Some("password"));
}

quench_test::main!();
