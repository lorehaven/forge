//! The browser client: the pages that start it (behind the session check) and the files it loads (`forge-web` serves them).
//!
//! The client routes inside `/ui`: the library at `/ui/home`, a set at
//! `/ui/s/<set>/<tab>/<item>`, a quiz or exam at `/ui/a/<attempt>`, and a shared set at `/ui/shared/<token>/<tab>/<item>`.
//! `/ui` itself sends the visitor to `/ui/home`, which is where gatehouse sends a browser after signing in.

use crate::routers::ui::common::ActorOrRedirect;
use forge_web::Client;
use quench_http::http::StatusCode;
use quench_http::prelude::*;
use quench_starter::common::routes::with_base_path;

static CLIENT: Client = Client::new("Folio", folio_web::stylesheet)
    .framed()
    .icon(include_bytes!("../../../../../icon.png"));

/// The page, or the way to sign in.
fn page(who: ActorOrRedirect) -> Response {
    match who.or_redirect() {
        Ok(_) => CLIENT.page(),
        Err(redirect) => redirect,
    }
}

fn to_home() -> Response {
    Response::new(StatusCode::FOUND).header("Location", with_base_path("/ui/home"))
}

#[get("/ui")]
pub(super) async fn root() -> Response {
    to_home()
}

#[get("/ui/")]
pub(super) async fn root_slash() -> Response {
    to_home()
}

#[get("/ui/home")]
pub(super) async fn home(who: ActorOrRedirect) -> Response {
    page(who)
}

#[get("/ui/home/")]
pub(super) async fn home_slash(who: ActorOrRedirect) -> Response {
    page(who)
}

#[get("/ui/s/{set}")]
pub(super) async fn set(who: ActorOrRedirect, Path(_set): Path<String>) -> Response {
    page(who)
}

#[get("/ui/s/{set}/{tab}")]
pub(super) async fn tab(
    who: ActorOrRedirect,
    Path((_set, _tab)): Path<(String, String)>,
) -> Response {
    page(who)
}

#[get("/ui/s/{set}/{tab}/{item}")]
pub(super) async fn item(
    who: ActorOrRedirect,
    Path((_set, _tab, _item)): Path<(String, String, String)>,
) -> Response {
    page(who)
}

#[get("/ui/a/{attempt}")]
pub(super) async fn attempt(who: ActorOrRedirect, Path(_attempt): Path<String>) -> Response {
    page(who)
}

#[get("/ui/shared/{token}")]
pub(super) async fn shared(who: ActorOrRedirect, Path(_token): Path<String>) -> Response {
    page(who)
}

#[get("/ui/shared/{token}/{tab}")]
pub(super) async fn shared_tab(
    who: ActorOrRedirect,
    Path((_token, _tab)): Path<(String, String)>,
) -> Response {
    page(who)
}

#[get("/ui/shared/{token}/{tab}/{item}")]
pub(super) async fn shared_item(
    who: ActorOrRedirect,
    Path((_token, _tab, _item)): Path<(String, String, String)>,
) -> Response {
    page(who)
}

// The files carry no data of their own: the sets come from the API, which has its own check.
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

#[get("/ui/assets/app.wasm")]
pub(super) async fn module() -> Response {
    CLIENT.module()
}

pub(super) fn register_routes() {
    let _ = root as fn() -> _;
    let _ = root_slash as fn() -> _;
    let _ = home as fn(_) -> _;
    let _ = home_slash as fn(_) -> _;
    let _ = set as fn(_, _) -> _;
    let _ = tab as fn(_, _) -> _;
    let _ = item as fn(_, _) -> _;
    let _ = attempt as fn(_, _) -> _;
    let _ = shared as fn(_, _) -> _;
    let _ = shared_tab as fn(_, _) -> _;
    let _ = shared_item as fn(_, _) -> _;
    let _ = script as fn() -> _;
    let _ = style as fn() -> _;
    let _ = shell as fn() -> _;
    let _ = favicon as fn() -> _;
    let _ = module as fn() -> _;
}
