//! The interface. The server renders `app()` into the first response and the browser takes the
//! page over, building the same view.

pub mod icons;
pub mod live;
pub mod public;
pub mod screens;
pub mod toast;

/// The app's own style on top of the framework's: the body, the bar at the bottom, the catalog's rows.
pub const STYLE: &str = concat!(
    include_str!("../../../../libs/forge-appstyle/src/tokens.css"),
    include_str!("../../../../libs/forge-appstyle/src/rules.css"),
    include_str!("../../../../libs/forge-signin/src/signin.css"),
    include_str!("style.css")
);

use std::collections::BTreeMap;
use std::rc::Rc;

use hoist_core::{Artifact, Entry, Installed, build_entries};
use quench_ui::kit::{NavItem, app_bar, bottom_nav};
use quench_ui::prelude::*;
use screens::{Act, Action, Settings, catalog, settings};

/// A registry's worth of builds for trying the screens before the `http` plugin brings the real one.
#[must_use]
pub fn sample_catalog() -> (Vec<Artifact>, BTreeMap<String, Installed>) {
    let build = |program: &str, label: &str, code: i64, name: &str, size: i64| Artifact {
        program: program.to_string(),
        platform: "linux".to_string(),
        arch: Some("x86_64".to_string()),
        format: "deb".to_string(),
        version_code: code,
        version_name: name.to_string(),
        filename: format!("{program}_{name}.deb"),
        size_bytes: size,
        sha256: "0".repeat(64),
        label: Some(label.to_string()),
        min_sdk_version: None,
        target_sdk_version: None,
        permissions: Vec::new(),
        uploaded_by: "ci".to_string(),
        yanked: false,
        created_at: "2026-10-28T12:00:00Z".to_string(),
    };
    let catalog = vec![
        build("mathom", "Mathom", 12, "1.2.0", 41_758_291),
        build("daybook", "Daybook", 7, "0.7.1", 12_000_000),
        build("palantir", "Palantir", 3, "0.3.0", 88_000_000),
        build("hoist", "Hoist", 1, "0.1.0", 9_500_000),
    ];
    let installed = BTreeMap::from([
        (
            "mathom".to_string(),
            Installed {
                program: "mathom".to_string(),
                version_code: 11,
                version_name: "1.1.0".to_string(),
            },
        ),
        (
            "daybook".to_string(),
            Installed {
                program: "daybook".to_string(),
                version_code: 7,
                version_name: "0.7.1".to_string(),
            },
        ),
    ]);
    (catalog, installed)
}

/// The app: a catalog and the settings, with a bar to switch between them.
#[must_use]
pub fn app() -> View {
    View::lazy(|| {
        let (catalog_data, installed) = sample_catalog();
        let entries = create_signal(build_entries(&catalog_data, &installed, "hoist"));
        let screen = create_signal(0_usize);
        let message = create_signal(String::new());
        let (note, shown) = (message.clone(), message.clone());
        // Until the hosts' `http` and `packages` plugins are wired in, an action only says what it would do.
        let act: Act = {
            let entries = entries.clone();
            Rc::new(move |action: Action| {
                let said = match &action {
                    Action::Install(p) => format!("Installing {p}"),
                    Action::Update(p) => format!("Updating {p}"),
                    Action::Open(p) => format!("Opening {p}"),
                    Action::Details(p) => format!("Details of {p}"),
                    Action::UpdateAll => format!(
                        "Updating {} programs",
                        entries
                            .get()
                            .iter()
                            .filter(
                                |e: &&Entry| e.state() == hoist_core::InstallState::UpdateAvailable
                            )
                            .count()
                    ),
                };
                note.set(said);
            })
        };
        let prefs = Settings::new("https://warehouse.example.org", true);
        let search = create_signal(String::new());
        let saved = message;
        let panels = {
            let (entries, act, screen) = (entries, act, screen.clone());
            View::dynamic(move || {
                if screen.get() == 0 {
                    catalog(&entries, &create_signal(Vec::new()), &act, &search)
                } else {
                    let (checked, out) = (saved.clone(), saved.clone());
                    settings(
                        &prefs,
                        "sample",
                        move || checked.set("Checking".to_string()),
                        move || out.set("Signed out".to_string()),
                    )
                }
            })
        };
        div()
            .attr("id", "hoist")
            .child(app_bar("Hoist", None, Vec::new()))
            .child(div().class("hoist-body").child(panels))
            .child(toast::toast(&shown))
            .child(bottom_nav(
                "Main",
                vec![
                    NavItem::new("Catalog", "\u{2630}"),
                    NavItem::new("Settings", "\u{2699}"),
                ],
                &screen,
            ))
            .into_view()
    })
}

quench_ui_web::app!(app);
