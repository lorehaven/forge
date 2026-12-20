//! The browser client: the page that starts it and the files it loads (`forge-web` serves them).
//!
//! Gatehouse is the one service whose pages open without a session (sign-in, registration, password reset, the links in
//! emails), so there are two doors: [`public`] serves the page as it is, [`signed_in`] is for a handler that has already
//! checked the session. The client draws the screen from its path; what is behind a session comes from the page API.

use crate::catalog::PermissionCatalog;
use crate::icons;
use forge_web::Client;
use quench_http::prelude::*;

static CLIENT: Client = Client::new("Gatehouse", gatehouse_web::stylesheet)
    .framed()
    .icon(include_bytes!("../../../../icon.png"));

/// The page, for a screen that needs no session.
#[must_use]
pub fn public() -> Response {
    CLIENT.page()
}

/// The page, for a screen behind a session the handler has checked.
#[must_use]
pub fn signed_in() -> Response {
    CLIENT.page()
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

/// The icon of a service, for its card on the dashboard: the picture the service serves itself, as gatehouse last got it,
/// or a generic one when it has none to give. Only a service the catalog offers is asked for. `id-card` is the realm's own card.
#[get("/ui/assets/icons/{name}")]
pub(super) async fn service_icon(
    Path(name): Path<String>,
    Inject(catalog): Inject<PermissionCatalog>,
) -> Response {
    let name = name.trim_end_matches(".png");
    let (png, cache_control): (Vec<u8>, &str) = if name == "id-card" {
        (
            include_bytes!("../../../../id-card.png").to_vec(),
            "public, max-age=3600",
        )
    } else if catalog
        .home_services()
        .iter()
        .any(|service| service.name == name)
    {
        icons::fetch(name).await.map_or_else(
            || (icons::GENERIC.to_vec(), "public, max-age=30"),
            |png| (png, "public, max-age=600"),
        )
    } else {
        return Response::not_found();
    };
    Response::from_bytes(quench_http::prelude::http::StatusCode::OK, png.into())
        .header("content-type", "image/png")
        .header("cache-control", cache_control)
}

#[get("/ui/assets/app.wasm")]
pub(super) async fn module() -> Response {
    CLIENT.module()
}

pub(super) fn register_routes() {
    let _ = script as fn() -> _;
    let _ = style as fn() -> _;
    let _ = shell as fn() -> _;
    let _ = favicon as fn() -> _;
    let _ = service_icon as fn(_, _) -> _;
    let _ = module as fn() -> _;
}
