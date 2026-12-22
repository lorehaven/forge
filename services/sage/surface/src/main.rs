//! Sage on Android, drawn by the native renderer with no `WebView`: the screens of `sage-app` in their phone frame, and the
//! talk to the service done by `sage-host` on threads of its own.
//!
//! Standard output is the surface protocol's: log to standard error.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

mod attach;

use quench_android_surface::{Bridge, run_with};
use quench_core::time::Time;
use quench_style::theme::Theme;
use quench_ui::event::prevent_default;
use quench_ui::mount;
use quench_ui::prelude::{Event, EventKind, Renderer};
use quench_ui::router::MemoryHistory;
use quench_ui_native::NativeRenderer;
use sage_app::{Mobile, Msg, Sage, Setup, sage};
use sage_host::{Host, Store};

/// Where the app's `deliver` goes once the app exists.
type Inbox = Rc<RefCell<Option<Rc<dyn Fn(Msg)>>>>;

/// The server the sign-in offers until another is typed.
const DEFAULT_SERVER: &str = "https://ennor.ddns.net";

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
    renderer.add_stylesheet(forge_shell::STYLE);
    renderer.add_stylesheet(sage_app::STYLE);
    renderer.add_stylesheet(sage_app::MOBILE_STYLE);
}

/// Opens the system's share sheet with `text` (it has *Copy* among the apps).
fn share(bridge: &Bridge, text: String) {
    bridge.call(
        "share",
        "text",
        attach::args(&[("text", quench_android_surface::Value::String(text))]),
        |_| {},
    );
}

/// The person's choice in the app, else the phone's own language (the host puts it in `QUENCH_LANGUAGE`).
fn app_language(chosen: &str) -> String {
    if chosen.is_empty() {
        forge_signin::system_language().unwrap_or_else(|| "en-US".to_string())
    } else {
        chosen.to_string()
    }
}

/// Asks the phone to open a link in the app that handles it (the Signet app, for its sign-in).
fn open_link(bridge: &Bridge, url: String) {
    bridge.call(
        "share",
        "link",
        attach::args(&[("url", quench_android_surface::Value::String(url))]),
        |_| {},
    );
}

fn main() -> std::io::Result<()> {
    let renderer = Rc::new(NativeRenderer::new());
    add_styles(&renderer);

    // The app's files are its home (the Kotlin host sets `HOME`): the session and the settings are kept there.
    let store = Store::standard();
    let settings = store.settings();

    // What the host's threads tell the app arrives here, on the thread of the views.
    let inbox: Inbox = Rc::default();
    let bridge = Bridge::new();
    let sender = {
        let (inbox, bridge) = (Rc::clone(&inbox), bridge.clone());
        renderer.channel(move |msg: Msg| {
            // The service runs a turn only while its stream is read: keep the process while one is on.
            match &msg {
                Msg::TurnStarted(_) => bridge.call("answer", "start", attach::args(&[]), |_| {}),
                Msg::Stream(
                    sage_core::StreamEvent::Done(_) | sage_core::StreamEvent::Failure(_),
                )
                | Msg::StreamEnded
                | Msg::Failed(_)
                | Msg::SignedOut => bridge.call("answer", "stop", attach::args(&[]), |_| {}),
                _ => {}
            }
            let deliver = inbox.borrow().clone();
            if let Some(deliver) = deliver {
                deliver(msg);
            }
        })
    };
    let sender = Mutex::new(sender);
    let host = Host::new(store, move |msg| {
        if let Ok(sender) = sender.lock() {
            let _ = sender.send(msg);
        }
    });

    // How the device's answers reach the app: through whatever the screens set as the inbox.
    let tell = |inbox: &Inbox| -> Rc<dyn Fn(Msg)> {
        let inbox = Rc::clone(inbox);
        Rc::new(move |msg| {
            let deliver = inbox.borrow().clone();
            if let Some(deliver) = deliver {
                deliver(msg);
            }
        })
    };
    let requests: Rc<dyn Fn(sage_app::Request)> = {
        let (host, bridge, inbox) = (Arc::clone(&host), bridge.clone(), Rc::clone(&inbox));
        Rc::new(move |request| match request {
            // Picking a file or taking a photo is the device's: the host only gets the bytes.
            sage_app::Request::Attach {
                conversation_id,
                project_id,
            } => attach::attach(&bridge, &host, &tell(&inbox), conversation_id, project_id),
            sage_app::Request::Capture {
                conversation_id,
                project_id,
            } => attach::capture(&bridge, &host, &tell(&inbox), conversation_id, project_id),
            sage_app::Request::ShareText(text) => share(&bridge, text),
            sage_app::Request::OpenLink(url) => open_link(&bridge, url),
            sage_app::Request::ShareLink(path) => {
                if let Some(url) = host.public_url(&path) {
                    share(&bridge, url);
                }
            }
            other => host.request(other),
        })
    };
    let language = app_language(&settings.language);
    let Sage {
        view,
        deliver,
        back,
    } = sage(
        requests,
        Setup {
            base: String::new(),
            language,
            login_url: String::new(),
            history: Rc::new(MemoryHistory::new("/ui/home")),
            now_ms: || Time::now().timestamp_millis(),
            mobile: Some(Mobile {
                server: if settings.server.is_empty() {
                    DEFAULT_SERVER.to_string()
                } else {
                    settings.server
                },
                signed_in: host.signed_in(),
                opens_links: true,
            }),
        },
    );
    *inbox.borrow_mut() = Some(deliver);
    // The phone's Back button reaches the program as Escape: close what is open; with nothing left, the host leaves.
    renderer.listen(
        &renderer.root(),
        EventKind::KeyDown,
        Rc::new(move |event: &Event| {
            if matches!(event, Event::KeyDown(k) if k.key == "Escape") && back() {
                prevent_default();
            }
        }),
    );
    let _mounted = mount(&renderer, &renderer.root(), view);
    run_with(&renderer, &bridge)
}
