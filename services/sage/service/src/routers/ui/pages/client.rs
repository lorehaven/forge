//! The browser client: the page that starts it (for a signed-in visitor) and the files it loads (`forge-web` serves them).

use crate::routers::ui::common::ActorOrRedirect;
use forge_web::Client;
use quench_http::prelude::*;

static CLIENT: Client = Client::new("Sage", sage_web::stylesheet)
    .framed()
    .icon(include_bytes!("../../../../../icon.png"));

/// The page, or the way to sign in.
fn page(who: ActorOrRedirect) -> Response {
    match who.or_redirect() {
        Ok(_) => CLIENT.page(),
        Err(redirect) => redirect,
    }
}

#[get("/ui/home")]
pub(super) async fn home(who: ActorOrRedirect) -> Response {
    page(who)
}

#[get("/ui/home/")]
pub(super) async fn home_slash(who: ActorOrRedirect) -> Response {
    page(who)
}

#[get("/ui/initializing")]
pub(super) async fn initializing(who: ActorOrRedirect) -> Response {
    page(who)
}

// The files carry no data of their own: the data comes from the API, which has its own check.
#[get("/ui/assets/quench.js")]
pub(super) async fn script() -> Response {
    CLIENT.script()
}

#[get("/ui/assets/app.css")]
pub(super) async fn style() -> Response {
    CLIENT.style()
}

#[get("/ui/assets/shell.js")]
pub(super) async fn shell() -> Response {
    CLIENT.shell()
}

#[get("/ui/assets/favicon.png")]
pub(super) async fn favicon() -> Response {
    CLIENT.favicon()
}

/// The page an artifact runs in. It waits for the canvas to send the artifact's page, then becomes it. The canvas embeds it
/// with `sandbox="allow-scripts"` (a page of no origin: no cookies, no way into the app), and the policy it is served with
/// lets the artifact run its own scripts and styles but not reach the network, load a frame or submit a form.
const SANDBOX: &str = "<!doctype html><meta charset=\"utf-8\"><title>artifact</title><script>\
addEventListener('message',function(e){if(e.source!==parent)return;var d=e.data;\
if(!d||typeof d.page!=='string')return;document.open();document.write(d.page);document.close();});\
parent.postMessage({sandboxReady:true},'*');</script>";

const SANDBOX_POLICY: &str = "default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval'; style-src 'unsafe-inline'; \
img-src data: blob:; font-src data:; media-src data: blob:; base-uri 'none'; form-action 'none'; frame-ancestors 'self'";

#[get("/ui/assets/sandbox.html")]
pub(super) async fn sandbox() -> Response {
    Response::html(quench_http::http::StatusCode::OK, SANDBOX)
        .header("content-security-policy", SANDBOX_POLICY)
        .header("cache-control", "public, max-age=3600")
        .header("referrer-policy", "no-referrer")
}

#[get("/ui/assets/app.wasm")]
pub(super) async fn module() -> Response {
    CLIENT.module()
}

pub(super) fn register_routes() {
    let _ = home as fn(_) -> _;
    let _ = home_slash as fn(_) -> _;
    let _ = initializing as fn(_) -> _;
    let _ = script as fn() -> _;
    let _ = style as fn() -> _;
    let _ = shell as fn() -> _;
    let _ = favicon as fn() -> _;
    let _ = sandbox as fn() -> _;
    let _ = module as fn() -> _;
}
