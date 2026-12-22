//! The phone's frame with no host: the sign-in, the bar, the list of chats, and what Back does.
#![allow(clippy::unwrap_used, clippy::too_many_lines)]

use std::cell::RefCell;
use std::rc::Rc;

use quench_ui::Event;
use quench_ui::prelude::*;
use quench_ui::router::MemoryHistory;
use quench_ui::test_renderer::NodeId;
use sage_app::{Mobile, Msg, Request, Sage, Setup, sage};
use sage_core::{ConversationItem, ModelOption, ModelsView, Project};

type Asked = Rc<RefCell<Vec<Request>>>;

struct Live {
    r: Rc<TestRenderer>,
    asked: Asked,
    deliver: Rc<dyn Fn(Msg)>,
    back: Rc<dyn Fn() -> bool>,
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

/// Whether the element is switched off by the frame (`sgm-off`), itself or through an ancestor.
fn hidden(r: &TestRenderer, mut node: NodeId) -> bool {
    loop {
        if r.attr(node, "class")
            .is_some_and(|c| c.split_whitespace().any(|w| w == "sgm-off"))
        {
            return true;
        }
        match r.parent(node) {
            Some(parent) => node = parent,
            None => return false,
        }
    }
}

fn shown(l: &Live, id: &str) -> bool {
    present(&l.r, id) && !hidden(&l.r, find(&l.r, id))
}

fn live(signed_in: bool) -> Live {
    live_with(signed_in, "en-US", false)
}

fn live_with(signed_in: bool, language: &str, opens_links: bool) -> Live {
    let fresh = Rc::new(quench_ui::platform::ManualPlatform::new());
    quench_ui::platform::install(fresh);
    let asked: Asked = Rc::default();
    let log = asked.clone();
    let Sage {
        view,
        deliver,
        back,
    } = sage(
        Rc::new(move |q| log.borrow_mut().push(q)),
        Setup {
            now_ms: || 1_796_558_400_000,
            base: String::new(),
            language: language.into(),
            login_url: String::new(),
            history: Rc::new(MemoryHistory::new("/ui/home")),
            mobile: Some(Mobile {
                server: "https://example.org".into(),
                signed_in,
                opens_links,
            }),
        },
    );
    let r = Rc::new(TestRenderer::new());
    let mount = mount(&r, &r.root(), view);
    Live {
        r,
        asked,
        deliver,
        back,
        _mount: mount,
    }
}

fn models() -> ModelsView {
    ModelsView {
        switchboard_ok: true,
        ready: true,
        instances: vec![ModelOption {
            id: "i1".into(),
            model: "qwen".into(),
        }],
        defaults: Vec::new(),
        search_providers: Vec::new(),
        default_search_provider: String::new(),
        accept: String::new(),
    }
}

#[quench_test::test]
fn the_phone_is_another_way_to_sign_in_and_shows_its_number_until_it_ends() {
    let l = live(false);
    l.asked.borrow_mut().clear();
    l.r.fire(find(&l.r, "sign-in-phone"), &Event::Click);
    assert_eq!(
        l.asked.borrow().as_slice(),
        [Request::PhoneSignIn {
            server: "https://example.org".into()
        }]
    );
    (l.deliver)(Msg::PhoneNumber {
        number: "42".into(),
        link: "forge-phone://signin?c=42".into(),
    });
    assert!(l.r.text().contains("42"));
    l.asked.borrow_mut().clear();
    l.r.fire(find(&l.r, "phone-cancel"), &Event::Click);
    assert_eq!(l.asked.borrow().as_slice(), [Request::PhoneCancel]);
    // the host says it ended: the number goes, the form stays
    (l.deliver)(Msg::SignInFailed(String::new()));
    assert!(!l.r.text().contains("Open the Signet app"));
    assert!(shown(&l, "login"));
    // a phone sign-in that worked is a signed-in app
    (l.deliver)(Msg::PhoneNumber {
        number: "17".into(),
        link: String::new(),
    });
    (l.deliver)(Msg::SignedIn);
    assert!(!shown(&l, "login"));
    assert!(shown(&l, "sage"));
}

#[quench_test::test]
fn a_program_with_no_session_asks_nothing_until_it_signs_in() {
    let l = live(false);
    // (letting go of a stream that is not there is no call)
    assert!(
        l.asked.borrow().iter().all(|r| *r == Request::StopStream),
        "{:?}",
        l.asked.borrow()
    );
    assert!(shown(&l, "login"));
    assert!(!shown(&l, "sage"));
    l.asked.borrow_mut().clear();
    // the sign-in is sent with what was typed, the password once
    l.r.fire(find(&l.r, "username"), &Event::Input("alice".into()));
    l.r.fire(find(&l.r, "password"), &Event::Input("pw".into()));
    l.r.fire(find(&l.r, "login-form"), &Event::Submit);
    assert_eq!(
        l.asked.borrow().as_slice(),
        [Request::SignIn {
            server: "https://example.org".into(),
            username: "alice".into(),
            password: "pw".into(),
            code: String::new(),
        }]
    );
    // a refusal is said on the form and the form stays
    (l.deliver)(Msg::SignInFailed("wrong".into()));
    assert!(l.r.text().contains("wrong"));
    assert!(shown(&l, "login"));
    // success brings in the chats and asks for what the screens could not get before
    l.asked.borrow_mut().clear();
    (l.deliver)(Msg::SignedIn);
    assert!(!shown(&l, "login"));
    assert!(shown(&l, "sage"));
    let asked = l.asked.borrow().clone();
    for wanted in [
        Request::Sidebar,
        Request::Settings,
        Request::Models,
        Request::NewId,
    ] {
        assert!(asked.contains(&wanted), "{wanted:?} in {asked:?}");
    }
}

#[quench_test::test]
fn a_signed_in_program_starts_on_the_chat_and_asks_at_once() {
    let l = live(true);
    assert!(shown(&l, "sage"));
    assert!(!shown(&l, "login"));
    let asked = l.asked.borrow().clone();
    assert!(asked.contains(&Request::Sidebar));
    assert!(asked.contains(&Request::Models));
}

#[quench_test::test]
fn the_session_ending_shows_the_sign_in_again() {
    let l = live(true);
    (l.deliver)(Msg::SignedOut);
    assert!(shown(&l, "login"));
    assert!(!shown(&l, "sage"));
}

#[quench_test::test]
fn signing_out_asks_the_host_and_shows_the_sign_in() {
    let l = live(true);
    l.r.fire(find(&l.r, "sign-out"), &Event::Click);
    assert!(l.asked.borrow().contains(&Request::SignOut));
    assert!(shown(&l, "login"));
}

#[quench_test::test]
fn back_closes_what_is_open_then_shows_the_chats_then_leaves() {
    let l = live(true);
    (l.deliver)(Msg::Models(models()));
    (l.deliver)(Msg::Projects(vec![Project {
        id: "p1".into(),
        name: "Lab".into(),
        updated_at: String::new(),
        instructions: String::new(),
    }]));
    (l.deliver)(Msg::Conversations(vec![ConversationItem {
        id: "c1".into(),
        title: "First".into(),
        project_id: None,
        updated_at: "2026-12-08T09:00:00Z".into(),
    }]));
    // the chat is on screen; the list is hidden
    let list = find(&l.r, "new-chat");
    assert!(hidden(&l.r, list));
    // a dialog is closed first
    l.r.fire(find(&l.r, "new-project"), &Event::Click);
    assert!(present(&l.r, "new-project-form"));
    assert!((l.back)());
    assert!(!present(&l.r, "new-project-form"));
    // then the chats come up
    assert!((l.back)());
    assert!(!hidden(&l.r, find(&l.r, "new-chat")));
    // and with the chats shown there is nothing left: the program may leave
    assert!(!(l.back)());
}

#[quench_test::test]
fn choosing_a_chat_hides_the_list_and_the_menu_opens_by_a_tap() {
    let l = live(true);
    (l.deliver)(Msg::Models(models()));
    (l.deliver)(Msg::Conversations(vec![ConversationItem {
        id: "c1".into(),
        title: "First".into(),
        project_id: None,
        updated_at: "2026-12-08T09:00:00Z".into(),
    }]));
    // open the chats with the bar's button
    let bar_button =
        l.r.document_order()
            .into_iter()
            .find(|n| l.r.attr(*n, "aria-label").as_deref() == Some("Chats"))
            .unwrap();
    l.r.fire(bar_button, &Event::Click);
    assert!(!hidden(&l.r, find(&l.r, "new-chat")));
    // a conversation's menu is closed until it is tapped, and what it holds is not on screen before
    assert!(!present(&l.r, "history-item-c1") || !l.r.html().contains("data-action=\"rename\""));
    let trigger =
        l.r.document_order()
            .into_iter()
            .find(|n| {
                l.r.attr(*n, "title").as_deref() == Some("Chat options")
                    || l.r.attr(*n, "aria-label").as_deref() == Some("Chat options")
            })
            .unwrap_or_else(|| panic!("no menu trigger: {}", l.r.html()));
    l.r.fire(trigger, &Event::Click);
    assert!(l.r.html().contains("data-action=\"rename\""));
    // choosing the chat is the address changing: the list gives way
    let link =
        l.r.document_order()
            .into_iter()
            .find(|n| l.r.attr(*n, "href").as_deref() == Some("/ui/home?conversation_id=c1"))
            .unwrap_or_else(|| panic!("no link: {}", l.r.html()));
    l.r.fire(link, &Event::Click);
    assert!(hidden(&l.r, find(&l.r, "new-chat")));
}

#[quench_test::test]
fn the_model_picker_is_an_icon_that_opens_the_choices_and_changes_the_model() {
    let l = live(true);
    let mut view = models();
    view.instances.push(ModelOption {
        id: "i2".into(),
        model: "llama".into(),
    });
    (l.deliver)(Msg::Models(view));
    let chips = |l: &Live| -> Vec<NodeId> {
        l.r.document_order()
            .into_iter()
            .filter(|n| {
                l.r.attr(*n, "class")
                    .is_some_and(|c| c.split_whitespace().any(|w| w == "sg-iconchip"))
            })
            .collect()
    };
    // the language's, the search provider's and the model's: icons with the chosen one as their name
    let picked = chips(&l);
    assert_eq!(picked.len(), 3, "{}", l.r.html());
    let model = picked[2];
    assert!(l.r.attr(model, "aria-label").unwrap().contains("qwen"));
    assert!(!l.r.html().contains("llama"), "the choices stay closed");
    l.r.fire(model, &Event::Click);
    let items: Vec<NodeId> =
        l.r.document_order()
            .into_iter()
            .filter(|n| {
                l.r.attr(*n, "class")
                    .is_some_and(|c| c.split_whitespace().any(|w| w == "fui-dropdown-item"))
            })
            .collect();
    assert_eq!(items.len(), 2, "{}", l.r.html());
    assert!(l.r.html().contains("llama"));
    l.r.fire(items[1], &Event::Click);
    assert!(
        l.r.attr(chips(&l)[2], "aria-label")
            .unwrap()
            .contains("llama")
    );
    assert!(
        !l.r.html().contains("fui-dropdown-menu"),
        "choosing closes it"
    );
}

quench_test::main!();

#[quench_test::test]
fn the_camera_is_offered_only_when_the_service_takes_pictures() {
    let l = live(true);
    (l.deliver)(Msg::Models(models()));
    let camera = |l: &Live| {
        l.r.document_order()
            .into_iter()
            .any(|n| l.r.attr(n, "id").as_deref() == Some("camera"))
    };
    assert!(!camera(&l), "the service takes no pictures");
    let mut view = models();
    view.accept = ".txt,.jpg,.png".into();
    (l.deliver)(Msg::Models(view));
    assert!(camera(&l), "{}", l.r.html());
}

#[quench_test::test]
fn a_refused_upload_stays_as_a_notice_until_it_is_closed() {
    let l = live(true);
    (l.deliver)(Msg::Models(models()));
    (l.deliver)(Msg::Rejected("Unsupported file type".into()));
    assert!(l.r.html().contains("Unsupported file type"));
    l.r.fire(find(&l.r, "notice-close"), &Event::Click);
    assert!(
        !l.r.html().contains("Unsupported file type"),
        "{}",
        l.r.html()
    );
}

#[quench_test::test]
fn the_language_is_an_icon_that_opens_the_languages() {
    let l = live(true);
    let chip = find(&l.r, "language");
    assert!(!l.r.html().contains("Deutsch"), "closed at first");
    l.r.fire(chip, &Event::Click);
    assert!(l.r.html().contains("Deutsch"));
    l.r.fire(find(&l.r, "language-de-DE"), &Event::Click);
    assert!(
        l.asked
            .borrow()
            .iter()
            .any(|r| matches!(r, Request::Language(c) if c == "de-DE")),
        "{:?}",
        l.asked.borrow()
    );
    assert!(!l.r.html().contains("Deutsch"), "closed after the choice");
}

#[quench_test::test]
fn a_notice_goes_when_the_person_does_something_else() {
    let l = live(true);
    (l.deliver)(Msg::Models(models()));
    (l.deliver)(Msg::Rejected("Unsupported file type".into()));
    assert!(l.r.html().contains("Unsupported file type"));
    l.r.fire(find(&l.r, "language"), &Event::Click);
    l.r.fire(find(&l.r, "language-de-DE"), &Event::Click);
    assert!(!l.r.html().contains("Unsupported file type"));
}

fn show_number(l: &Live) {
    l.r.fire(find(&l.r, "sign-in-phone"), &Event::Click);
    (l.deliver)(Msg::PhoneNumber {
        number: "42".into(),
        link: "forge-phone://signin?c=42".into(),
    });
}

#[quench_test::test]
fn the_phone_app_is_opened_on_the_link_that_came_with_the_number() {
    let l = live_with(false, "en-US", true);
    show_number(&l);
    assert!(l.r.text().contains("Open the phone app"));
    l.asked.borrow_mut().clear();
    l.r.fire(find(&l.r, "phone-open"), &Event::Click);
    assert_eq!(
        l.asked.borrow().as_slice(),
        [Request::OpenLink("forge-phone://signin?c=42".into())]
    );
    // the link goes with the sign-in
    (l.deliver)(Msg::SignInFailed(String::new()));
    assert!(!present(&l.r, "phone-open"));
}

#[quench_test::test]
fn there_is_no_open_button_where_the_phone_app_is_not_on_this_device() {
    let l = live_with(false, "en-US", false);
    show_number(&l);
    assert!(l.r.text().contains("42"));
    assert!(!present(&l.r, "phone-open"));
}

#[quench_test::test]
fn the_phone_card_speaks_the_apps_language() {
    let l = live_with(false, "pl-PL", true);
    show_number(&l);
    assert!(l.r.text().contains("Otwórz aplikację w telefonie"));
    assert!(!l.r.text().contains("Open the phone app"));
}
