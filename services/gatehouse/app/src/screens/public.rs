//! The screens that need no session: sign-in, registration, the password reset, and what the links in emails open. Each form
//! is posted by the browser to the service's route of the same name; what comes back is a redirect to the next page with a
//! notice in its query.

use std::cell::Cell;
use std::rc::Rc;

use gatehouse_core::{PhoneCollect, notice};
use quench_ui::prelude::*;
use quench_ui::router::RouteContext;

use super::{Env, hidden, hint, input_row, post_form, query, submit, waiting};
use crate::live::{Request, State};

/// The centred panel every one of these screens sits in.
fn card(env: &Env, title_key: &str, body: Element) -> View {
    div()
        .class("gh-auth")
        .child(
            div()
                .class("gh-panel gh-narrow")
                .child(div().class("gh-panel-title").text(env.t.t(title_key)))
                .child(div().class("gh-meta").child(body)),
        )
        .into_view()
}

fn plain_link(env: &Env, rest: &str, key: &str, id: &str) -> Element {
    a().class("gh-hint")
        .attr("id", id.to_string())
        .attr("href", env.path(rest))
        .text(env.t.t(key))
}

/// The same-origin address the person was heading for, which the sign-in carries through (the service checks it again).
fn redirect_field(form: Element, target: Option<&str>) -> Element {
    match target.filter(|t| !t.is_empty()) {
        Some(target) => form.child(hidden("redirect", target)),
        None => form,
    }
}

pub fn login(env: &Env, _state: &State, ctx: &RouteContext) -> View {
    let q = query(ctx);
    let mut form = post_form(env.path("/login"))
        .attr("id", "login-form")
        .child(input_row(
            env,
            "username",
            "ui_login_username",
            "text",
            "username",
        ))
        .child(input_row(
            env,
            "password",
            "ui_login_password",
            "password",
            "current-password",
        ))
        .child(submit(env, "ui_login_submit"));
    form = redirect_field(form, q.get("redirect"));
    form = form.child(notice::login(&q).map(|n| super::notice(env, &n)));
    if notice::login_offers_resend(&q) {
        form = form.child(plain_link(
            env,
            "/resend-verification",
            "ui_login_resend_link",
            "resend-link",
        ));
    }
    form = form
        .child(plain_link(
            env,
            "/forgot-password",
            "ui_login_forgot_password",
            "forgot-link",
        ))
        .child(plain_link(
            env,
            "/register",
            "ui_login_register",
            "register-link",
        ))
        .child(phone_link(env, q.get("redirect")));
    card(env, "ui_login_sign_in", form)
}

/// The way to the phone sign-in, carrying on the address the person was heading for.
fn phone_link(env: &Env, target: Option<&str>) -> Element {
    let mut href = env.path("/login/phone");
    if let Some(target) = target.filter(|t| !t.is_empty()) {
        href = format!("{href}?redirect={}", gatehouse_core::segment(target));
    }
    a().class("gh-hint")
        .attr("id", "phone-link")
        .attr("href", href)
        .text(env.t.t("ui_login_phone"))
}

/// Whether `link` is one the phone app opens (the shapes `phone-signin-wire` writes, with nothing else in them): anything else is
/// never put in a link.
fn opens_the_phone_app(link: &str) -> bool {
    (link.starts_with("forge-phone://signin?") || link.starts_with("forge-phone://enrol?"))
        && link.len() <= 512
        && link.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'-' | b'.' | b'_' | b'~' | b'%' | b'=' | b'&' | b'?' | b':' | b'/'
                )
        })
}

/// What the QR code of a phone sign-in (or of adding a phone) opens: a button that opens the link in the phone app. Camera apps open
/// a web address on any phone, but many will not open a link of another scheme.
pub fn phone_open(env: &Env, _state: &State, ctx: &RouteContext) -> View {
    let link = query(ctx).get("l").map(str::to_string).unwrap_or_default();
    let body = if opens_the_phone_app(&link) {
        div().child(hint(env, "ui_phone_open_hint")).child(
            a().attr("id", "phone-open")
                .class("gh-btn gh-primary")
                .attr("href", link)
                .text(env.t.t("ui_phone_open_button")),
        )
    } else {
        div().child(
            p().attr("id", "phone-open-invalid")
                .class("fui-notice fui-notice-error gh-notice")
                .attr("role", "alert")
                .text(env.t.t("ui_phone_open_invalid")),
        )
    };
    card(env, "ui_phone_open_title", body)
}

/// How often the screen asks whether the phone has answered.
const PHONE_POLL_MS: u32 = 2000;

/// Signing in with a phone: the screen shows a code to scan and a number to type on the phone, and asks now and then whether
/// the phone has answered. The number is shown on this screen alone; the secret it collects with never is.
pub fn login_phone(env: &Env, state: &State, ctx: &RouteContext) -> View {
    let target = query(ctx).get("redirect").map(str::to_string);
    state.phone.set(None);
    state.phone_stage.set("waiting".into());
    (env.ask)(Request::PhoneStart);

    // Ask again every so often until the screen is gone; only while a request is open and unanswered.
    let alive = Rc::new(Cell::new(true));
    {
        let gone = Rc::clone(&alive);
        on_cleanup(move || gone.set(false));
        let (ask, phone, status) = (
            Rc::clone(&env.ask),
            state.phone.clone(),
            state.phone_stage.clone(),
        );
        tick(PHONE_POLL_MS, alive, move || {
            let open = matches!(status.get_untracked().as_str(), "waiting" | "busy");
            if let (true, Some(challenge)) = (open, phone.get_untracked()) {
                ask(Request::PhoneCollect(PhoneCollect {
                    id: challenge.id,
                    poll_secret: challenge.poll_secret,
                    redirect: target.clone(),
                }));
            }
        });
    }

    let (env, phone, status) = (env.clone(), state.phone.clone(), state.phone_stage.clone());
    View::dynamic(move || {
        let body = match (phone.get(), status.get().as_str()) {
            (None, _) => waiting(&env),
            (Some(_), "denied") => phone_ended(&env, "ui_phone_denied"),
            (Some(_), "gone") => phone_ended(&env, "ui_phone_expired"),
            (Some(challenge), s) => {
                let mut shown = div()
                    .attr("id", "phone-challenge")
                    .child(hint(&env, "ui_phone_instruction"));
                if !challenge.qr.is_empty() {
                    shown = shown.child(
                        div().class("gh-qr").child(
                            img()
                                .attr("id", "qr")
                                .attr("src", challenge.qr.clone())
                                .attr("alt", "QR code")
                                .attr("width", "200")
                                .attr("height", "200"),
                        ),
                    );
                }
                shown = shown
                    .child(p().class("gh-hint").text(env.t.t("ui_phone_number_label")))
                    .child(
                        p().attr("id", "phone-number")
                            .class("gh-number")
                            .text(challenge.number),
                    )
                    .child(
                        p().attr("id", "phone-waiting")
                            .class("gh-hint")
                            .attr("role", "status")
                            .text(env.t.t(if s == "busy" {
                                "ui_phone_busy"
                            } else {
                                "ui_phone_waiting"
                            })),
                    );
                shown.into_view()
            }
        };
        let back = plain_link(&env, "/login", "ui_phone_back", "back-link");
        card(&env, "ui_phone_title", div().child(body).child(back))
    })
}

/// A request that came to nothing, and the way to ask again.
fn phone_ended(env: &Env, key: &str) -> View {
    let ask = Rc::clone(&env.ask);
    div()
        .child(
            p().attr("id", "phone-ended")
                .class("fui-notice fui-notice-error gh-notice")
                .attr("role", "alert")
                .text(env.t.t(key)),
        )
        .child(
            button()
                .attr("type", "button")
                .attr("id", "phone-retry")
                .class("gh-btn gh-primary")
                .on_click(move || ask(Request::PhoneStart))
                .text(env.t.t("ui_phone_retry")),
        )
        .into_view()
}

/// Calls `f` every `every_ms` until `alive` is cleared.
fn tick(every_ms: u32, alive: Rc<Cell<bool>>, f: impl Fn() + 'static) {
    fn next(every_ms: u32, alive: Rc<Cell<bool>>, f: Rc<dyn Fn()>) {
        let _ = quench_ui::platform::after(every_ms, move || {
            if alive.get() {
                f();
                next(every_ms, alive, f);
            }
        });
    }
    next(every_ms, alive, Rc::new(f));
}

pub fn login_mfa(env: &Env, _state: &State, ctx: &RouteContext) -> View {
    let q = query(ctx);
    let form = post_form(env.path("/login/mfa"))
        .attr("id", "mfa-form")
        .child(hidden("pending", q.get("pending").unwrap_or_default()))
        .child(
            input_row(env, "code", "ui_login_mfa_code", "text", "one-time-code")
                .attr("inputmode", "numeric"),
        )
        .child(hint(env, "ui_login_mfa_hint"))
        .child(submit(env, "ui_login_mfa_submit"));
    let form = redirect_field(form, q.get("redirect"));
    let form = form.child(notice::login_mfa(&q).map(|n| super::notice(env, &n)));
    card(env, "ui_login_mfa_title", form)
}

pub fn register(env: &Env, _state: &State, ctx: &RouteContext) -> View {
    let q = query(ctx);
    let form = post_form(env.path("/register"))
        .attr("id", "register-form")
        .child(input_row(
            env,
            "username",
            "ui_login_username",
            "text",
            "username",
        ))
        .child(input_row(
            env,
            "email",
            "ui_register_email",
            "email",
            "email",
        ))
        .child(input_row(
            env,
            "password",
            "ui_login_password",
            "password",
            "new-password",
        ))
        .child(submit(env, "ui_register_submit"))
        .child(notice::register(&q).map(|n| super::notice(env, &n)));
    div()
        .child(card(env, "ui_register_title", form))
        .child(div().class("gh-below").child(plain_link(
            env,
            "/login",
            "ui_register_have_account",
            "login-link",
        )))
        .into_view()
}

pub fn forgot_password(env: &Env, _state: &State, _ctx: &RouteContext) -> View {
    let form = post_form(env.path("/forgot-password"))
        .attr("id", "forgot-form")
        .child(input_row(
            env,
            "username",
            "ui_login_username",
            "text",
            "username",
        ))
        .child(hint(env, "ui_forgot_password_hint"))
        .child(submit(env, "ui_forgot_password_submit"));
    card(env, "ui_forgot_password_title", form)
}

pub fn reset_password(env: &Env, _state: &State, ctx: &RouteContext) -> View {
    let q = query(ctx);
    let form = post_form(env.path("/reset-password"))
        .attr("id", "reset-form")
        .child(hidden("token", q.get("token").unwrap_or_default()))
        .child(input_row(
            env,
            "password",
            "ui_reset_new_password",
            "password",
            "new-password",
        ))
        .child(submit(env, "ui_reset_submit"))
        .child(notice::password_page(&q).map(|n| super::notice(env, &n)));
    card(env, "ui_reset_title", form)
}

pub fn resend(env: &Env, _state: &State, _ctx: &RouteContext) -> View {
    let form = post_form(env.path("/resend-verification"))
        .attr("id", "resend-form")
        .child(input_row(
            env,
            "username",
            "ui_login_username",
            "text",
            "username",
        ))
        .child(hint(env, "ui_resend_hint"))
        .child(submit(env, "ui_resend_submit"));
    card(env, "ui_resend_title", form)
}

pub fn accept_invite(env: &Env, _state: &State, ctx: &RouteContext) -> View {
    let q = query(ctx);
    let form = post_form(env.path("/accept-invite"))
        .attr("id", "invite-form")
        .child(hidden("token", q.get("token").unwrap_or_default()))
        .child(input_row(
            env,
            "password",
            "ui_reset_new_password",
            "password",
            "new-password",
        ))
        .child(hint(env, "ui_invite_hint"))
        .child(submit(env, "ui_invite_submit"))
        .child(notice::password_page(&q).map(|n| super::notice(env, &n)));
    card(env, "ui_invite_title", form)
}

/// The page the link for a new address opens: it shows the address, a button changes it.
pub fn confirm_email(env: &Env, state: &State, ctx: &RouteContext) -> View {
    let token = query(ctx).get("token").unwrap_or_default().to_string();
    state.confirm.set(None);
    state.invalid_link.set(false);
    (env.ask)(Request::ConfirmEmail(token.clone()));
    let (env, confirm, invalid) = (
        env.clone(),
        state.confirm.clone(),
        state.invalid_link.clone(),
    );
    View::dynamic(move || {
        if invalid.get() {
            return card(
                &env,
                "ui_confirm_email_title",
                div()
                    .child(
                        p().attr("id", "invalid-link")
                            .text(env.t.t("ui_login_confirm_email_invalid")),
                    )
                    .child(plain_link(
                        &env,
                        "/login",
                        "ui_register_have_account",
                        "login-link",
                    )),
            );
        }
        let Some(confirm) = confirm.get() else {
            return waiting(&env);
        };
        let form = post_form(env.path("/confirm-email"))
            .attr("id", "confirm-form")
            .child(hidden("token", &token))
            .child(hint(&env, "ui_confirm_email_hint"))
            .child(p().attr("id", "new-email").text(confirm.new_email))
            .child(submit(&env, "ui_confirm_email_submit"));
        card(&env, "ui_confirm_email_title", form)
    })
}

/// The link in a notification: opening it only asks; the button ends that kind of notification.
pub fn unsubscribe(env: &Env, state: &State, ctx: &RouteContext) -> View {
    let token = query(ctx).get("token").unwrap_or_default().to_string();
    state.unsubscribe.set(None);
    state.unsubscribed.set(false);
    state.invalid_link.set(false);
    (env.ask)(Request::UnsubscribeInfo(token.clone()));
    let (env, info, done, invalid) = (
        env.clone(),
        state.unsubscribe.clone(),
        state.unsubscribed.clone(),
        state.invalid_link.clone(),
    );
    View::dynamic(move || {
        let message = |id: &str, key: &str| {
            card(
                &env,
                "ui_unsubscribe_title",
                div().child(p().attr("id", id.to_string()).text(env.t.t(key))),
            )
        };
        if invalid.get() {
            return message("invalid-link", "ui_unsubscribe_invalid");
        }
        if done.get() {
            return message("done", "ui_unsubscribe_done");
        }
        let Some(info) = info.get() else {
            return waiting(&env);
        };
        let ask = std::rc::Rc::clone(&env.ask);
        let token = token.clone();
        card(
            &env,
            "ui_unsubscribe_title",
            div()
                .class("gh-form")
                .child(hint(&env, "ui_unsubscribe_hint"))
                .child(p().attr("id", "kind").text(env.t.t(&info.label_key)))
                .child(
                    button()
                        .attr("type", "button")
                        .attr("id", "unsubscribe")
                        .class("gh-btn gh-primary")
                        .on_click(move || ask(Request::Unsubscribe(token.clone())))
                        .text(env.t.t("ui_unsubscribe_submit")),
                ),
        )
    })
}
