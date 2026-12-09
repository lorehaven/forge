//! The interface of Folio: the library of sets, a set with its sources and what is made from them, the study sessions,
//! quizzes and exams, the plan and the shared sets. The app does no I/O of its own: every call goes through [`api`], over
//! the [`api::Host`] the page installs, so the same screens run in the browser and in tests.

// A page has one thread: the futures of its calls are not `Send`, and need not be.
#![allow(clippy::future_not_send)]
// The screens are long builders of views, with the short names of their signals.
#![allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::type_complexity,
    clippy::option_if_let_else,
    clippy::needless_pass_by_value,
    clippy::too_long_first_doc_paragraph,
    clippy::doc_markdown,
    clippy::similar_names,
    clippy::redundant_clone,
    clippy::redundant_closure_for_method_calls,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

pub mod api;
pub mod chat;
pub mod dialogs;
pub mod exam;
pub mod home;
pub mod materials;
pub mod set;
pub mod shell;
pub mod state;
pub mod study;
pub mod ui;
pub mod util;

use std::rc::Rc;

use quench_ui::prelude::*;
use quench_ui::router::{History, Router, Routes, layout, link};

use crate::set::Scope;
use crate::util::{Page, home_url, page_of};

/// The app's own stylesheet, on the tokens of `forge-shell`.
pub const STYLE: &str = include_str!("style.css");

/// What the page hands the app.
#[allow(missing_debug_implementations)] // holds trait objects
pub struct Setup {
    /// Where the page's address lives.
    pub history: Rc<dyn History>,
    /// What sends the app's requests.
    pub host: Rc<dyn api::Host>,
}

fn missing() -> View {
    div()
        .class("fo-page")
        .child(h1().text("There is no such page"))
        .child(
            link(&home_url())
                .class("fui-link")
                .text("Back to the library"),
        )
        .into_view()
}

/// The page the address points to. It is built again only when the page changes, not on every move inside it.
fn screen(ctx: &quench_ui::router::RouteContext) -> View {
    let ctx = ctx.clone();
    let page = create_memo(move || page_of(&ctx.location().path));
    View::dynamic(move || match page.get() {
        Page::Home => home::home(),
        Page::Set { id, tab } => set::page(Scope::Own(id), tab),
        Page::Attempt(id) => study::attempt(&id),
        Page::Shared { token, tab } => set::page(Scope::Shared(token), tab),
        Page::Missing => missing(),
    })
}

/// Every address of the app, under the service's prefix: `<base>/ui/home` (and `<base>/ui`) is the library, `<base>/ui/s/<set>/<tab>` a set,
/// `<base>/ui/a/<attempt>` a quiz or exam, `<base>/ui/plan`, `<base>/ui/exams`, and `<base>/ui/shared/<token>/<tab>` a shared set. Build it
/// inside the reactive root, with the router, after the host is installed.
#[must_use]
pub fn routes_view(router: &Router) -> View {
    let prefix = format!("{}/ui", api::base());
    let prefix = prefix.trim_start_matches('/').to_string();
    Routes::new()
        .layout(
            layout(&prefix, shell::page)
                .route("", screen)
                .route("*rest", screen),
        )
        .not_found(|_| missing())
        .view(router)
}

/// The app: installs the host and builds the screens over the page's history.
#[must_use]
pub fn folio(setup: Setup) -> View {
    api::install(setup.host);
    let router = Router::new(setup.history);
    routes_view(&router)
}
