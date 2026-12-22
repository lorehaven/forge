//! The sign-in screen with no host: the phone is another way in, and its number shows until the sign-in ends.
#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::rc::Rc;

use quench_ui::Event;
use quench_ui::prelude::*;
use quench_ui::test_renderer::NodeId;
use scriptorium_core::offline::Shelf;
use scriptorium_mobile::{Msg, Request, Scriptorium, Setup, scriptorium};

struct Live {
    r: Rc<TestRenderer>,
    asked: Rc<RefCell<Vec<Request>>>,
    deliver: Rc<dyn Fn(Msg)>,
    _mount: quench_ui::Mount<TestRenderer>,
}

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

fn live() -> Live {
    live_with("", false)
}

fn live_with(language: &str, phone_app: bool) -> Live {
    let fresh = Rc::new(quench_ui::platform::ManualPlatform::new());
    quench_ui::platform::install(fresh);
    let asked: Rc<RefCell<Vec<Request>>> = Rc::default();
    let log = asked.clone();
    let Scriptorium { view, deliver, .. } = scriptorium(
        Rc::new(move |q| log.borrow_mut().push(q)),
        Setup {
            server: "https://example.org".into(),
            signed_in: false,
            library: Vec::new(),
            shelf: Shelf::default(),
            size: 0,
            open: Rc::new(|_| None),
            picture: Rc::new(|_, _| {}),
            measure: Rc::new(|text, size, _| {
                size * 0.5 * f32::from(u16::try_from(text.len()).unwrap_or(0))
            }),
            release: Rc::new(|| {}),
            language: language.into(),
            phone_app,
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

fn number(n: u32) -> Msg {
    Msg::PhoneNumber {
        number: n.to_string(),
        link: format!("forge-phone://signin?c=c{n}"),
    }
}

#[quench_test::test]
fn the_phone_is_another_way_to_sign_in_and_shows_its_number_until_it_ends() {
    let l = live();
    l.asked.borrow_mut().clear();
    l.r.fire(find(&l.r, "sign-in-phone"), &Event::Click);
    assert_eq!(
        l.asked.borrow().as_slice(),
        [Request::PhoneSignIn {
            server: "https://example.org".into()
        }]
    );
    assert!(!present(&l.r, "phone-waiting"));
    (l.deliver)(number(42));
    assert!(present(&l.r, "phone-waiting"));
    assert!(l.r.text().contains("42"));
    // giving up is passed on and the number goes
    l.asked.borrow_mut().clear();
    l.r.fire(find(&l.r, "phone-cancel"), &Event::Click);
    assert_eq!(l.asked.borrow().as_slice(), [Request::PhoneCancel]);
    // the host says it ended: the number goes, the form stays
    (l.deliver)(Msg::SignInFailed(String::new()));
    assert!(!present(&l.r, "phone-waiting"));
    assert!(present(&l.r, "sign-in-phone"));
    // a failure is said on the form
    (l.deliver)(number(17));
    (l.deliver)(Msg::SignInFailed("denied".into()));
    assert!(!present(&l.r, "phone-waiting"));
    assert!(l.r.text().contains("denied"));
    // a phone sign-in that worked leaves the form
    (l.deliver)(number(17));
    (l.deliver)(Msg::SignedIn);
    assert!(!present(&l.r, "sign-in-phone"));
    assert!(!present(&l.r, "phone-waiting"));
    assert!(l.asked.borrow().contains(&Request::Refresh));
}

#[quench_test::test]
fn the_phone_app_is_offered_only_where_it_is_and_is_asked_to_open_the_link() {
    // on a computer: no button
    let l = live_with("", false);
    l.r.fire(find(&l.r, "sign-in-phone"), &Event::Click);
    (l.deliver)(number(42));
    assert!(present(&l.r, "phone-waiting"));
    assert!(!present(&l.r, "phone-open"));

    // on the phone: the button asks the host to open the link that came with the number
    let l = live_with("", true);
    l.r.fire(find(&l.r, "sign-in-phone"), &Event::Click);
    assert!(!present(&l.r, "phone-open"));
    (l.deliver)(number(42));
    assert!(present(&l.r, "phone-open"));
    l.asked.borrow_mut().clear();
    l.r.fire(find(&l.r, "phone-open"), &Event::Click);
    assert_eq!(
        l.asked.borrow().as_slice(),
        [Request::OpenLink("forge-phone://signin?c=c42".into())]
    );
    // the link goes with the number
    (l.deliver)(Msg::SignInFailed(String::new()));
    assert!(!present(&l.r, "phone-open"));
    (l.deliver)(number(7));
    l.asked.borrow_mut().clear();
    l.r.fire(find(&l.r, "phone-open"), &Event::Click);
    assert_eq!(
        l.asked.borrow().as_slice(),
        [Request::OpenLink("forge-phone://signin?c=c7".into())]
    );
    (l.deliver)(Msg::SignedIn);
    assert!(!present(&l.r, "phone-open"));
}

#[quench_test::test]
fn the_words_of_the_phone_sign_in_follow_the_language() {
    let polish = live_with("pl-PL", true);
    assert!(polish.r.text().contains("Zaloguj się telefonem"));
    polish
        .r
        .fire(find(&polish.r, "sign-in-phone"), &Event::Click);
    (polish.deliver)(number(42));
    assert!(polish.r.text().contains("Anuluj"));
    assert!(polish.r.text().contains("Otwórz aplikację w telefonie"));

    let english = live_with("", false);
    assert!(english.r.text().contains("Sign in with your phone"));
    let german = live_with("de_DE.UTF-8", false);
    assert!(german.r.text().contains("Mit dem Telefon anmelden"));
}

quench_test::main!();
