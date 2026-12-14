//! The sign-in form every forge app shows: a title, a card with the server (where the app has to ask for it), the
//! user name, the password and (for those who use one) the authenticator's code, the reason the last try failed, and the button. The password goes to the app once and
//! is not kept here.

use std::fmt::Write as _;
use std::rc::Rc;

use quench_ui::form::{Field, Form, rules};
use quench_ui::kit::text_field;
use quench_ui::prelude::*;

/// The stylesheet of the form. An app adds it to its own with
/// `concat!(include_str!("style.css"), include_str!("<path to>/libs/forge-signin/src/signin.css"))`, or to the
/// renderer with `add_stylesheet`.
pub const STYLE: &str = include_str!("signin.css");

/// What the person typed, cleaned.
///
/// The server has no spaces or trailing slash (empty where the app does not ask), the user name has none of the space
/// a keyboard adds after a suggestion, and the password is as it was typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credentials {
    pub server: String,
    pub username: String,
    pub password: String,
    /// The authenticator's code, for an account that has a second factor; empty otherwise.
    pub code: String,
}

/// What the form is for.
#[derive(Debug, Clone, Copy)]
pub struct SignIn<'a> {
    /// The app's name: the title says `Sign in to <app>`.
    pub app: &'a str,
    /// The server offered until another is typed.
    pub server: &'a str,
    /// Whether the person types the server. A page is always on its own server, so it has nothing to ask.
    pub ask_server: bool,
}

/// The form.
///
/// `busy` is true while a try is being made (the form sets it when it hands the credentials over, and the app clears
/// it when the answer comes); `error` says why the last try failed; `submit` gets the credentials.
#[must_use]
pub fn form(
    options: SignIn<'_>,
    busy: Signal<bool>,
    error: Signal<String>,
    submit: Rc<dyn Fn(Credentials)>,
) -> View {
    let server = Field::new("server", options.server);
    // A page is always on its own server, so there is nothing to ask and nothing to check.
    let server = if options.ask_server {
        server.rule(rules::check(
            |v| {
                let v = v.trim();
                v.starts_with("https://") || v.starts_with("http://")
            },
            "The address starts with https://",
        ))
    } else {
        server
    };
    let user = Field::new("username", "").rule(rules::required("Enter your user name"));
    let password = Field::new("password", "").rule(rules::required("Enter your password"));
    let code = Field::new("code", "");
    let form = Form::new()
        .field(&server)
        .field(&user)
        .field(&password)
        .field(&code);
    let (server_in, user_in, password_in) = (server.clone(), user.clone(), password.clone());
    let code_in = code.clone();
    let (working, shown_busy) = (busy.clone(), busy);
    let ask_server = options.ask_server;
    div()
        .attr("id", "login")
        .class("fsi-login")
        .child(
            h2().class("fsi-title")
                .text(format!("Sign in to {}", options.app)),
        )
        .child(
            form.element(move |_| {
                if working.get_untracked() {
                    return;
                }
                working.set(true);
                submit(Credentials {
                    server: if ask_server {
                        server_in.value().trim().trim_end_matches('/').to_string()
                    } else {
                        String::new()
                    },
                    username: user_in.value().trim().to_string(),
                    password: password_in.value(),
                    code: code_in.value().trim().to_string(),
                });
            })
            .attr("id", "login-form")
            .class("fsi-form")
            .child(ask_server.then(|| text_field("Server URL", &server, "url", None)))
            .child(username_field("Username", &user))
            .child(password_field("Password", &password))
            .child(code_field("Authenticator code (if you use one)", &code))
            .child(
                p().attr("id", "login-error")
                    .class("fsi-error")
                    .text_fn(move || error.get()),
            )
            .child(form.error_view())
            .child(
                button()
                    .attr("type", "submit")
                    .attr("id", "sign-in")
                    .class("fsi-submit")
                    .attr_fn("aria-busy", move || shown_busy.get().to_string())
                    .text("Sign in"),
            ),
        )
        .into_view()
}

/// An eye (or one struck through) as an image: the strokes are mid-grey, so they read on the dark and the light card.
fn eye(struck: bool) -> Element {
    let slash = if struck { "M4 4l16 16" } else { "" };
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='#98a2b3' stroke-width='2' \
         stroke-linecap='round' stroke-linejoin='round'><path d='M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM9 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0{slash}'/></svg>"
    );
    let mut url = String::from("data:image/svg+xml,");
    for b in svg.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/:".contains(&b) {
            url.push(char::from(b));
        } else {
            let _ = write!(url, "%{b:02X}");
        }
    }
    img()
        .attr("src", url)
        .attr("alt", "")
        .attr("aria-hidden", "true")
}

/// A password field with an eye beside it: what is typed stays hidden until the eye is pressed.
fn password_field(text: &str, field: &Field) -> Element {
    let shown = create_signal(false);
    let (kind, flip, icon_when) = (shown.clone(), shown.clone(), shown);
    let control = field
        .input()
        .class("q-textfield-input fsi-password-input")
        .attr("autocomplete", "current-password")
        .attr_fn("type", move || {
            if kind.get() { "text" } else { "password" }.to_string()
        });
    let eye_button = button()
        .attr("type", "button")
        .attr("id", "show-password")
        .attr("aria-label", "Show password")
        .class("fsi-eye")
        .child(View::dynamic(move || eye(icon_when.get()).into_view()))
        .on_click(move || flip.set(!flip.get()));
    div()
        .class("q-textfield")
        .child(
            label()
                .attr("for", field.name())
                .class("q-textfield-label")
                .text(text),
        )
        .child(div().class("fsi-password").child(control).child(eye_button))
        .child(field.error_view().class("q-textfield-error"))
}

/// The second factor: digits, offered by the keyboard or password manager that knows it is a one-time code.
fn code_field(text: &str, field: &Field) -> Element {
    div()
        .class("q-textfield")
        .child(
            label()
                .attr("for", field.name())
                .class("q-textfield-label")
                .text(text),
        )
        .child(
            field
                .input()
                .attr("type", "text")
                .attr("inputmode", "numeric")
                .attr("autocomplete", "one-time-code")
                .class("q-textfield-input"),
        )
        .child(field.error_view().class("q-textfield-error"))
}

/// The user name: a text field that says it is one, so a password manager offers (and fills) the account.
fn username_field(text: &str, field: &Field) -> Element {
    div()
        .class("q-textfield")
        .child(
            label()
                .attr("for", field.name())
                .class("q-textfield-label")
                .text(text),
        )
        .child(
            field
                .input()
                .attr("type", "text")
                .attr("autocomplete", "username")
                .attr("autocapitalize", "none")
                .class("q-textfield-input"),
        )
        .child(field.error_view().class("q-textfield-error"))
}
