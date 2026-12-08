//! The screens, as functions from the state to a view.

use std::rc::Rc;

use quench_ui::i18n::I18n;
use quench_ui::prelude::*;
use quench_ui::router::link;

use crate::live::{Notice, Problem, Request, State};

mod canvas;
mod chat;
mod dialogs;
pub(crate) mod icons;
mod init;
mod manage;
mod markdown;
mod page;
mod sidebar;

pub(crate) use canvas::canvas;
pub(crate) use chat::chat;
pub(crate) use dialogs::dialogs;
pub(crate) use init::initializing;
pub(crate) use manage::open_share;
pub(crate) use sidebar::sidebar;

/// What every screen needs of the app.
#[derive(Clone)]
pub struct Env {
    pub t: Rc<I18n>,
    pub base: String,
    pub ask: Rc<dyn Fn(Request)>,
    pub login: String,
    /// Whether this is the phone's program (no page script: a `<details>` menu is not opened by a tap there).
    pub mobile: bool,
    /// Opens a block of an answer in the canvas.
    pub open: Rc<dyn Fn(sage_core::artifact::Artifact)>,
}

impl std::fmt::Debug for Env {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Env")
            .field("base", &self.base)
            .field("login", &self.login)
            .field("mobile", &self.mobile)
            .finish_non_exhaustive()
    }
}

impl Env {
    pub(crate) fn path(&self, rest: &str) -> String {
        format!("{}/ui{rest}", self.base)
    }

    /// The service's words for a failure: an `api_error_*` code is translated, anything else shown as it is.
    pub(crate) fn words(&self, text: &str) -> String {
        if text.starts_with("api_error_") || text.starts_with("ui_") {
            self.t.t(text)
        } else {
            text.to_string()
        }
    }
}

#[must_use]
pub fn not_found(env: &Env) -> View {
    div()
        .class("sg-page")
        .child(
            p().attr("id", "not-found")
                .class("fui-empty")
                .text(env.t.t("ui_not_found")),
        )
        .child(link(&env.path("/home")).text(env.t.t("ui_home_button")))
        .into_view()
}

/// What went wrong with the last read or change, above the page.
pub(crate) fn banner(env: &Env, state: &State) -> View {
    let (problem, notice, login, t) = (
        state.problem.clone(),
        state.notice.clone(),
        env.login.clone(),
        Rc::clone(&env.t),
    );
    let env = env.clone();
    let dismiss = state.notice.clone();
    View::dynamic(move || match (problem.get(), notice.get()) {
        (Some(Problem::Failed(why)), _) => p()
            .attr("id", "problem")
            .class("fui-notice fui-notice-error")
            .text(why)
            .into_view(),
        (Some(Problem::SignedOut), _) => p()
            .attr("id", "problem")
            .class("fui-notice fui-notice-error")
            .child(span().text(format!("{} ", t.t("ui_session_ended"))))
            .child(
                a().attr("id", "sign-in")
                    .attr("href", login.clone())
                    .text(t.t("ui_sign_in")),
            )
            .into_view(),
        (_, Some(Notice::ErrKey(key))) => error_notice(&dismiss, t.t(&key)),
        (_, Some(Notice::Err(why))) => error_notice(&dismiss, env.words(&why)),
        _ => View::Empty,
    })
}

/// An error that stays until it is read: the text and a button that clears it.
fn error_notice(slot: &Signal<Option<Notice>>, text: String) -> View {
    let slot = slot.clone();
    p().attr("id", "notice")
        .class("fui-notice fui-notice-error sg-notice")
        .child(span().class("sg-notice-text").text(text))
        .child(
            button()
                .attr("type", "button")
                .attr("id", "notice-close")
                .class("sg-notice-close")
                .attr("aria-label", "Close")
                .on_click(move || slot.set(None))
                .text("×"),
        )
        .into_view()
}

/// A transparent layer over the screen behind an open menu: touching anywhere else closes it.
pub(crate) fn scrim(close: impl Fn() + 'static) -> Element {
    button()
        .attr("type", "button")
        .class("sg-scrim")
        .attr("aria-label", "Close")
        .on_click(close)
}

/// A menu opened by its trigger. In a page it is the browser's `<details>`; in the phone's program, where nothing opens a
/// `<details>`, it is a button that shows and hides the list. `items` is given the signal that closes the menu, for the items that
/// should close it.
pub(crate) fn menu(
    env: &Env,
    trigger_class: &str,
    title: &str,
    glyph: &str,
    items: impl Fn(&Signal<bool>) -> Vec<Element> + 'static,
) -> Element {
    let open = create_signal(false);
    if env.mobile {
        let toggle = open.clone();
        let shown = open.clone();
        return div()
            .class("fui-dropdown sg-menu")
            .child(
                button()
                    .attr("type", "button")
                    .class(trigger_class)
                    .attr("title", title)
                    .attr("aria-label", title)
                    .on_click(move || toggle.update(|o| *o = !*o))
                    .text(glyph),
            )
            .child(View::dynamic(move || {
                if shown.get() {
                    let away = open.clone();
                    div()
                        .child(scrim(move || away.set(false)))
                        .child(
                            div()
                                .class("fui-dropdown-menu")
                                .children(items(&open).into_iter().map(IntoView::into_view)),
                        )
                        .into_view()
                } else {
                    View::Empty
                }
            }));
    }
    element("details")
        .class("fui-dropdown sg-menu")
        .child(
            element("summary")
                .class(trigger_class)
                .attr("title", title)
                .attr("aria-label", title)
                .text(glyph),
        )
        .child(
            div()
                .class("fui-dropdown-menu")
                .children(items(&open).into_iter().map(IntoView::into_view)),
        )
}
