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
