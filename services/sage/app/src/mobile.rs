//! The phone's frame: Sage in a program of its own, with no page around it.
//!
//! The browser's frame (a side panel and a top bar driven by the page's script) does not fit a phone, so here the app has
//! a bar with the chats' button, the title and *new chat*, and the chats' list (the sidebar) takes the screen when it is
//! opened. Before that comes a sign-in, since the program has no login page to send the person to.

use std::rc::Rc;

use quench_ui::form::{Field, Form, rules};
use quench_ui::kit::{icon_button, text_field};
use quench_ui::prelude::*;
use quench_ui::router::Router;

use crate::live::{LANGUAGES, Request, State, new_chat_url};
use crate::screens::{self, Env};

/// What a program that signs in by itself needs to be told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mobile {
    /// The server the sign-in offers until another is typed.
    pub server: String,
    /// Whether a session from an earlier run exists, so the sign-in is skipped.
    pub signed_in: bool,
}

/// The sign-in form: the server, a user name and a password; the password goes to the host once and is not kept.
pub(crate) fn sign_in(env: &Env, state: &State, mobile: &Mobile) -> View {
    let server = Field::new("server", &mobile.server).rule(rules::check(
        |v| v.starts_with("https://") || v.starts_with("http://"),
        "The address starts with https://",
    ));
    let user = Field::new("username", "").rule(rules::required("Enter your user name"));
    let password = Field::new("password", "").rule(rules::required("Enter your password"));
    let form = Form::new().field(&server).field(&user).field(&password);
    let (server_in, user_in, password_in) = (server.clone(), user.clone(), password.clone());
    let (busy, shown_busy, error) = (
        state.signing.clone(),
        state.signing.clone(),
        state.sign_in_error.clone(),
    );
    let ask = Rc::clone(&env.ask);
    div()
        .attr("id", "login")
        .class("sgm-login")
        .child(h2().text(format!("Sage · {}", env.t.t("ui_sign_in"))))
        .child(
            form.element(move |_| {
                busy.set(true);
                ask(Request::SignIn {
                    server: server_in.value().trim().trim_end_matches('/').to_string(),
                    username: user_in.value().trim().to_string(),
                    password: password_in.value(),
                });
            })
            .attr("id", "login-form")
            .child(text_field("Server URL", &server, "url", None))
            .child(text_field("Username", &user, "text", None))
            .child(text_field("Password", &password, "password", None))
            .child(
                p().attr("id", "login-error")
                    .class("sgm-error")
                    .text_fn(move || error.get()),
            )
            .child(form.error_view())
            .child(
                button()
                    .attr("type", "submit")
                    .attr("id", "sign-in")
                    .class("sg-btn sg-primary")
                    .attr_fn("aria-busy", move || shown_busy.get().to_string())
                    .text(env.t.t("ui_sign_in")),
            ),
        )
        .into_view()
}

/// The language and the sign-out, under the list of chats. (The native renderer has no drop-down, so the languages are buttons.)
fn account(env: &Env, state: &State) -> Element {
    let mut languages = div().class("sgm-languages");
    for (code, name) in LANGUAGES {
        let (t, ask) = (Rc::clone(&env.t), Rc::clone(&env.ask));
        let shown = Rc::clone(&env.t);
        languages = languages.child(
            button()
                .attr("type", "button")
                .attr("id", format!("language-{code}"))
                .class("sg-btn sg-small")
                .class_if("sg-primary", move || shown.language() == code)
                .on_click(move || {
                    t.set_language(code);
                    ask(Request::Language(code.to_string()));
                })
                .text(name),
        );
    }
    let out = {
        let (ask, state) = (Rc::clone(&env.ask), state.clone());
        button()
            .attr("type", "button")
            .attr("id", "sign-out")
            .class("sg-btn")
            .on_click(move || {
                ask(Request::SignOut);
                state.signed_in.set(false);
            })
            .text(env.t.t("ui_logout"))
    };
    div().class("sgm-account").child(languages).child(out)
}

/// The bar, the banner, and the chat or the list of chats under them.
pub(crate) fn frame(
    env: &Env,
    state: &State,
    router: &Router,
    list: View,
    banner: View,
    pages: View,
) -> View {
    let show = state.show_list.clone();
    {
        // Choosing a chat (or starting one) is the address changing: the list gives way to it.
        let (router, show) = (router.clone(), show.clone());
        create_effect(move || {
            let _ = router.location();
            untrack(|| show.set(false));
        });
    }
    let title = {
        let state = state.clone();
        View::dynamic(move || {
            let active = state.active.get();
            let convs = state.convs.get();
            let name = convs
                .iter()
                .find(|c| c.id == active.id && !c.title.trim().is_empty())
                .map_or_else(|| "Sage".to_string(), |c| c.title.clone());
            h1().class("q-appbar-title sgm-title")
                .text(name)
                .into_view()
        })
    };
    let menu = {
        let show = show.clone();
        icon_button("Chats", "☰", move || show.update(|s| *s = !*s)).into_view()
    };
    let fresh = {
        let (router, state, base) = (router.clone(), state.clone(), env.base.clone());
        icon_button(&env.t.t("ui_sidebar_new_chat"), "+", move || {
            let project = state.active.with_untracked(|a| a.project_id.clone());
            router.navigate(&new_chat_url(&base, project.as_deref()));
        })
        .into_view()
    };
    // Sharing the chat that is open (the link dialog), once it has something in it.
    let share = {
        let (env, state) = (env.clone(), state.clone());
        icon_button(&env.t.t("ui_share_open"), "⇪", move || {
            let id = state.active.with_untracked(|a| a.id.clone());
            if state.active.with_untracked(|a| !a.messages.is_empty()) {
                screens::open_share(&env, &state, &id);
            }
        })
        .into_view()
    };
    let (shown_list, shown_chat) = (show.clone(), show);
    div()
        .attr("id", "sage")
        .class("sgm-app")
        .child(
            header()
                .class("q-appbar sgm-bar")
                .child(menu)
                .child(title)
                .child(div().class("q-appbar-actions").child(share).child(fresh)),
        )
        .child(banner)
        .child(
            div()
                .class("sgm-body")
                .child(
                    div()
                        .class("sgm-pane sgm-list")
                        .class_if("sgm-off", move || !shown_list.get())
                        .child(list)
                        .child(account(env, state)),
                )
                .child(
                    div()
                        .class("sgm-pane sgm-chatpane")
                        .class_if("sgm-off", move || shown_chat.get())
                        .child(pages),
                ),
        )
        .into_view()
}

/// What the phone's Back button does, in order: close the dialog, close the canvas, show the chats; with the chats shown (or
/// nobody signed in) it does nothing, and the program leaves.
pub(crate) fn back(state: &State) -> Rc<dyn Fn() -> bool> {
    let state = state.clone();
    Rc::new(move || {
        if !state.signed_in.get_untracked() {
            return false;
        }
        if state.dialog.with_untracked(Option::is_some) {
            state.dialog.set(None);
            return true;
        }
        if state.canvas.with_untracked(Option::is_some) {
            state.canvas.set(None);
            return true;
        }
        if state.show_list.get_untracked() {
            return false;
        }
        state.show_list.set(true);
        true
    })
}
