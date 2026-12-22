//! Scriptorium on Android, drawn by the native renderer with no `WebView`: the screens of `scriptorium-mobile`, and the
//! files and the talk to the service done by `scriptorium-host`.
//!
//! Standard output is the surface protocol's: log to standard error.

use std::cell::RefCell;
use std::io::{self, Read};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use quench_android_surface::{Bridge, Map, Value, proto, serve_with};
use quench_style::theme::Theme;
use quench_text::FontSet;
use quench_ui::event::prevent_default;
use quench_ui::mount;
use quench_ui::prelude::{Event, EventKind, Renderer};
use quench_ui_native::NativeRenderer;
use scriptorium_host::{DeviceName, Host, Store};
use scriptorium_mobile::{Msg, Scriptorium, Setup, scriptorium};
use scriptorium_reader::Epub;

/// Where the app's `deliver` goes once the app exists.
type Inbox = Rc<RefCell<Option<Rc<dyn Fn(Msg)>>>>;

/// The server the sign-in offers until another is typed.
const DEFAULT_SERVER: &str = "https://ennor.ddns.net";

fn add_styles(renderer: &NativeRenderer) {
    // An e-ink screen: always the light theme, whatever the device says.
    renderer.add_stylesheet(&Theme::theme(Theme::DefaultLight));
    for sheet in [
        quench_style::tokens::stylesheet(),
        quench_style::mobile::stylesheet(),
        quench_style::components::stylesheet(),
    ] {
        renderer.add_stylesheet(&sheet);
    }
    renderer.add_stylesheet(forge_signin::STYLE);
    renderer.add_stylesheet(scriptorium_mobile::STYLE);
}

/// The host's events, passed on as they are; a change of the window's size is also told to the app, which cuts the
/// pages of a book to it.
struct Watched<R: Read> {
    input: R,
    told: Box<dyn Fn(Msg) + Send>,
    held: Vec<u8>,
    at: usize,
}

impl<R: Read> Read for Watched<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.at == self.held.len() {
            let Some(event) = proto::read_event(&mut self.input)? else {
                return Ok(0);
            };
            if let proto::Event::Resize {
                width,
                height,
                density,
                insets,
            } = event
            {
                let density = density.max(0.5);
                #[allow(clippy::cast_precision_loss)]
                let (width, height) = (width as f32 / density, height as f32 / density);
                let insets = insets.map(|i| i / density);
                (self.told)(Msg::Screen {
                    width: width - insets[1] - insets[3],
                    height: height - insets[0] - insets[2],
                    insets,
                });
            }
            self.held = proto::encode_event(&event);
            self.at = 0;
        }
        let n = out.len().min(self.held.len() - self.at);
        out[..n].copy_from_slice(&self.held[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// Opens a link in the app that handles it (the Signet app, for `forge-phone://`) through the Kotlin `share`
/// plugin; where no app does, nothing happens.
fn open_link(bridge: &Bridge, url: String) {
    let mut args = Map::new();
    args.insert("url", Value::String(url));
    bridge.call("share", "link", Value::Object(args), |_| {});
}

/// What the app asks for: the host does it, except opening a link, which needs the Kotlin side.
fn requests(host: &Arc<Host>, bridge: &Bridge) -> Rc<dyn Fn(scriptorium_mobile::Request)> {
    let (host, bridge) = (Arc::clone(host), bridge.clone());
    Rc::new(move |request| match request {
        scriptorium_mobile::Request::OpenLink(url) => open_link(&bridge, url),
        other => host.request(other),
    })
}

fn device() -> DeviceName {
    let var = |name: &str, other: &str| {
        std::env::var(name)
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| other.to_string())
    };
    DeviceName {
        kind: var("SCRIPTORIUM_DEVICE_KIND", "phone"),
        name: var("SCRIPTORIUM_DEVICE_NAME", "Scriptorium app"),
    }
}

fn main() -> io::Result<()> {
    let renderer = Rc::new(NativeRenderer::new());
    add_styles(&renderer);

    // The app's files are its home (the Kotlin host sets `HOME`): everything is kept there.
    let store = Store::standard();
    let covers = store.clone();
    renderer.set_image_loader(move |src| {
        src.strip_prefix("cover:")
            .and_then(|id| std::fs::read(covers.cover(id)).ok())
    });

    let inbox: Inbox = Rc::default();
    let sender = {
        let (inbox, renderer_) = (Rc::clone(&inbox), Rc::downgrade(&renderer));
        let pictures = store.clone();
        renderer.channel(move |msg: Msg| {
            // A cover that was asked for before it arrived is loaded again.
            if let (Msg::Cover(id), Some(renderer)) = (&msg, renderer_.upgrade())
                && let Ok(bytes) = std::fs::read(pictures.cover(id))
            {
                let _ = renderer.add_image(&format!("cover:{id}"), &bytes);
            }
            let deliver = inbox.borrow().clone();
            if let Some(deliver) = deliver {
                deliver(msg);
            }
        })
    };
    let sender = Arc::new(Mutex::new(sender));
    let tell = || {
        let sender = Arc::clone(&sender);
        move |msg: Msg| {
            if let Ok(sender) = sender.lock() {
                let _ = sender.send(msg);
            }
        }
    };
    let host = Arc::new(Host::new(store, device(), tell()));

    let settings = host.store().settings();
    let regular = FontSet::noto_sans().with_system_fonts();
    let bold = FontSet::noto_sans_bold().with_system_fonts();
    let setup = Setup {
        server: if settings.server.is_empty() {
            DEFAULT_SERVER.to_string()
        } else {
            settings.server
        },
        signed_in: host.signed_in(),
        library: host.store().library(),
        shelf: host.store().shelf(),
        size: settings.size,
        open: {
            let host = Arc::clone(&host);
            Rc::new(move |id| Epub::open(&host.store().book(id)))
        },
        picture: {
            let renderer = Rc::downgrade(&renderer);
            Rc::new(move |src, bytes| {
                if let Some(renderer) = renderer.upgrade() {
                    // One that cannot be decoded leaves its space empty.
                    let _ = renderer.add_image(src, bytes);
                }
            })
        },
        measure: Rc::new(move |text, size, heavy| {
            if heavy { &bold } else { &regular }.measure(text, size)
        }),
        release: {
            let renderer = Rc::downgrade(&renderer);
            Rc::new(move || {
                if let Some(renderer) = renderer.upgrade() {
                    renderer.focus(&renderer.root());
                }
            })
        },
        language: forge_signin::system_language().unwrap_or_default(),
        phone_app: true,
    };
    let bridge = Bridge::new();
    let requests = requests(&host, &bridge);
    let signed_in = setup.signed_in;
    let Scriptorium { view, deliver, key } = scriptorium(requests, setup);
    *inbox.borrow_mut() = Some(deliver);
    // Back arrives as Escape, the page buttons as PageUp and PageDown.
    renderer.listen(
        &renderer.root(),
        EventKind::KeyDown,
        Rc::new(move |event: &Event| {
            if let Event::KeyDown(k) = event
                && key(&k.key)
            {
                prevent_default();
            }
        }),
    );
    let _mounted = mount(&renderer, &renderer.root(), view);
    if signed_in {
        host.request(scriptorium_mobile::Request::Refresh);
    }
    let input = Watched {
        input: io::stdin(),
        told: Box::new(tell()),
        held: Vec::new(),
        at: 0,
    };
    serve_with(&renderer, input, io::stdout(), &bridge)
}
