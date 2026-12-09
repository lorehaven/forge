//! The page around everything: the shared side panel and top bar of the forge apps, with Folio's three places.

use std::rc::Rc;

use quench_ui::i18n::I18n;
use quench_ui::prelude::*;
use quench_ui::router::{RouteContext, use_router};

use crate::util::{Page, TABS, home_url, page_of, set_url, shared_url};

const EN: &str = "locale_label = Language
ui_dashboard_button = Dashboard
ui_home_button = Home
ui_theme_toggle = Theme
ui_theme_mode = Mode
ui_theme_light = Light
ui_theme_dark = Dark
ui_theme_palette = Palette
ui_palette_green = Green
ui_palette_teal = Teal
ui_palette_blue = Blue
ui_palette_purple = Purple
ui_palette_rose = Rose
ui_palette_orange = Orange
ui_user_menu = Account
ui_profile_edit = Profile
ui_logout = Sign out
";

fn bar() -> forge_shell::Bar {
    let base = crate::api::base();
    forge_shell::Bar {
        brand: forge_shell::Brand {
            name: "Folio",
            icon: "layers",
        },
        image: Some(format!("{base}/ui/assets/favicon.png")),
        home: home_url(),
        spa: true,
        account: true,
        brand_in_bar: false,
        logout: format!("{base}/ui/logout"),
        on_logout: None,
        dashboard: true,
        languages: &[],
        on_language: Rc::new(|_| {}),
    }
}

/// One link of the side panel.
fn nav_link(
    router: &quench_ui::router::Router,
    label: &str,
    ico: &str,
    to: String,
    on: bool,
    sub: bool,
) -> View {
    let (go, target) = (router.clone(), to.clone());
    a().class(if sub {
        "fui-nav-item fo-nav-sub"
    } else {
        "fui-nav-item"
    })
    .attr("href", to)
    .attr_opt("aria-current", move || on.then(|| "page".to_string()))
    .intercept_click()
    .on_click(move || go.navigate(&target))
    .child(forge_shell::icon(ico))
    .child(span().text(label.to_string()))
    .into_view()
}

/// The side panel's places: the library, and, while a set is open, the set's own places.
fn nav_items(ctx: &RouteContext) -> View {
    let ctx = ctx.clone();
    let write = crate::state::writer();
    View::dynamic(move || {
        let write = write.get();
        let page = page_of(&ctx.location().path);
        let router = use_router();
        let mut items = vec![nav_link(
            &router,
            "Library",
            "folder",
            home_url(),
            matches!(page, Page::Home | Page::Attempt(_)),
            false,
        )];
        // A set's places are only there while a set is open: its overview, then each tab.
        let set = match &page {
            Page::Set { id, tab } => Some((tab.clone(), true, id.clone())),
            Page::Shared { token, tab } => Some((tab.clone(), false, token.clone())),
            _ => None,
        };
        if let Some((tab, own, key)) = set {
            let address = |tab: &str| {
                if own {
                    set_url(&key, tab)
                } else {
                    shared_url(&key, tab)
                }
            };
            items.push(
                div()
                    .class("fo-nav-label")
                    .text(if own { "This set" } else { "Shared set" })
                    .into_view(),
            );
            items.push(nav_link(
                &router,
                "Overview",
                "grid",
                address(""),
                tab.is_empty(),
                true,
            ));
            for t in TABS.iter().filter(|t| t.shown(own, write)) {
                items.push(nav_link(
                    &router,
                    t.label,
                    t.icon,
                    address(t.address),
                    tab == t.address,
                    true,
                ));
            }
        }
        fragment(items)
    })
}

/// The frame of every page.
#[must_use]
pub fn page(ctx: &RouteContext, inner: View) -> View {
    let t = Rc::new(I18n::new(&[("en", EN)], "en").expect("valid catalogue"));
    let bar = bar();
    div()
        .attr("id", "folio")
        .class("fui-app fui-client")
        .child(forge_shell::sidebar(&bar, vec![nav_items(ctx)]))
        .child(
            div()
                .class("fui-client-col")
                .child(forge_shell::topbar(&bar, &t))
                .child(div().class("fo-body").child(inner)),
        )
        .into_view()
}
