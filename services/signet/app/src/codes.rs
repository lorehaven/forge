//! The authenticator screens: the codes, adding an account by hand, and agreeing to an account a link brought.
//!
//! The codes are not part of the screen's structure: the screen lists the accounts, and each code and its countdown
//! read the `ticks` signal themselves, so a new second changes two lines of text and rebuilds nothing else.

use std::rc::Rc;

use quench_ui::form::Field;
use quench_ui::prelude::*;

use crate::i18n::Words;
use crate::live::{CodeRow, Request};

/// What the person sees listed, apart from the codes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    pub issuer: String,
    pub name: String,
}

/// `123456` as `123 456`; `12345678` as `1234 5678`.
#[must_use]
pub fn spaced(code: &str) -> String {
    let half = code.len().div_ceil(2);
    if code.len() < 6 || !code.is_ascii() {
        return code.to_string();
    }
    format!("{} {}", &code[..half], &code[half..])
}

fn title(words: &Words, key: &str) -> Element {
    h1().class("ap-title").text(words.t(key))
}

fn line(id: &str, text: String) -> Element {
    p().attr("id", id.to_string()).class("ap-line").text(text)
}

/// The codes of every account, with a countdown, and the ways to add, remove and lock.
pub fn codes(
    words: &Words,
    ask: &Rc<dyn Fn(Request)>,
    listed: &[Listed],
    ticks: &Signal<Vec<CodeRow>>,
    sure: &Signal<Option<String>>,
    add_by_hand: Rc<dyn Fn()>,
) -> View {
    let lock = Rc::clone(ask);
    let rows = div()
        .attr("id", "accounts")
        .children(listed.iter().map(|account| {
            let id = account.id.clone();
            let (for_code, for_left, for_remove) = (id.clone(), id.clone(), id.clone());
            let (ticks_code, ticks_left) = (ticks.clone(), ticks.clone());
            let (words_left, words_button) = (words.clone(), words.clone());
            let (sure, ask) = (sure.clone(), Rc::clone(ask));
            let sure_label = sure.clone();
            div()
                .class("ap-card")
                .attr("id", format!("account-{id}"))
                .child(p().class("ap-strong").text(account.issuer.clone()))
                .child(p().class("ap-line").text(account.name.clone()))
                .child(View::dynamic(move || {
                    let code = ticks_code
                        .get()
                        .into_iter()
                        .find(|r| r.id == for_code)
                        .map(|r| spaced(&r.code))
                        .unwrap_or_default();
                    p().class("ap-code")
                        .attr("id", format!("code-{for_code}"))
                        .text(code)
                        .into_view()
                }))
                .child(View::dynamic(move || {
                    let left = ticks_left
                        .get()
                        .into_iter()
                        .find(|r| r.id == for_left)
                        .map_or(0, |r| r.left);
                    p().class("ap-line")
                        .attr("id", format!("left-{for_left}"))
                        .text(words_left.with("seconds", &[("n", &left.to_string())]))
                        .into_view()
                }))
                .child(
                    button()
                        .attr("type", "button")
                        .attr("id", format!("remove-{id}"))
                        .child(View::dynamic(move || {
                            let key = if sure_label.get().as_deref() == Some(for_remove.as_str()) {
                                "remove_sure"
                            } else {
                                "remove"
                            };
                            span().text(words_button.t(key)).into_view()
                        }))
                        .on_click(move || {
                            if sure.get_untracked().as_deref() == Some(id.as_str()) {
                                sure.set(None);
                                ask(Request::RemoveAccount(id.clone()));
                            } else {
                                sure.set(Some(id.clone()));
                            }
                        }),
                )
                .into_view()
        }));
    div()
        .child(title(words, "title_codes"))
        .child((listed.is_empty()).then(|| line("empty-codes", words.t("codes_empty"))))
        .child(rows)
        .child(line("codes-warning", words.t("codes_warning")))
        .child(line("codes-lock", words.t("codes_auto_lock")))
        .child(
            div()
                .class("ap-actions")
                .child(
                    button()
                        .attr("type", "button")
                        .attr("id", "lock")
                        .text(words.t("lock"))
                        .on_click(move || lock(Request::Lock)),
                )
                .child(
                    button()
                        .attr("type", "button")
                        .attr("id", "by-hand")
                        .class("primary")
                        .text(words.t("add_by_hand"))
                        .on_click(move || add_by_hand()),
                ),
        )
        .into_view()
}

/// The three things a service shows next to its QR code, typed in.
pub fn by_hand(
    words: &Words,
    ask: &Rc<dyn Fn(Request)>,
    fields: &[Field; 3],
    leave: Rc<dyn Fn()>,
) -> View {
    let add = Rc::clone(ask);
    let [issuer, name, secret] = fields.clone();
    for field in fields {
        field.set("");
    }
    let input = |field: &Field, id: &str, key: &str| {
        div().class("ap-form").child(
            field
                .input()
                .class("ap-text")
                .attr("id", id.to_string())
                .attr("placeholder", words.t(key))
                .attr("aria-label", words.t(key))
                .attr("autocomplete", "off")
                .attr("autocapitalize", "none")
                .attr("spellcheck", "false"),
        )
    };
    div()
        .child(title(words, "add_title"))
        .child(input(&issuer, "issuer", "field_issuer"))
        .child(input(&name, "name", "field_name"))
        .child(input(&secret, "secret", "field_secret"))
        .child(
            div()
                .class("ap-actions")
                .child(
                    button()
                        .attr("type", "button")
                        .attr("id", "cancel")
                        .text(words.t("cancel"))
                        .on_click(move || leave()),
                )
                .child(
                    button()
                        .attr("type", "button")
                        .attr("id", "add-account")
                        .class("primary")
                        .text(words.t("account_add"))
                        .on_click({
                            let fields = [issuer.clone(), name.clone(), secret.clone()];
                            move || {
                                add(Request::AddAccount {
                                    issuer: fields[0].value_untracked().trim().to_string(),
                                    name: fields[1].value_untracked().trim().to_string(),
                                    secret: fields[2].value_untracked().trim().to_string(),
                                });
                            }
                        }),
                ),
        )
        .into_view()
}

/// An account a link brought: the person agrees, or not.
pub fn agree(
    words: &Words,
    ask: &Rc<dyn Fn(Request)>,
    issuer: &str,
    name: &str,
    leave: Rc<dyn Fn()>,
) -> View {
    let yes = Rc::clone(ask);
    div()
        .child(title(words, "account_title"))
        .child(
            div()
                .class("ap-card")
                .child(
                    p().attr("id", "issuer")
                        .class("ap-strong")
                        .text(issuer.to_string()),
                )
                .child(
                    p().attr("id", "name")
                        .class("ap-line")
                        .text(name.to_string()),
                )
                .child(line("why", words.t("account_why"))),
        )
        .child(
            div()
                .class("ap-actions")
                .child(
                    button()
                        .attr("type", "button")
                        .attr("id", "cancel")
                        .text(words.t("cancel"))
                        .on_click(move || leave()),
                )
                .child(
                    button()
                        .attr("type", "button")
                        .attr("id", "confirm")
                        .class("primary")
                        .text(words.t("account_add"))
                        .on_click(move || yes(Request::ConfirmAccount)),
                ),
        )
        .into_view()
}
