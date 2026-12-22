//! The sign-in: the form every forge app shows (`forge-signin`), on the whole screen. The password goes to the host once
//! and is not kept.
//!
//! The phone is another way in: a button that asks Gatehouse for a number to type on the Signet app.

use std::rc::Rc;

use quench_ui::prelude::*;

/// What the form hands over: the server, the user name, the password and the authenticator's code (empty for none).
pub type Submit = Rc<dyn Fn(String, String, String, String)>;

/// The form. `error` says why the last try failed; `busy` is true while one is being made.
#[must_use]
pub fn form(server: &str, error: Signal<String>, busy: &Signal<bool>, submit: Submit) -> View {
    form_with_phone(server, error, busy, submit, None)
}

/// [`form`] with, when `phone` is given, the button that signs in with the phone (and the number it waits on).
#[must_use]
pub fn form_with_phone(
    server: &str,
    error: Signal<String>,
    busy: &Signal<bool>,
    submit: Submit,
    phone: Option<forge_signin::Phone>,
) -> View {
    div()
        .attr("id", "signin")
        .class("sb-signin")
        .child(forge_signin::form_with_phone(
            forge_signin::SignIn {
                app: "Songbook",
                server,
                ask_server: true,
            },
            busy.clone(),
            error,
            Rc::new(move |c: forge_signin::Credentials| {
                submit(c.server, c.username, c.password, c.code);
            }),
            phone,
        ))
        .into_view()
}
