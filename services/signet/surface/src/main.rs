//! The phone's program on Android, drawn by the native renderer with no `WebView`: the screens of `signet-app`, the key
//! sealed by the Kotlin side (`SignetPlugin`, which asks for the fingerprint or screen lock), and the calls to Gatehouse
//! made on worker threads.
//!
//! Standard output is the surface protocol's: log to standard error.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};

use phone_signin_wire::{ChallengeView, Decision, Enrolled, Link};
use quench_android_surface::{Bridge, Map, Value, run_with};
use quench_style::theme::Theme;
use quench_ui::event::prevent_default;
use quench_ui::mount;
use quench_ui::prelude::{Event, EventKind, Renderer};
use quench_ui_native::NativeRenderer;
use signet_app::i18n::{Say, Words};
use signet_app::live::{CodeRow, Info, Look, Msg, Request, signet};
use signet_core::otp::{Account, Vault};
use signet_core::{Device, Enrolment, Refusal, begin_enrolment};
use signet_surface::{Outcome, Store, fetch_view, refused, send_answer, send_enrolment};

/// What a worker thread brings back.
enum Net {
    View(Result<ChallengeView, Say>),
    Enrolled(Result<Enrolled, Say>),
    Answer(Outcome),
}

/// What the phone has been asked and not yet answered.
enum Pending {
    Nothing,
    /// A link asked to add this phone: the person has not agreed yet.
    Enrol(String),
    /// A sign-in whose look the person is deciding on.
    Sign {
        id: String,
        view: ChallengeView,
    },
}

struct State {
    store: Store,
    device: Option<Device>,
    pending: Pending,
    /// A new key that is being sealed or presented, until Gatehouse has taken it.
    staging: Option<Enrolment>,
    /// The words, in the language the phone is set to (also the system's prompt for the fingerprint).
    words: Words,
    /// The authenticator accounts, while they are open (they are sealed on the phone otherwise).
    vault: Option<Vault>,
    /// The codes are on the screen.
    codes_open: bool,
    /// The last time the person did something with the codes.
    touched: std::time::Instant,
    /// An account a link brought, until the person agrees.
    account: Option<Account>,
}

/// How long the codes stay open without the person touching anything.
const AUTO_LOCK: std::time::Duration = std::time::Duration::from_secs(120);

type Shared = Rc<RefCell<State>>;
/// The app\'s `deliver`, set once the app exists.
type Late = Rc<RefCell<Option<Rc<dyn Fn(Msg)>>>>;

fn object(pairs: &[(&str, Value)]) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(*key, value.clone());
    }
    Value::Object(map)
}

fn info(device: &Device) -> Info {
    Info {
        name: device.name.clone(),
        username: device.username.clone(),
        server: device.origin.clone(),
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn rows(vault: &Vault) -> Vec<CodeRow> {
    let now = unix_now();
    vault
        .accounts()
        .iter()
        .map(|a| CodeRow {
            id: a.id.clone(),
            issuer: a.issuer.clone(),
            name: a.name.clone(),
            code: a.code_at(now),
            left: a.remaining_at(now),
        })
        .collect()
}

/// Blocks screenshots and the recent-apps preview while secrets are on the screen.
fn secure(bridge: &Bridge, on: bool) {
    bridge.call(
        "signet",
        "secure",
        object(&[("on", Value::Bool(on))]),
        |_| {},
    );
}

/// Closes the codes: they are forgotten here and sealed again.
fn lock(state: &Shared, bridge: &Bridge) {
    let mut s = state.borrow_mut();
    s.vault = None;
    s.codes_open = false;
    drop(s);
    secure(bridge, false);
}

/// Runs `then` once the vault is open: at once when it is, else after the person has confirmed with the fingerprint or
/// screen lock. A phone with no vault yet starts an empty one.
fn with_vault(
    state: &Shared,
    deliver: &Rc<dyn Fn(Msg)>,
    bridge: &Bridge,
    then: impl FnOnce(Vault) + 'static,
) {
    state.borrow_mut().touched = std::time::Instant::now();
    let open = state.borrow().vault.clone();
    if let Some(vault) = open {
        then(vault);
        return;
    }
    let (sealed, words) = {
        let s = state.borrow();
        (s.store.load_vault(), s.words.clone())
    };
    let Some(sealed) = sealed else {
        state.borrow_mut().vault = Some(Vault::default());
        secure(bridge, true);
        then(Vault::default());
        return;
    };
    deliver(Msg::Working);
    let (state, deliver, bridge_again) = (Rc::clone(state), Rc::clone(deliver), bridge.clone());
    bridge.call(
        "signet",
        "vault_open",
        object(&[
            ("blob", Value::String(sealed)),
            ("title", Value::String(words.t("p_codes"))),
            ("subtitle", Value::String(words.t("p_confirm"))),
        ]),
        move |opened| {
            let text = match opened {
                Ok(v) => answer_text(&v, "text"),
                Err(e) => {
                    deliver(Msg::Failed(Say::with("m_not_confirmed", e.message)));
                    return;
                }
            };
            let Some(vault) = Vault::from_json(&text) else {
                deliver(Msg::Failed(Say::new("m_vault_unreadable")));
                return;
            };
            state.borrow_mut().vault = Some(vault.clone());
            state.borrow_mut().touched = std::time::Instant::now();
            secure(&bridge_again, true);
            then(vault);
        },
    );
}

/// Puts the codes on the screen.
fn show_codes(state: &Shared, deliver: &Rc<dyn Fn(Msg)>, vault: &Vault) {
    let mut s = state.borrow_mut();
    s.codes_open = true;
    s.touched = std::time::Instant::now();
    drop(s);
    deliver(Msg::Codes(rows(vault)));
}

/// Seals the changed vault (the person confirms again), keeps it, and shows the codes.
fn commit(state: &Shared, deliver: &Rc<dyn Fn(Msg)>, bridge: &Bridge, vault: Vault) {
    let words = state.borrow().words.clone();
    deliver(Msg::Working);
    let (state, deliver) = (Rc::clone(state), Rc::clone(deliver));
    bridge.call(
        "signet",
        "vault_seal",
        object(&[
            ("text", Value::String(vault.to_json())),
            ("title", Value::String(words.t("p_save"))),
            ("subtitle", Value::String(words.t("p_confirm"))),
        ]),
        move |sealed| match sealed {
            Ok(v) => {
                state.borrow().store.save_vault(&answer_text(&v, "sealed"));
                state.borrow_mut().vault = Some(vault.clone());
                show_codes(&state, &deliver, &vault);
            }
            Err(e) => {
                state.borrow_mut().codes_open = false;
                deliver(Msg::Failed(Say::with("m_key_failed", e.message)));
            }
        },
    );
}

/// A link that brings an account.
fn handle_account_link(state: &Shared, deliver: &Rc<dyn Fn(Msg)>, url: &str) {
    match Account::from_uri(url) {
        Ok(account) => {
            let (issuer, name) = (account.issuer.clone(), account.name.clone());
            state.borrow_mut().account = Some(account);
            deliver(Msg::Account { issuer, name });
        }
        Err(why) => deliver(Msg::Failed(Say::new(refused(why)))),
    }
}

fn answer_text(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn look_of(device: &Device, view: &ChallengeView, note: Option<Say>) -> Look {
    Look {
        server: device.origin.clone(),
        username: device.username.clone(),
        ip: view.ip.clone(),
        user_agent: view.user_agent.clone(),
        expires_in: view.expires_in,
        note,
    }
}

/// The framework's stylesheets, the dark and light themes, and the app's own.
fn add_styles(renderer: &NativeRenderer) {
    for (scheme, theme) in [("dark", Theme::DefaultDark), ("light", Theme::DefaultLight)] {
        let rules = Theme::theme(theme);
        renderer.add_stylesheet(
            &[
                "@media (prefers-color-scheme: ",
                scheme,
                ") {\n",
                &rules,
                "\n}",
            ]
            .concat(),
        );
    }
    for sheet in [
        quench_style::tokens::stylesheet(),
        quench_style::mobile::stylesheet(),
        quench_style::components::stylesheet(),
    ] {
        renderer.add_stylesheet(&sheet);
    }
    renderer.add_stylesheet(signet_app::STYLE);
}

/// What a link asks, once the screen can show it.
fn handle_link(state: &Shared, deliver: &Rc<dyn Fn(Msg)>, tx: &Sender<Net>, url: &str) {
    if url.len() >= 10 && url[..10].eq_ignore_ascii_case("otpauth://") {
        handle_account_link(state, deliver, url);
        return;
    }
    match Link::parse(url) {
        None => deliver(Msg::Failed(Say::new("m_unknown_code"))),
        Some(Link::Enrol { origin, .. }) => {
            state.borrow_mut().pending = Pending::Enrol(url.to_string());
            deliver(Msg::Enrol { server: origin });
        }
        Some(Link::SignIn { .. }) => {
            let device = state.borrow().device.clone();
            let Some(device) = device else {
                deliver(Msg::Failed(Say::new("m_not_set_up")));
                return;
            };
            let id = match device.accept_link(url) {
                Ok(id) => id,
                Err(Refusal::OtherServer) => {
                    deliver(Msg::Failed(Say::new("m_other_server")));
                    return;
                }
                Err(_) => {
                    deliver(Msg::Failed(Say::new("m_not_signin_code")));
                    return;
                }
            };
            deliver(Msg::Working);
            state.borrow_mut().pending = Pending::Sign {
                id: id.clone(),
                view: placeholder(),
            };
            let (tx, api) = (tx.clone(), device.api());
            std::thread::spawn(move || {
                let _ = tx.send(Net::View(fetch_view(&api, &id)));
            });
        }
    }
}

const fn placeholder() -> ChallengeView {
    ChallengeView {
        id: String::new(),
        nonce: String::new(),
        ip: String::new(),
        user_agent: String::new(),
        expires_in: 0,
    }
}

/// The person agreed to add this phone: make the key, have it sealed (this asks for the fingerprint), then present it.
fn confirm_enrol(state: &Shared, deliver: &Rc<dyn Fn(Msg)>, tx: &Sender<Net>, bridge: &Bridge) {
    let url = match std::mem::replace(&mut state.borrow_mut().pending, Pending::Nothing) {
        Pending::Enrol(url) => url,
        other => {
            state.borrow_mut().pending = other;
            return;
        }
    };
    let Ok(enrolment) = begin_enrolment(&url) else {
        deliver(Msg::Failed(Say::new("m_not_enrol_code")));
        return;
    };
    let seed = enrolment.seed.clone();
    let words = state.borrow().words.clone();
    state.borrow_mut().staging = Some(enrolment);
    deliver(Msg::Working);
    let (state, deliver, tx) = (Rc::clone(state), Rc::clone(deliver), tx.clone());
    bridge.call(
        "signet",
        "seal",
        object(&[
            ("seed", Value::String(seed)),
            ("title", Value::String(words.t("p_add"))),
            ("subtitle", Value::String(words.t("p_confirm"))),
        ]),
        move |answer| {
            let sealed = match answer {
                Ok(v) => answer_text(&v, "sealed"),
                Err(e) => {
                    state.borrow_mut().staging = None;
                    deliver(Msg::Failed(Say::with("m_key_failed", e.message)));
                    return;
                }
            };
            let Some(enrolment) = state.borrow_mut().staging.take() else {
                return;
            };
            let api = format!("{}{}", enrolment.origin, enrolment.prefix);
            let request = enrolment.request.clone();
            // Kept until Gatehouse has answered, with the sealed key.
            state.borrow_mut().staging = Some(enrolment);
            state.borrow_mut().pending = Pending::Sign {
                id: format!("sealed:{sealed}"),
                view: placeholder(),
            };
            std::thread::spawn(move || {
                let _ = tx.send(Net::Enrolled(send_enrolment(&api, &request)));
            });
        },
    );
}

/// The person decided: ask for the fingerprint to open the key, sign, and send.
fn answer(
    state: &Shared,
    deliver: &Rc<dyn Fn(Msg)>,
    tx: &Sender<Net>,
    bridge: &Bridge,
    approve: bool,
    number: &str,
) {
    let (device, id, view) = {
        let s = state.borrow();
        match (&s.device, &s.pending) {
            (Some(d), Pending::Sign { id, view }) => (d.clone(), id.clone(), view.clone()),
            _ => return,
        }
    };
    let decision = if approve {
        Decision::Approve
    } else {
        Decision::Deny
    };
    let words = state.borrow().words.clone();
    // The number is checked before the fingerprint is asked for, so a typo costs nothing.
    if approve && !(number.len() == 2 && number.bytes().all(|b| b.is_ascii_digit())) {
        deliver(Msg::Ask(look_of(
            &device,
            &view,
            Some(Say::new("m_two_digits")),
        )));
        return;
    }
    deliver(Msg::Working);
    let (deliver, tx, number) = (Rc::clone(deliver), tx.clone(), number.to_string());
    bridge.call(
        "signet",
        "open",
        object(&[
            ("blob", Value::String(device.sealed_seed.clone())),
            (
                "title",
                Value::String(words.t(if approve { "p_approve" } else { "p_deny" })),
            ),
            ("subtitle", Value::String(words.t("p_confirm"))),
        ]),
        move |opened| {
            let seed = match opened {
                Ok(v) => answer_text(&v, "seed"),
                Err(e) => {
                    deliver(Msg::Failed(Say::with("m_not_confirmed", e.message)));
                    return;
                }
            };
            match device.answer(&seed, &id, &view, decision, &number) {
                Ok(response) => {
                    let api = device.api();
                    std::thread::spawn(move || {
                        let _ = tx.send(Net::Answer(send_answer(&api, &response)));
                    });
                }
                Err(_) => deliver(Msg::Failed(Say::new("m_cannot_answer"))),
            }
        },
    );
}

/// What came back from a worker thread.
fn arrived(state: &Shared, deliver: &Rc<dyn Fn(Msg)>, net: Net) {
    match net {
        Net::View(Err(text)) | Net::Answer(Outcome::Failed(text)) => {
            state.borrow_mut().pending = Pending::Nothing;
            deliver(Msg::Failed(text));
        }
        Net::View(Ok(view)) => {
            let (device, id) = {
                let s = state.borrow();
                let id = match &s.pending {
                    Pending::Sign { id, .. } => id.clone(),
                    _ => return,
                };
                (s.device.clone(), id)
            };
            let Some(device) = device else { return };
            // What the server shows must be the sign-in the link named.
            if view.id != id {
                state.borrow_mut().pending = Pending::Nothing;
                deliver(Msg::Failed(Say::new("m_other_signin")));
                return;
            }
            deliver(Msg::Ask(look_of(&device, &view, None)));
            state.borrow_mut().pending = Pending::Sign { id, view };
        }
        Net::Answer(Outcome::Done(text)) => {
            state.borrow_mut().pending = Pending::Nothing;
            deliver(Msg::Done(text));
        }
        Net::Enrolled(Err(text)) => {
            let mut s = state.borrow_mut();
            s.staging = None;
            s.pending = Pending::Nothing;
            drop(s);
            deliver(Msg::Failed(text));
        }
        Net::Enrolled(Ok(done)) => {
            let (enrolment, sealed) = {
                let mut s = state.borrow_mut();
                let sealed = match std::mem::replace(&mut s.pending, Pending::Nothing) {
                    Pending::Sign { id, .. } => {
                        id.strip_prefix("sealed:").unwrap_or_default().to_string()
                    }
                    _ => String::new(),
                };
                (s.staging.take(), sealed)
            };
            let Some(enrolment) = enrolment else { return };
            match enrolment.finish(&done.device_id, &done.name, &done.username, &sealed) {
                Ok(device) => {
                    state.borrow().store.save(&device);
                    let shown = info(&device);
                    state.borrow_mut().device = Some(device);
                    deliver(Msg::Home(Some(shown)));
                    deliver(Msg::Done(Say::new("m_enrolled")));
                }
                Err(_) => deliver(Msg::Failed(Say::new("m_not_acceptable"))),
            }
        }
    }
}

/// What the screens ask the phone to do.
fn handle_request(
    state: &Shared,
    deliver: &Rc<dyn Fn(Msg)>,
    tx: &Sender<Net>,
    bridge: &Bridge,
    request: Request,
) {
    match request {
        Request::ConfirmEnrol => confirm_enrol(state, deliver, tx, bridge),
        Request::Answer { approve, number } => {
            answer(state, deliver, tx, bridge, approve, &number);
        }
        Request::OpenCodes => {
            let (state2, deliver2) = (Rc::clone(state), Rc::clone(deliver));
            with_vault(state, deliver, bridge, move |vault| {
                show_codes(&state2, &deliver2, &vault);
            });
        }
        Request::Lock => {
            lock(state, bridge);
            let shown = state.borrow().device.as_ref().map(info);
            deliver(Msg::Home(shown));
        }
        Request::ConfirmAccount => {
            let Some(account) = state.borrow_mut().account.take() else {
                return;
            };
            add_account(state, deliver, bridge, account);
        }
        Request::AddAccount {
            issuer,
            name,
            secret,
        } => match Account::manual(&issuer, &name, &secret) {
            Ok(account) => add_account(state, deliver, bridge, account),
            Err(why) => {
                state.borrow_mut().codes_open = false;
                deliver(Msg::Failed(Say::new(refused(why))));
            }
        },
        Request::RemoveAccount(id) => {
            let (state2, deliver2, bridge2) =
                (Rc::clone(state), Rc::clone(deliver), bridge.clone());
            with_vault(state, deliver, bridge, move |mut vault| {
                if vault.remove(&id) {
                    commit(&state2, &deliver2, &bridge2, vault);
                }
            });
        }
        Request::Forget => {
            let mut s = state.borrow_mut();
            s.store.forget();
            s.device = None;
            s.pending = Pending::Nothing;
            drop(s);
            deliver(Msg::Home(None));
        }
    }
}

/// An account the person agreed to: opened, added, sealed, shown.
fn add_account(state: &Shared, deliver: &Rc<dyn Fn(Msg)>, bridge: &Bridge, account: Account) {
    let (state2, deliver2, bridge2) = (Rc::clone(state), Rc::clone(deliver), bridge.clone());
    with_vault(state, deliver, bridge, move |mut vault| {
        match vault.add(account) {
            Ok(()) => commit(&state2, &deliver2, &bridge2, vault),
            Err(why) => {
                state2.borrow_mut().codes_open = false;
                deliver2(Msg::Failed(Say::new(refused(why))));
            }
        }
    });
}

/// Every second: the codes on the screen move on, and a vault left open for too long closes.
fn tick(state: Shared, deliver: Rc<dyn Fn(Msg)>, bridge: Bridge) {
    quench_ui::platform::after(1000, move || {
        let (open, idle, shown) = {
            let s = state.borrow();
            (
                s.vault.clone(),
                s.touched.elapsed() > AUTO_LOCK,
                s.codes_open,
            )
        };
        if let Some(vault) = open {
            if idle {
                lock(&state, &bridge);
                if shown {
                    let home = state.borrow().device.as_ref().map(info);
                    deliver(Msg::Home(home));
                }
            } else if shown {
                deliver(Msg::Tick(rows(&vault)));
            }
        }
        tick(state, deliver, bridge);
    });
}

/// Looks at what the worker threads brought, a few times a second.
fn pump(rx: Rc<Receiver<Net>>, state: Shared, deliver: Rc<dyn Fn(Msg)>) {
    quench_ui::platform::after(120, move || {
        while let Ok(net) = rx.try_recv() {
            arrived(&state, &deliver, net);
        }
        pump(rx, state, deliver);
    });
}

/// Asks the Kotlin side for a link that opened the app, a few times a second.
fn watch_links(bridge: Bridge, handle: Rc<dyn Fn(&str)>) {
    quench_ui::platform::after(600, move || {
        let (next, handle_next) = (bridge.clone(), Rc::clone(&handle));
        bridge.call("signet", "link", Value::Null, move |answer| {
            if let Ok(v) = answer {
                let url = answer_text(&v, "url");
                if !url.is_empty() {
                    handle_next(&url);
                }
            }
        });
        watch_links(next, handle);
    });
}

fn main() -> std::io::Result<()> {
    let renderer = Rc::new(NativeRenderer::new());
    add_styles(&renderer);
    let bridge = Bridge::new();
    let store = Store::standard();
    let device = store.load();
    let words = Words::new(&forge_signin::system_language().unwrap_or_default());
    let state: Shared = Rc::new(RefCell::new(State {
        store,
        device: device.clone(),
        pending: Pending::Nothing,
        staging: None,
        words: words.clone(),
        vault: None,
        codes_open: false,
        touched: std::time::Instant::now(),
        account: None,
    }));
    let (tx, rx) = channel::<Net>();

    // The app is made after its requests: the answers reach it through this.
    let deliver_cell: Late = Rc::default();
    let requests: Rc<dyn Fn(Request)> = {
        let (state, bridge, tx) = (Rc::clone(&state), bridge.clone(), tx.clone());
        let deliver_cell = Rc::clone(&deliver_cell);
        Rc::new(move |request| {
            let Some(deliver) = deliver_cell.borrow().clone() else {
                return;
            };
            handle_request(&state, &deliver, &tx, &bridge, request);
        })
    };
    let app = signet(requests, device.as_ref().map(info), words);
    *deliver_cell.borrow_mut() = Some(Rc::clone(&app.deliver));

    pump(Rc::new(rx), Rc::clone(&state), Rc::clone(&app.deliver));
    tick(Rc::clone(&state), Rc::clone(&app.deliver), bridge.clone());
    {
        let (state, deliver, tx) = (Rc::clone(&state), Rc::clone(&app.deliver), tx);
        watch_links(
            bridge.clone(),
            Rc::new(move |url| handle_link(&state, &deliver, &tx, url)),
        );
    }

    // The phone's Back button reaches the program as Escape: leave a request; with nothing left, the host leaves.
    let back = Rc::clone(&app.back);
    let state_for_back = Rc::clone(&state);
    renderer.listen(
        &renderer.root(),
        EventKind::KeyDown,
        Rc::new(move |event: &Event| {
            if matches!(event, Event::KeyDown(k) if k.key == "Escape") && back() {
                state_for_back.borrow_mut().pending = Pending::Nothing;
                prevent_default();
            }
        }),
    );
    let _mounted = mount(&renderer, &renderer.root(), app.view);
    run_with(&renderer, &bridge)
}
