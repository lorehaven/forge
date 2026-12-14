//! The sign-in: the form every forge app shows (`forge-signin`), on the whole screen. The password goes to the host once
//! and is not kept.

use std::rc::Rc;

use quench_ui::prelude::*;

/// What the form hands over: the server, the user name, the password and the authenticator's code (empty for none).
pub type Submit = Rc<dyn Fn(String, String, String, String)>;

/// The form. `error` says why the last try failed; `busy` is true while one is being made.
#[must_use]
pub fn form(server: &str, error: Signal<String>, busy: &Signal<bool>, submit: Submit) -> View {
    div()
        .attr("id", "signin")
        .class("sb-signin")
        .child(forge_signin::form(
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
        ))
        .into_view()
}
