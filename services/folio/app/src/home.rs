//! The library: the person's sets, and the way to start another.

use folio_core::wire::SetInfo;
use quench_ui::prelude::*;
use quench_ui::router::link;

use crate::api::{list_sets, me};
use crate::dialogs::layer;
use crate::state::{Dialog, Load, Shared, resource};
use crate::ui::{failure, loading};
use crate::util::{count, set_url};

fn entry(s: &SetInfo) -> View {
    let meta = [
        count(s.sources, "source", "sources"),
        count(s.cards, "card", "cards"),
    ];
    let mut body = div()
        .class("fui-link-card-body")
        .child(div().class("fui-link-card-title").text(s.title.clone()))
        .child(div().class("fui-link-card-desc").text(meta.join(" · ")));
    if !s.description.is_empty() {
        body = body.child(div().class("fo-set-desc").text(s.description.clone()));
    }
    let mut card = div().class("fo-set-card").child(
        link(&set_url(&s.id, "sources"))
            .class("fui-link-card fui-link-card-stack")
            .child(
                span()
                    .class("fui-link-card-icon")
                    .child(forge_shell::icon("layers")),
            )
            .child(body)
            .child(
                span()
                    .class("fui-link-card-arrow")
                    .child(forge_shell::icon("arrow-right")),
            ),
    );
    if s.due > 0 {
        card = card.child(
            link(&set_url(&s.id, "study"))
                .class("fo-due")
                .text(format!("{} to study today", count(s.due, "card", "cards"))),
        );
    }
    card.into_view()
}

#[must_use]
pub fn home() -> View {
    let sh = Shared::new();
    let sets = resource(
        {
            let v = sh.version.clone();
            move || v.get()
        },
        |_| async { list_sets().await.map_err(|e| e.message().to_string()) },
    );
    let who = resource(
        || (),
        |()| async { me().await.map_err(|e| e.message().to_string()) },
    );
    let open = sh.dialog.clone();
    div()
        .class("fo-page")
        .child(
            div()
                .class("fo-head")
                .child(h1().text("Library"))
                .child(View::dynamic(move || match who.get() {
                    Load::Ready(m) if m.write => {
                        let open = open.clone();
                        button()
                            .class("fui-btn fui-btn-primary")
                            .child(forge_shell::icon("plus"))
                            .child(span().text("New set"))
                            .on_click(move || open.set(Some(Dialog::NewSet)))
                            .into_view()
                    }
                    _ => View::Empty,
                })),
        )
        .child(p().class("fui-muted").text("A set holds your documents and what Folio makes from them: summaries, notes, flashcards, quizzes and more."))
        .child(layer(&sh))
        .child(View::dynamic(move || match sets.get() {
            Load::Loading => loading(),
            Load::Failed(e) => failure(&e),
            Load::Ready(list) if list.is_empty() => p()
                .class("fo-empty")
                .text("No sets yet. Create one, then add a document to it.")
                .into_view(),
            Load::Ready(list) => div().class("fui-card-grid").children(list.iter().map(entry)).into_view(),
        }))
        .into_view()
}
