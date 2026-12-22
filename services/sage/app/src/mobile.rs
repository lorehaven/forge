//! The phone's frame: Sage in a program of its own, with no page around it.
//!
//! The browser's frame (a side panel and a top bar driven by the page's script) does not fit a phone, so here the app has
//! a bar with the chats' button, the title and *new chat*, and the chats' list (the sidebar) takes the screen when it is
//! opened. Before that comes a sign-in, since the program has no login page to send the person to.

use std::rc::Rc;

use quench_ui::kit::icon_button;
use quench_ui::prelude::*;
use quench_ui::router::Router;

use crate::live::{LANGUAGES, Notice, Request, State, new_chat_url};
use crate::screens::{self, Env};

/// What a program that signs in by itself needs to be told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mobile {
    /// The server the sign-in offers until another is typed.
    pub server: String,
    /// Whether a session from an earlier run exists, so the sign-in is skipped.
    pub signed_in: bool,
    /// Whether the phone app is on this device and the host can open a link for it (the Android program).
    pub opens_links: bool,
}

/// The sign-in form: the one every forge app shows. The password goes to the host once and is not kept.
pub(crate) fn sign_in(env: &Env, state: &State, mobile: &Mobile) -> View {
    let (ask, origin) = (Rc::clone(&env.ask), state.origin.clone());
    let phone = {
        let (start_ask, cancel_ask, origin, signing) = (
            Rc::clone(&env.ask),
            Rc::clone(&env.ask),
            state.origin.clone(),
            state.signing.clone(),
        );
        let (number, ended) = (state.phone_number.clone(), state.signing.clone());
        let (link, open_ask) = (state.phone_link.clone(), Rc::clone(&env.ask));
        forge_signin::Phone {
            number,
            text: forge_signin::PhoneText::for_language(&env.t.language()),
            link,
            open: mobile.opens_links.then(|| {
                Rc::new(move |url: String| open_ask(Request::OpenLink(url))) as Rc<dyn Fn(String)>
            }),
            start: Rc::new(move |server| {
                origin.set(server.clone());
                signing.set(true);
                start_ask(Request::PhoneSignIn { server });
            }),
            cancel: Rc::new(move || {
                cancel_ask(Request::PhoneCancel);
                ended.set(false);
            }),
        }
    };
    forge_signin::form_with_phone(
        forge_signin::SignIn {
            app: "Sage",
            server: &mobile.server,
            ask_server: true,
        },
        state.signing.clone(),
        state.sign_in_error.clone(),
        Rc::new(move |c: forge_signin::Credentials| {
            origin.set(c.server.clone());
            ask(Request::SignIn {
                server: c.server,
                username: c.username,
                password: c.password,
                code: c.code,
            });
        }),
        Some(phone),
    )
}

/// A title that fits the bar on one line: the native renderer cannot cut it with an ellipsis itself.
fn shorten(title: &str) -> String {
    const MAX: usize = 20;
    let title = title.trim();
    if title.chars().count() <= MAX {
        return title.to_string();
    }
    let head: String = title.chars().take(MAX - 1).collect();
    format!("{}…", head.trim_end())
}

/// The language and the sign-out, under the list of chats. (The native renderer has no drop-down: the language is an icon that
/// opens a list of its own.)
fn account(env: &Env, state: &State) -> Element {
    let open = create_signal(false);
    let (toggle, shown) = (open.clone(), open.clone());
    let languages = {
        let env = env.clone();
        div()
            .class("fui-dropdown fui-dropdown-up sg-menu sg-picker sgm-languages")
            .child(
                button()
                    .attr("type", "button")
                    .attr("id", "language")
                    .class("sg-iconchip")
                    .attr("title", env.t.t("locale_label"))
                    .attr("aria-label", env.t.t("locale_label"))
                    .on_click(move || toggle.update(|o| *o = !*o))
                    .child(screens::icons::icon(screens::icons::Icon::Language)),
            )
            .child(View::dynamic(move || {
                if !shown.get() {
                    return View::Empty;
                }
                let rows = LANGUAGES.iter().map(|(code, name)| {
                    let (t, ask, close) = (Rc::clone(&env.t), Rc::clone(&env.ask), open.clone());
                    let current = Rc::clone(&env.t);
                    button()
                        .attr("type", "button")
                        .attr("id", format!("language-{code}"))
                        .class("fui-dropdown-item")
                        .on_click(move || {
                            t.set_language(code);
                            ask(Request::Language((*code).to_string()));
                            close.set(false);
                        })
                        .child(span().class("sg-tick").text_fn(move || {
                            if current.language() == *code {
                                "✓"
                            } else {
                                ""
                            }
                            .to_string()
                        }))
                        .child(span().class("sg-pick-label").text(*name))
                        .into_view()
                });
                let away = open.clone();
                div()
                    .child(screens::scrim(move || away.set(false)))
                    .child(div().class("fui-dropdown-menu").children(rows))
                    .into_view()
            }))
    };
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
                .map_or_else(|| "Sage".to_string(), |c| shorten(&c.title));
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
            } else {
                // Nothing to share yet: say so, a tap that does nothing looks broken.
                state
                    .notice
                    .set(Some(Notice::ErrKey("api_error_nothing_to_share".into())));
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

#[cfg(test)]
mod tests {
    use super::shorten;

    #[test]
    fn a_long_title_is_cut_with_an_ellipsis_and_a_short_one_is_kept() {
        assert_eq!(shorten("Short title"), "Short title");
        let cut = shorten("A title that is much too long to fit the bar of a phone");
        assert!(cut.ends_with('…'), "{cut}");
        assert!(cut.chars().count() <= 20, "{cut}");
    }
}
