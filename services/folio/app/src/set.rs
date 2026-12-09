//! A set: its header, the overview (a card for each place of the set), and the Sources tab (the documents and how they were
//! read). The places themselves are in the side panel, see [`crate::shell`]. The other tabs are in [`crate::materials`],
//! [`crate::study`] and [`crate::chat`].

use std::cell::Cell;
use std::rc::Rc;

use folio_core::wire::{SetDetail, SourceInfo};
use quench_ui::prelude::*;
use quench_ui::router::{link, use_router};

use crate::api::{self, spawn_local};
use crate::dialogs::layer;
use crate::state::{Dialog, Load, Shared, resource};
use crate::ui::{action, failure, icon_action, loading, muted, progress, status_badge};
use crate::util::{TABS, Tab, busy, count, set_url, shared_url};
use crate::{chat, materials, study};

/// Where a set's data comes from: the person's own library, or a link someone shared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    Own(String),
    Shared(String),
}

impl Scope {
    #[must_use]
    pub const fn editable(&self) -> bool {
        matches!(self, Self::Own(_))
    }

    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Own(s) | Self::Shared(s) => s,
        }
    }

    /// The address of a tab.
    #[must_use]
    pub fn tab_url(&self, tab: &str) -> String {
        match self {
            Self::Own(id) => set_url(id, tab),
            Self::Shared(token) => shared_url(token, tab),
        }
    }
}

/// Reads the set again while something in it is being made: `working` says whether something is.
pub fn keep_fresh(working: impl Fn() -> bool + 'static, sh: &Shared) {
    crate::state::poll(working, &sh.version);
}

fn header(d: &SetDetail, scope: &Scope, sh: &Shared) -> View {
    let info = &d.info;
    let meta = [
        count(info.sources, "source", "sources"),
        count(info.cards, "card", "cards"),
    ];
    let mut head = div().class("fo-head").child(
        div()
            .child(h1().text(info.title.clone()))
            .child(p().class("fui-muted").text(meta.join(" · "))),
    );
    if scope.editable() {
        let (id, title, description) = (
            info.id.clone(),
            info.title.clone(),
            info.description.clone(),
        );
        let open = sh.dialog.clone();
        let mut row = div().class("fo-actions");
        {
            let (open, id) = (open.clone(), id.clone());
            row = row.child(icon_action("Add documents", "plus", "primary", move || {
                open.set(Some(Dialog::AddDocs { set: id.clone() }));
            }));
        }
        {
            let (open, id, title, description) =
                (open.clone(), id.clone(), title.clone(), description.clone());
            row = row.child(icon_action("Rename", "pen", "secondary", move || {
                open.set(Some(Dialog::EditSet {
                    id: id.clone(),
                    title: title.clone(),
                    description: description.clone(),
                }));
            }));
        }
        {
            let (open, id, title) = (open.clone(), id.clone(), title.clone());
            row = row.child(icon_action("Share", "users", "secondary", move || {
                open.set(Some(Dialog::Share {
                    set: id.clone(),
                    title: title.clone(),
                }));
            }));
        }
        row = row.child(icon_action("Delete", "trash", "danger-soft", move || {
            open.set(Some(Dialog::DeleteSet {
                id: id.clone(),
                title: title.clone(),
            }));
        }));
        head = head.child(row);
    }
    head.into_view()
}

fn source_row(s: &SourceInfo, scope: &Scope, sh: &Shared) -> View {
    let mut line = div()
        .class("fo-source")
        .child(
            div()
                .class("fo-source-main")
                .child(span().class("fo-source-name").text(s.name.clone()))
                .child(span().class("fui-muted").text(match s.kind.as_str() {
                    "url" => " · web page".to_string(),
                    "text" => " · pasted text".to_string(),
                    _ => format!(" · {} KB", (s.size / 1024).max(1)),
                })),
        )
        .child(status_badge(&s.status));
    if s.status == "ready" {
        line = line.child(
            span()
                .class("fui-muted")
                .text(format!("{} characters", s.chars)),
        );
    }
    if !s.error.is_empty() && scope.editable() {
        line = line.child(div().class("error fo-source-error").text(s.error.clone()));
    }
    if scope.editable() {
        let (set, id, name, open, version) = (
            scope.id().to_string(),
            s.id.clone(),
            s.name.clone(),
            sh.dialog.clone(),
            sh.version.clone(),
        );
        let mut acts = div().class("fo-actions");
        if s.status == "failed" {
            let (set, id, version) = (set.clone(), id.clone(), version.clone());
            acts = acts.child(action("Try again", "secondary", move || {
                let (set, id, version) = (set.clone(), id.clone(), version.clone());
                spawn_local(async move {
                    if api::retry_source(set, id).await.is_ok() {
                        version.update(|n| *n += 1);
                    }
                });
            }));
        }
        acts = acts.child(action("Remove", "tertiary", move || {
            open.set(Some(Dialog::DeleteSource {
                set: set.clone(),
                id: id.clone(),
                name: name.clone(),
            }));
        }));
        line = line.child(acts);
    }
    line.into_view()
}

fn sources_tab(d: &SetDetail, scope: &Scope, sh: &Shared) -> View {
    if d.sources.is_empty() {
        return muted(if scope.editable() {
            "Add documents to begin. Everything else is made from your sources."
        } else {
            "This set has no sources."
        });
    }
    div()
        .class("fo-sources")
        .child(
            div()
                .class("fo-source-list")
                .children(d.sources.iter().map(|s| source_row(s, scope, sh))),
        )
        .into_view()
}

fn working(status: &str) -> bool {
    status == "queued" || status == "running"
}

/// How a place of the set stands, for its card on the overview.
fn standing(d: &SetDetail, scope: &Scope, tab: &Tab) -> View {
    let kind = if tab.address == "cards" {
        "flashcards"
    } else {
        tab.address
    };
    let made: Vec<_> = d.materials.iter().filter(|m| m.kind == kind).collect();
    if tab.address == "sources" {
        let line = if d.sources.is_empty() {
            "None yet".to_string()
        } else {
            count(d.info.sources, "document", "documents")
        };
        let reading = d
            .sources
            .iter()
            .any(|s| s.status == "queued" || s.status == "reading");
        return if reading {
            div()
                .child(span().class("fui-muted").text(line))
                .child(progress(0, "Reading the documents", ""))
                .into_view()
        } else {
            span().class("fui-muted").text(line).into_view()
        };
    }
    if let Some(m) = made.iter().find(|m| working(&m.status)) {
        return progress(m.progress, &m.step, "Waiting its turn");
    }
    if made.iter().any(|m| m.status == "failed") {
        return span().class("error").text("Could not be made").into_view();
    }
    let line = match tab.address {
        "study" if d.info.due > 0 => format!("{} due", count(d.info.due, "card", "cards")),
        "study" => "Nothing due".to_string(),
        "chat" | "exam" => String::new(),
        _ if made.is_empty() => (if scope.editable() {
            "Not made yet"
        } else {
            "Not in this set"
        })
        .to_string(),
        other => {
            let items: u32 = made.iter().map(|m| m.items).sum();
            match other {
                "cards" => count(items, "card", "cards"),
                "quiz" => count(items, "question", "questions"),
                "glossary" => count(items, "term", "terms"),
                "mindmap" => count(items, "node", "nodes"),
                "notes" => count(items, "section", "sections"),
                _ => "Ready".to_string(),
            }
        }
    };
    span().class("fui-muted").text(line).into_view()
}

/// What opening a set shows: a card for each of its places.
fn overview(d: &SetDetail, scope: &Scope, sh: &Shared, write: bool) -> View {
    let mut page = div().class("fo-overview");
    if !d.info.description.is_empty() {
        page = page.child(p().class("fo-lead").text(d.info.description.clone()));
    }
    if scope.editable() {
        let making = d.materials.iter().filter(|m| working(&m.status)).count();
        let (open, set) = (sh.dialog.clone(), scope.id().to_string());
        if d.sources.is_empty() {
            page = page.child(
                div()
                    .class("fo-start")
                    .child(h3().text("Start with your documents"))
                    .child(p().class("fui-muted").text("Add files, a web page or text. Folio reads them, then makes a summary, notes, flashcards, a quiz, a glossary and a mind map."))
                    .child(action("Add documents", "primary", move || open.set(Some(Dialog::AddDocs { set: set.clone() })))),
            );
        } else if making > 0 {
            let total = u32::try_from(d.materials.len().max(1)).unwrap_or(1);
            let done: u32 = d
                .materials
                .iter()
                .map(|m| if m.status == "ready" { 100 } else { m.progress })
                .sum();
            page = page.child(
                div()
                    .class("fo-start")
                    .child(h3().text("Making your study materials"))
                    .child(progress(
                        done / total,
                        "",
                        "Waiting for the documents to be read",
                    )),
            );
        } else {
            let (again, version, busy) = (
                scope.id().to_string(),
                sh.version.clone(),
                create_signal(false),
            );
            page = page.child(
                div()
                    .class("fo-actions fo-overview-actions")
                    .child(action("Regenerate everything", "secondary", move || {
                        if busy.get() {
                            return;
                        }
                        busy.set(true);
                        let (set, version, busy) = (again.clone(), version.clone(), busy.clone());
                        spawn_local(async move {
                            if api::generate_all(set).await.is_ok() {
                                version.update(|n| *n += 1);
                            }
                            busy.set(false);
                        });
                    }))
                    .child(action("Add documents", "tertiary", move || {
                        open.set(Some(Dialog::AddDocs { set: set.clone() }));
                    })),
            );
        }
    }
    let tiles = TABS
        .iter()
        .filter(|t| t.shown(scope.editable(), write))
        .map(|t| {
            link(&scope.tab_url(t.address))
                .class("fo-tile")
                .child(
                    span()
                        .class("fo-tile-icon")
                        .child(forge_shell::icon(t.icon)),
                )
                .child(
                    div()
                        .class("fo-tile-body")
                        .child(div().class("fo-tile-title").text(t.label.to_string()))
                        .child(
                            div()
                                .class("fo-tile-blurb fui-muted")
                                .text(t.blurb.to_string()),
                        )
                        .child(div().class("fo-tile-state").child(standing(d, scope, t))),
                )
                .into_view()
        });
    page.child(div().class("fo-tiles").children(tiles))
        .into_view()
}

/// The content of one tab.
fn content(d: &SetDetail, scope: &Scope, tab: &str, sh: &Shared, write: bool) -> View {
    match tab {
        "" => overview(d, scope, sh, write),
        "sources" => sources_tab(d, scope, sh),
        "chat" => chat::view(scope.id()),
        "study" => study::session(scope.id()),
        "exam" => crate::exam::set_exam(scope.id()),
        kind => materials::tab(d, scope, kind, sh),
    }
}

/// A set of the person's own, or one shared, on `tab`.
#[must_use]
pub fn page(scope: Scope, tab: String) -> View {
    let sh = Shared::new();
    let detail = resource(
        {
            let (v, scope) = (sh.version.clone(), scope.clone());
            move || (v.get(), scope.clone())
        },
        |(_, scope)| async move {
            match scope {
                Scope::Own(id) => api::set(id).await.map(|d| (d, None)),
                Scope::Shared(token) => api::shared(token)
                    .await
                    .map(|s| (s.detail.clone(), Some(s))),
            }
            .map_err(|e| e.message().to_string())
        },
    );
    keep_fresh(
        {
            let detail = detail.clone();
            move || matches!(detail.get(), Load::Ready((d, _)) if busy(&d))
        },
        &sh,
    );
    // What a closed dialog may have changed is read again; an empty set of the person's own opens the way to add documents.
    {
        let (dialog, version, first) = (
            sh.dialog.clone(),
            sh.version.clone(),
            Rc::new(Cell::new(true)),
        );
        create_effect(move || {
            let open = dialog.get().is_some();
            if !open && !first.replace(false) {
                version.update(|n| *n += 1);
            }
            first.set(false);
        });
    }
    if scope.editable() {
        let (dialog, detail, asked, id) = (
            sh.dialog.clone(),
            detail.clone(),
            Rc::new(Cell::new(false)),
            scope.id().to_string(),
        );
        create_effect(move || {
            if let Load::Ready((d, _)) = detail.get()
                && d.sources.is_empty()
                && d.materials.is_empty()
                && !asked.replace(true)
            {
                dialog.set(Some(Dialog::AddDocs { set: id.clone() }));
            }
        });
    }
    let writer = crate::state::writer();
    let (head_scope, tab_scope) = (scope.clone(), scope.clone());
    div()
        .class("fo-page")
        .child(layer(&sh))
        .child(View::dynamic(move || match detail.get() {
            Load::Loading => loading(),
            Load::Failed(e) => failure(&e),
            Load::Ready((d, shared)) => {
                let mut page = div().class("fo-set");
                if let Some(s) = shared {
                    page = page.child(shared_banner(&s));
                }
                page.child(header(&d, &head_scope, &sh))
                    .child(div().class("fo-tab-body").child(content(
                        &d,
                        &tab_scope,
                        &tab,
                        &sh,
                        writer.get(),
                    )))
                    .into_view()
            }
        }))
        .into_view()
}

/// The line above a shared set: whose it is, and the way to keep a copy.
fn shared_banner(s: &folio_core::wire::SharedSet) -> View {
    let (token, go) = (s.token.clone(), use_router());
    let mut line = div().class("fo-banner").child(span().text(if s.mine {
        "You shared this set. This is what others see.".to_string()
    } else {
        format!(
            "Shared by {}. You can read it here, or keep your own copy.",
            s.owner
        )
    }));
    if !s.mine {
        line = line.child(action("Copy to my library", "primary", move || {
            let (token, go) = (token.clone(), go.clone());
            spawn_local(async move {
                if let Ok(copied) = api::copy_shared(token).await {
                    go.navigate(&set_url(&copied.id, "sources"));
                }
            });
        }));
    }
    line.into_view()
}
