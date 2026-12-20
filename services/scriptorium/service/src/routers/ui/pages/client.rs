//! The browser client: the page that starts it (for a signed-in visitor) and the files it loads (`forge-web` serves them).

use crate::routers::ui::common::ActorOrRedirect;
use forge_web::Client;
use quench_http::prelude::*;

static CLIENT: Client = Client::new("Scriptorium", scriptorium_web::stylesheet)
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

#[get("/ui/books")]
pub(super) async fn books(who: ActorOrRedirect) -> Response {
    page(who)
}

#[get("/ui/devices")]
pub(super) async fn devices(who: ActorOrRedirect) -> Response {
    page(who)
}

#[get("/ui/devices/{id}")]
pub(super) async fn device(who: ActorOrRedirect, Path(_id): Path<String>) -> Response {
    page(who)
}

#[get("/ui/read/{id}")]
pub(super) async fn read(who: ActorOrRedirect, Path(_id): Path<String>) -> Response {
    page(who)
}

#[get("/ui/books/{id}")]
pub(super) async fn book(who: ActorOrRedirect, Path(_id): Path<String>) -> Response {
    page(who)
}

#[get("/ui/authors")]
pub(super) async fn authors(who: ActorOrRedirect) -> Response {
    page(who)
}

#[get("/ui/series")]
pub(super) async fn series(who: ActorOrRedirect) -> Response {
    page(who)
}

#[get("/ui/collections")]
pub(super) async fn collections(who: ActorOrRedirect) -> Response {
    page(who)
}

#[get("/ui/tags")]
pub(super) async fn tags(who: ActorOrRedirect) -> Response {
    page(who)
}

// The files carry no data of their own: the data comes from the API, which has its own check.
#[get("/ui/assets/quench.js")]
pub(super) async fn script() -> Response {
    CLIENT.script()
}

/// The tracker that runs inside a chapter of a book (see `domain::epub`).
#[get("/ui/assets/reader.js")]
pub(super) async fn reader_script() -> Response {
    Response::from_bytes(
        quench_http::http::StatusCode::OK,
        quench_core::bytes::Bytes::from_static(include_bytes!("../../../../assets/reader.js")),
    )
    .header("content-type", "text/javascript; charset=utf-8")
    .header("cache-control", "public, max-age=3600")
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
    let _ = home as fn(_) -> _;
    let _ = home_slash as fn(_) -> _;
    let _ = books as fn(_) -> _;
    let _ = book as fn(_, _) -> _;
    let _ = read as fn(_, _) -> _;
    let _ = devices as fn(_) -> _;
    let _ = device as fn(_, _) -> _;
    let _ = authors as fn(_) -> _;
    let _ = series as fn(_) -> _;
    let _ = collections as fn(_) -> _;
    let _ = tags as fn(_) -> _;
    let _ = script as fn() -> _;
    let _ = reader_script as fn() -> _;
    let _ = style as fn() -> _;
    let _ = shell as fn() -> _;
    let _ = favicon as fn() -> _;
    let _ = module as fn() -> _;
}
