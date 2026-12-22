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

/// Signing in with the Signet app instead of a password: the form offers a second button, and while the person
/// answers on the phone it shows the number to type there.
#[derive(Clone)]
pub struct Phone {
    /// The words of the button and the card, in the person's language ([`PhoneText::for_language`]).
    pub text: PhoneText,
    /// The link the phone app opens on (`forge-phone://signin?...`); the app sets it with the number. Empty: none.
    pub link: Signal<String>,
    /// Opens a link in the app that handles it, when the phone app is on this device. `None` on a computer: the card
    /// then has no *Open the phone app* button.
    pub open: Option<Rc<dyn Fn(String)>>,
    /// The two digits to type on the phone. The app sets it when Gatehouse has given one, and empties it when the
    /// sign-in ends (whatever way).
    pub number: Signal<String>,
    /// Asked for with the server typed (empty where the app does not ask for one).
    pub start: Rc<dyn Fn(String)>,
    /// The person gave up waiting.
    pub cancel: Rc<dyn Fn()>,
}

/// What the phone button and its card say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhoneText {
    pub button: &'static str,
    /// Above the number.
    pub waiting: &'static str,
    pub cancel: &'static str,
    pub open: &'static str,
}

impl PhoneText {
    /// The words in a language (`pl`, `pl-PL`, `de_DE.UTF-8`: the first part decides); English for any other.
    #[must_use]
    pub fn for_language(tag: &str) -> Self {
        let primary = tag
            .split(['-', '_', '.'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        match primary.as_str() {
            "pl" => Self {
                button: "Zaloguj się telefonem",
                waiting: "Otwórz aplikację Signet na telefonie, wybierz oczekujące logowanie i wpisz ten numer:",
                cancel: "Anuluj",
                open: "Otwórz aplikację w telefonie",
            },
            "de" => Self {
                button: "Mit dem Telefon anmelden",
                waiting: "Öffne die Signet-App auf dem Telefon, wähle die wartende Anmeldung und gib diese Zahl ein:",
                cancel: "Abbrechen",
                open: "Telefon-App öffnen",
            },
            "fr" => Self {
                button: "Se connecter avec le téléphone",
                waiting: "Ouvrez l'application Signet du téléphone, choisissez la connexion en attente et saisissez ce numéro :",
                cancel: "Annuler",
                open: "Ouvrir l'application du téléphone",
            },
            "es" => Self {
                button: "Iniciar sesión con el teléfono",
                waiting: "Abre la aplicación Signet del teléfono, elige el inicio de sesión pendiente y escribe este número:",
                cancel: "Cancelar",
                open: "Abrir la aplicación del teléfono",
            },
            _ => Self {
                button: "Sign in with your phone",
                waiting: "Open the Signet app, choose the sign-in waiting there and type this number:",
                cancel: "Cancel",
                open: "Open the phone app",
            },
        }
    }
}

/// The language the person has chosen for the phone or computer, as a tag (`pl-PL`): what a host that knows it put in
/// `QUENCH_LANGUAGE` (the Android host does), else `LANG`. `None` when neither says.
#[must_use]
pub fn system_language() -> Option<String> {
    ["QUENCH_LANGUAGE", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .map(|tag| tag.trim().to_string())
        .find(|tag| !tag.is_empty() && tag != "und" && tag != "C" && tag != "POSIX")
}

impl std::fmt::Debug for Phone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Phone").finish_non_exhaustive()
    }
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
    form_with_phone(options, busy, error, submit, None)
}

/// [`form`] with the phone as another way in (`None`: the password only).
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn form_with_phone(
    options: SignIn<'_>,
    busy: Signal<bool>,
    error: Signal<String>,
    submit: Rc<dyn Fn(Credentials)>,
    phone: Option<Phone>,
) -> View {
    let phone_error = error.clone();
    let phone_busy = busy.clone();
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
    let server_for_phone = server.clone();
    let phone_part = phone.map(|phone| {
        let (number, start, cancel) = (phone.number.clone(), phone.start, phone.cancel);
        let waiting = phone.number;
        let (text, link, open) = (phone.text, phone.link, phone.open);
        let button_busy = phone_busy.clone();
        let phone_button = button()
            .attr("type", "button")
            .attr("id", "sign-in-phone")
            .class("fsi-phone")
            .attr_fn("aria-busy", move || button_busy.get().to_string())
            .text(text.button)
            .on_click(move || {
                if phone_busy.get_untracked() {
                    return;
                }
                let typed = server_for_phone.value();
                let typed = typed.trim().trim_end_matches('/');
                if ask_server && !(typed.starts_with("https://") || typed.starts_with("http://")) {
                    phone_error.set("The address starts with https://".to_string());
                    return;
                }
                phone_error.set(String::new());
                phone_busy.set(true);
                start(if ask_server {
                    typed.to_string()
                } else {
                    String::new()
                });
            });
        let card = View::dynamic(move || {
            let shown = waiting.get();
            if shown.is_empty() {
                return View::Empty;
            }
            let cancel = Rc::clone(&cancel);
            // The phone app can be opened from here only where it is on this device and the app knows the link.
            let opener = open.clone().filter(|_| !link.get().is_empty()).map(|open| {
                let link = link.clone();
                button()
                    .attr("type", "button")
                    .attr("id", "phone-open")
                    .class("fsi-phone")
                    .text(text.open)
                    .on_click(move || open(link.get_untracked()))
            });
            div()
                .attr("id", "phone-waiting")
                .class("fsi-waiting")
                .child(p().text(text.waiting))
                .child(
                    span()
                        .attr("id", "phone-number")
                        .class("fsi-number")
                        .text(shown),
                )
                .child(opener)
                .child(
                    button()
                        .attr("type", "button")
                        .attr("id", "phone-cancel")
                        .class("fsi-phone")
                        .text(text.cancel)
                        .on_click(move || cancel()),
                )
                .into_view()
        });
        let _ = number;
        div().child(phone_button).child(card)
    });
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
            )
            .child(phone_part),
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
