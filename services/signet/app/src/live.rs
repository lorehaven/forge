//! The app against a host.

use std::cell::RefCell;
use std::rc::Rc;

use quench_ui::form::Field;
use quench_ui::prelude::*;

use crate::codes::{self, Listed};
use crate::i18n::{Say, Words};

/// What the app asks its host to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// The person agreed to add this phone to the account the request link was made for.
    ConfirmEnrol,
    /// The person decided on the sign-in shown: approve with the number typed, or refuse.
    Answer { approve: bool, number: String },
    /// Forget this phone here (it stays in the account until it is removed there).
    Forget,
    /// Show the authenticator codes (the host asks for the fingerprint or screen lock to open them).
    OpenCodes,
    /// Close the codes: the host forgets them again.
    Lock,
    /// Add the account that was typed in.
    AddAccount {
        issuer: String,
        name: String,
        secret: String,
    },
    /// The person agreed to the account a link brought.
    ConfirmAccount,
    /// Remove an account (the person has tapped twice).
    RemoveAccount(String),
}

/// One account's current code, as the host computed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeRow {
    pub id: String,
    pub issuer: String,
    pub name: String,
    /// The digits, without a space.
    pub code: String,
    /// Seconds until it changes.
    pub left: u64,
}

/// A phone that is set up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    /// What the account's page calls this phone.
    pub name: String,
    pub username: String,
    /// The server it signs in to.
    pub server: String,
}

/// What a sign-in request says about who asks, as the server saw it. This is what the person checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub server: String,
    pub username: String,
    pub ip: String,
    pub user_agent: String,
    pub expires_in: u64,
    /// Something to say about the last try (the number was not two digits).
    pub note: Option<Say>,
}

/// What the host tells the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Msg {
    /// What is set up (nothing yet: `None`). The app goes to its start page.
    Home(Option<Info>),
    /// A link asks to add this phone to an account on this server.
    Enrol { server: String },
    /// A sign-in waits for an answer.
    Ask(Look),
    /// The authenticator's codes, now (sent again every second while they are shown).
    Codes(Vec<CodeRow>),
    /// The next second of the same codes: only the codes change, and only while they are on the screen.
    Tick(Vec<CodeRow>),
    /// A link brings an account to add.
    Account { issuer: String, name: String },
    /// The host is working (a fingerprint is asked for, the server is answering).
    Working,
    /// It went through: what happened.
    Done(Say),
    /// It did not: why.
    Failed(Say),
}

#[derive(Clone)]
enum Screen {
    Home(Option<Info>),
    Enrol(String),
    Ask(Look),
    Codes(Vec<Listed>),
    ByHand,
    Account(String, String),
    Working,
    Done(Say),
    Failed(Say),
}

/// The app and the functions that feed it.
pub struct Signet {
    pub view: View,
    /// Hand every message from the host to this.
    pub deliver: Rc<dyn Fn(Msg)>,
    /// The phone's Back button: leaves a request without answering it. False when there is nothing to leave.
    pub back: Rc<dyn Fn() -> bool>,
}

impl std::fmt::Debug for Signet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Signet").finish_non_exhaustive()
    }
}

type Inbox = Rc<RefCell<Option<Rc<dyn Fn(Msg)>>>>;
type Shown = Rc<RefCell<Option<Signal<Screen>>>>;

/// Builds the app. The views are built when they are mounted.
#[must_use]
pub fn signet(requests: Rc<dyn Fn(Request)>, start: Option<Info>, words: Words) -> Signet {
    let inbox: Inbox = Rc::default();
    let forward = Rc::clone(&inbox);
    let deliver: Rc<dyn Fn(Msg)> = Rc::new(move |m| {
        if let Some(f) = forward.borrow().clone() {
            f(m);
        }
    });
    let shown: Shown = Rc::default();
    let back_to = Rc::clone(&shown);
    let home = start.clone();
    let back_asks = Rc::clone(&requests);
    let back: Rc<dyn Fn() -> bool> = Rc::new(move || {
        let Some(screen) = back_to.borrow().clone() else {
            return false;
        };
        let leave = matches!(
            screen.get_untracked(),
            Screen::Enrol(_)
                | Screen::Ask(_)
                | Screen::Done(_)
                | Screen::Failed(_)
                | Screen::Codes(_)
                | Screen::ByHand
                | Screen::Account(..)
        );
        if matches!(screen.get_untracked(), Screen::Codes(_) | Screen::ByHand) {
            back_asks(Request::Lock);
        }
        if leave {
            // The host keeps what it was asked about until the next link: Back only closes the screen.
            screen.set(Screen::Home(home.clone()));
        }
        leave
    });
    let view = View::lazy(move || {
        let screen = create_signal(Screen::Home(start.clone()));
        *shown.borrow_mut() = Some(screen.clone());
        let ticks: Signal<Vec<CodeRow>> = create_signal(Vec::new());
        let sure: Signal<Option<String>> = create_signal(None);
        {
            let (screen, ticks, sure) = (screen.clone(), ticks.clone(), sure.clone());
            *inbox.borrow_mut() = Some(Rc::new(move |m: Msg| receive(&screen, &ticks, &sure, m)));
        }
        let number = Field::new("number", "");
        let fields = [
            Field::new("issuer", ""),
            Field::new("name", ""),
            Field::new("secret", ""),
        ];
        let extras = Extras {
            ticks,
            sure,
            fields,
            home: start,
        };
        div()
            .attr("id", "signet")
            .child(View::dynamic(move || {
                draw(&screen.get(), &requests, &number, &screen, &words, &extras)
            }))
            .into_view()
    });
    Signet {
        view,
        deliver,
        back,
    }
}

/// What the host said: the screen it asks for, or the next second of the codes.
fn receive(
    screen: &Signal<Screen>,
    ticks: &Signal<Vec<CodeRow>>,
    sure: &Signal<Option<String>>,
    m: Msg,
) {
    match m {
        Msg::Tick(rows) => {
            if matches!(screen.get_untracked(), Screen::Codes(_)) {
                ticks.set(rows);
            }
        }
        Msg::Codes(rows) => {
            let listed: Vec<Listed> = rows
                .iter()
                .map(|r| Listed {
                    id: r.id.clone(),
                    issuer: r.issuer.clone(),
                    name: r.name.clone(),
                })
                .collect();
            ticks.set(rows);
            // The list is drawn again only when the accounts changed, not for every new second.
            let same = matches!(screen.get_untracked(), Screen::Codes(now) if now == listed);
            if !same {
                sure.set(None);
                screen.set(Screen::Codes(listed));
            }
        }
        Msg::Account { issuer, name } => screen.set(Screen::Account(issuer, name)),
        Msg::Home(info) => screen.set(Screen::Home(info)),
        Msg::Enrol { server } => screen.set(Screen::Enrol(server)),
        Msg::Ask(look) => screen.set(Screen::Ask(look)),
        Msg::Working => screen.set(Screen::Working),
        Msg::Done(text) => screen.set(Screen::Done(text)),
        Msg::Failed(text) => screen.set(Screen::Failed(text)),
    }
}

/// What the authenticator screens share.
struct Extras {
    ticks: Signal<Vec<CodeRow>>,
    sure: Signal<Option<String>>,
    fields: [Field; 3],
    home: Option<Info>,
}

#[allow(
    clippy::too_many_lines,
    reason = "one match: a screen for each state, which share the helpers above it"
)]
fn draw(
    screen: &Screen,
    ask: &Rc<dyn Fn(Request)>,
    number: &Field,
    shown: &Signal<Screen>,
    words: &Words,
    extras: &Extras,
) -> View {
    let title = |key: &str| h1().class("ap-title").text(words.t(key));
    let line = |id: &str, text: String| p().attr("id", id.to_string()).class("ap-line").text(text);
    let codes_button = || {
        let open = Rc::clone(ask);
        div()
            .class("ap-more")
            .child(line("codes-hint", words.t("codes_hint")))
            .child(
                button()
                    .attr("type", "button")
                    .attr("id", "codes")
                    .text(words.t("codes_button"))
                    .on_click(move || open(Request::OpenCodes)),
            )
    };
    let leave_to_home = {
        let (shown, home) = (shown.clone(), extras.home.clone());
        let ask = Rc::clone(ask);
        move || {
            ask(Request::Lock);
            shown.set(Screen::Home(home.clone()));
        }
    };
    match screen {
        Screen::Codes(listed) => {
            let (shown, hand) = (shown.clone(), Rc::clone(ask));
            codes::codes(
                words,
                ask,
                listed,
                &extras.ticks,
                &extras.sure,
                Rc::new(move || {
                    let _ = &hand;
                    shown.set(Screen::ByHand);
                }),
            )
        }
        Screen::ByHand => {
            let (back, listed) = (shown.clone(), extras.ticks.get_untracked());
            let again = listed
                .iter()
                .map(|r| Listed {
                    id: r.id.clone(),
                    issuer: r.issuer.clone(),
                    name: r.name.clone(),
                })
                .collect();
            codes::by_hand(
                words,
                ask,
                &extras.fields,
                Rc::new(move || back.set(Screen::Codes(Clone::clone(&again)))),
            )
        }
        Screen::Account(issuer, name) => {
            codes::agree(words, ask, issuer, name, Rc::new(leave_to_home))
        }
        Screen::Home(None) => div()
            .child(title("title_home"))
            .child(
                div()
                    .class("ap-card")
                    .attr("id", "empty")
                    .child(p().class("ap-strong").text(words.t("empty")))
                    .child(line("how", words.t("empty_how"))),
            )
            .child(codes_button())
            .into_view(),
        Screen::Home(Some(info)) => {
            let ask = Rc::clone(ask);
            div()
                .child(title("title_home"))
                .child(
                    div()
                        .class("ap-card")
                        .attr("id", "ready")
                        .child(p().class("ap-strong").text(words.with(
                            "ready",
                            &[
                                ("user", info.username.as_str()),
                                ("server", info.server.as_str()),
                            ],
                        )))
                        .child(line(
                            "name",
                            words.with("ready_name", &[("name", info.name.as_str())]),
                        ))
                        .child(line("how", words.t("ready_how"))),
                )
                .child(codes_button())
                .child(
                    button()
                        .attr("type", "button")
                        .attr("id", "forget")
                        .text(words.t("forget"))
                        .on_click(move || ask(Request::Forget)),
                )
                .into_view()
        }
        Screen::Enrol(server) => {
            let (yes, no) = (Rc::clone(ask), shown.clone());
            div()
                .child(title("enrol_title"))
                .child(
                    div()
                        .class("ap-card")
                        .child(
                            p().attr("id", "server")
                                .class("ap-strong")
                                .text(server.clone()),
                        )
                        .child(line("why", words.t("enrol_why"))),
                )
                .child(
                    div()
                        .class("ap-actions")
                        .child(
                            button()
                                .attr("type", "button")
                                .attr("id", "cancel")
                                .text(words.t("cancel"))
                                .on_click(move || no.set(Screen::Home(None))),
                        )
                        .child(
                            button()
                                .attr("type", "button")
                                .attr("id", "confirm")
                                .class("primary")
                                .text(words.t("add"))
                                .on_click(move || yes(Request::ConfirmEnrol)),
                        ),
                )
                .into_view()
        }
        Screen::Ask(look) => {
            number.set("");
            let (yes, no, field) = (Rc::clone(ask), Rc::clone(ask), number.clone());
            div()
                .child(title("ask_title"))
                .child(
                    div()
                        .class("ap-card")
                        .child(p().attr("id", "who").class("ap-strong").text(words.with(
                            "ready",
                            &[
                                ("user", look.username.as_str()),
                                ("server", look.server.as_str()),
                            ],
                        )))
                        // What the server could not see is not shown as an empty or "unknown" line.
                        .child(
                            (!look.ip.is_empty() && look.ip != "unknown").then(|| {
                                line("ip", words.with("ask_ip", &[("ip", look.ip.as_str())]))
                            }),
                        )
                        .child((!look.user_agent.trim().is_empty()).then(|| {
                            line(
                                "agent",
                                words.with("ask_agent", &[("agent", look.user_agent.as_str())]),
                            )
                        }))
                        .child(line("warning", words.t("ask_warning"))),
                )
                .child(look.note.as_ref().map(|note| {
                    p().attr("id", "note")
                        .class("ap-error")
                        .attr("role", "alert")
                        .text(words.say(note))
                }))
                .child(line("prompt", words.t("ask_prompt")))
                .child(
                    field
                        .input()
                        .class("ap-number")
                        .attr("id", "number")
                        .attr("inputmode", "numeric")
                        .attr("maxlength", "2")
                        .attr("autocomplete", "off"),
                )
                .child(
                    div()
                        .class("ap-actions")
                        .child(
                            button()
                                .attr("type", "button")
                                .attr("id", "deny")
                                .text(words.t("deny"))
                                .on_click(move || {
                                    no(Request::Answer {
                                        approve: false,
                                        number: String::new(),
                                    });
                                }),
                        )
                        .child(
                            button()
                                .attr("type", "button")
                                .attr("id", "approve")
                                .class("primary")
                                .text(words.t("approve"))
                                .on_click({
                                    let field = number.clone();
                                    move || {
                                        let typed = field.value_untracked();
                                        yes(Request::Answer {
                                            approve: true,
                                            number: typed.trim().to_string(),
                                        });
                                    }
                                }),
                        ),
                )
                .into_view()
        }
        Screen::Working => div()
            .child(title("working_title"))
            .child(
                p().attr("id", "working")
                    .class("ap-line")
                    .text(words.t("working")),
            )
            .into_view(),
        Screen::Done(text) => div()
            .child(title("done_title"))
            .child(
                p().attr("id", "done")
                    .class("ap-ok")
                    .attr("role", "status")
                    .text(words.say(text)),
            )
            .into_view(),
        Screen::Failed(text) => div()
            .child(title("failed_title"))
            .child(
                p().attr("id", "failed")
                    .class("ap-error")
                    .attr("role", "alert")
                    .text(words.say(text)),
            )
            .into_view(),
    }
}
