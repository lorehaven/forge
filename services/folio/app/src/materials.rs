//! The tabs that show what was made: summary, notes, flashcards, quizzes, glossary and the mind map.

use folio_core::content::{MindNode, Notes, Summary, Term};
use folio_core::mindmap;
use folio_core::wire::{CardView, MaterialInfo, QuestionView, SetDetail, kind_label};
use quench_ui::prelude::*;
use quench_ui::router::{link, use_router};

use crate::api::{self, spawn_local};
use crate::set::Scope;
use crate::state::{Dialog, Load, Shared, resource};
use crate::ui::{action, failure, loading, muted, progress, status_badge};
use crate::util::{attempt_url, count, day_of, set_url};

/// The kind a tab shows.
fn kind_of(tab: &str) -> &str {
    if tab == "cards" { "flashcards" } else { tab }
}

async fn body_of<T: quench_serde::Deserialize>(scope: Scope, id: String) -> Result<T, String> {
    let m = match scope {
        Scope::Own(set) => api::material(set, id).await,
        Scope::Shared(token) => api::shared_material(token, id).await,
    }
    .map_err(|e| e.message().to_string())?;
    quench_serde::json::from_str(&m.body)
        .map_err(|e| format!("The material could not be read: {e}"))
}

fn points(list: &[String]) -> View {
    element("ul")
        .class("fo-points")
        .children(list.iter().map(|p| li().text(p.clone()).into_view()))
        .into_view()
}

fn summary(scope: Scope, id: String, sh: &Shared) -> View {
    let data = resource(
        {
            let v = sh.version.clone();
            move || v.get()
        },
        move |_| body_of::<Summary>(scope.clone(), id.clone()),
    );
    View::dynamic(move || match data.get() {
        Load::Loading => loading(),
        Load::Failed(e) => failure(&e),
        Load::Ready(s) => div()
            .class("fo-doc")
            .child(p().class("fo-lead").text(s.overview))
            .child(points(&s.points))
            .into_view(),
    })
}

fn notes(scope: Scope, id: String, sh: &Shared) -> View {
    let data = resource(
        {
            let v = sh.version.clone();
            move || v.get()
        },
        move |_| body_of::<Notes>(scope.clone(), id.clone()),
    );
    View::dynamic(move || match data.get() {
        Load::Loading => loading(),
        Load::Failed(e) => failure(&e),
        Load::Ready(n) => div()
            .class("fo-doc")
            .children(n.sections.iter().map(|s| {
                div()
                    .child(h3().text(s.heading.clone()))
                    .child(points(&s.points))
                    .into_view()
            }))
            .into_view(),
    })
}

fn glossary(scope: Scope, id: String, sh: &Shared) -> View {
    let data = resource(
        {
            let v = sh.version.clone();
            move || v.get()
        },
        move |_| body_of::<Vec<Term>>(scope.clone(), id.clone()),
    );
    View::dynamic(move || match data.get() {
        Load::Loading => loading(),
        Load::Failed(e) => failure(&e),
        Load::Ready(terms) => element("dl")
            .class("fo-glossary")
            .children(terms.iter().flat_map(|t| {
                [
                    element("dt").text(t.term.clone()).into_view(),
                    element("dd").text(t.definition.clone()).into_view(),
                ]
            }))
            .into_view(),
    })
}

/// The map as boxes placed on a canvas, with a line for each branch.
fn mind_map(root: &MindNode) -> View {
    let layout = mindmap::layout(root);
    let mut canvas = div()
        .class("fo-map")
        .css("width", {
            let w = layout.width;
            move || format!("{w:.0}px")
        })
        .css("height", {
            let h = layout.height;
            move || format!("{h:.0}px")
        });
    for &(parent, child) in &layout.edges {
        let (p, c) = (&layout.nodes[parent], &layout.nodes[child]);
        let (x1, y1, x2, y2) = (p.x + p.w, p.y + p.h / 2.0, c.x, c.y + c.h / 2.0);
        let (dx, dy) = (x2 - x1, y2 - y1);
        let (length, angle) = (dx.hypot(dy), dy.atan2(dx).to_degrees());
        canvas = canvas.child(
            div()
                .class(format!("fo-edge fo-b{}", c.branch % 6))
                .css("left", move || format!("{x1:.1}px"))
                .css("top", move || format!("{y1:.1}px"))
                .css("width", move || format!("{length:.1}px"))
                .css("transform", move || format!("rotate({angle:.2}deg)")),
        );
    }
    for n in &layout.nodes {
        let (x, y, w, h) = (n.x, n.y, n.w, n.h);
        canvas = canvas.child(
            div()
                .class(format!(
                    "fo-node fo-b{} fo-d{}",
                    n.branch % 6,
                    n.depth.min(3)
                ))
                .css("left", move || format!("{x:.1}px"))
                .css("top", move || format!("{y:.1}px"))
                .css("width", move || format!("{w:.1}px"))
                .css("height", move || format!("{h:.1}px"))
                .text(n.label.clone()),
        );
    }
    div().class("fo-map-scroll").child(canvas).into_view()
}

fn mind(scope: Scope, id: String, sh: &Shared) -> View {
    let data = resource(
        {
            let v = sh.version.clone();
            move || v.get()
        },
        move |_| body_of::<MindNode>(scope.clone(), id.clone()),
    );
    View::dynamic(move || match data.get() {
        Load::Loading => loading(),
        Load::Failed(e) => failure(&e),
        Load::Ready(root) => mind_map(&root),
    })
}

fn question(i: usize, q: &QuestionView) -> View {
    let answer = q.answer.clone().unwrap_or_default();
    let mut body = div().class("fo-question").child(
        div()
            .class("fo-q-head")
            .child(span().class("fo-q-n").text(format!("{}.", i + 1)))
            .child(span().text(q.question.clone()))
            .child(span().class("fo-badge").text(q.kind.label())),
    );
    if !q.choices.is_empty() {
        body = body.child(element("ol").class("fo-choices").children(
            q.choices.iter().enumerate().map(|(n, c)| {
                let right = answer == n.to_string();
                li().class(if right { "fo-right" } else { "" })
                    .text(c.clone())
                    .into_view()
            }),
        ));
    } else if !answer.is_empty() {
        body = body.child(p().class("fo-right").text(format!("Answer: {answer}")));
    }
    if let Some(e) = &q.explanation
        && !e.is_empty()
    {
        body = body.child(p().class("fui-muted").text(e.clone()));
    }
    body.into_view()
}

fn quiz(scope: Scope, m: &MaterialInfo, sh: &Shared) -> View {
    let id = m.id.clone();
    let data = {
        let (scope, id) = (scope.clone(), id.clone());
        resource(
            {
                let v = sh.version.clone();
                move || v.get()
            },
            move |_| {
                let (scope, id) = (scope.clone(), id.clone());
                async move {
                    match scope {
                        Scope::Own(set) => api::questions(set, id).await,
                        Scope::Shared(token) => api::shared_questions(token, id).await,
                    }
                    .map_err(|e| e.message().to_string())
                }
            },
        )
    };
    let mut page = div();
    if let Scope::Own(set) = &scope {
        let (set, id, go) = (set.clone(), id.clone(), use_router());
        page = page.child(div().class("fo-actions").child(action(
            "Start the quiz",
            "primary",
            move || {
                let (set, id, go) = (set.clone(), id.clone(), go.clone());
                spawn_local(async move {
                    if let Ok(a) = api::start_quiz(set, id).await {
                        go.navigate(&attempt_url(&a.id));
                    }
                });
            },
        )));
    }
    page.child(View::dynamic(move || match data.get() {
        Load::Loading => loading(),
        Load::Failed(e) => failure(&e),
        Load::Ready(qs) => div()
            .class("fo-questions")
            .children(qs.iter().enumerate().map(|(i, q)| question(i, q)))
            .into_view(),
    }))
    .into_view()
}

fn card_row(c: &CardView, scope: &Scope, sh: &Shared) -> View {
    let mut row = div()
        .class("fo-card-row")
        .child(div().class("fo-card-front").text(c.front.clone()))
        .child(div().class("fo-card-back").text(c.back.clone()));
    let mut meta = Vec::new();
    if !c.source.is_empty() {
        meta.push(if c.locator.is_empty() {
            c.source.clone()
        } else {
            format!("{} · {}", c.source, c.locator)
        });
    }
    if scope.editable() {
        meta.push(if c.reps == 0 && c.lapses == 0 {
            "new".to_string()
        } else {
            format!("next {}", day_of(&c.due))
        });
    }
    row = row.child(div().class("fui-muted fo-card-meta").text(meta.join(" · ")));
    if scope.editable() {
        let (id, front, back, open) = (
            c.id.clone(),
            c.front.clone(),
            c.back.clone(),
            sh.dialog.clone(),
        );
        let (id2, open2) = (c.id.clone(), sh.dialog.clone());
        row = row.child(
            div()
                .class("fo-actions")
                .child(action("Edit", "tertiary", move || {
                    open.set(Some(Dialog::EditCard {
                        id: id.clone(),
                        front: front.clone(),
                        back: back.clone(),
                    }));
                }))
                .child(action("Delete", "tertiary", move || {
                    open2.set(Some(Dialog::DeleteCard { id: id2.clone() }));
                })),
        );
    }
    row.into_view()
}

fn cards(scope: &Scope, sh: &Shared) -> View {
    let data = {
        let scope = scope.clone();
        resource(
            {
                let v = sh.version.clone();
                move || v.get()
            },
            move |_| {
                let scope = scope.clone();
                async move {
                    match scope {
                        Scope::Own(set) => api::cards(set).await,
                        Scope::Shared(token) => api::shared_cards(token).await,
                    }
                    .map_err(|e| e.message().to_string())
                }
            },
        )
    };
    let (scope, sh) = (scope.clone(), sh.clone());
    let mut top = div().class("fo-actions");
    if let Scope::Own(set) = &scope {
        let (study, add, set2) = (set_url(set, "study"), sh.dialog.clone(), set.clone());
        top = top
            .child(
                link(&study)
                    .class("fui-btn fui-btn-primary fui-btn-sm")
                    .text("Study"),
            )
            .child(action("Add a card", "secondary", move || {
                add.set(Some(Dialog::AddCard { set: set2.clone() }));
            }));
    }
    div()
        .child(top)
        .child(View::dynamic(move || match data.get() {
            Load::Loading => loading(),
            Load::Failed(e) => failure(&e),
            Load::Ready(list) if list.is_empty() => muted("No cards yet."),
            Load::Ready(list) => div()
                .class("fo-cards")
                .children(list.iter().map(|c| card_row(c, &scope, &sh)))
                .into_view(),
        }))
        .into_view()
}

fn material(m: &MaterialInfo, scope: &Scope, sh: &Shared) -> View {
    let mut head = div()
        .class("fo-mat-head")
        .child(status_badge(&m.status))
        .child(span().class("fui-muted").text(format!(
            "{} · {}",
            count(m.items, "item", "items"),
            day_of(&m.updated)
        )));
    if m.dropped > 0 {
        head = head.child(span().class("fui-muted").text(format!(
            " · {} left out: the sources did not back them",
            count(m.dropped, "item", "items")
        )));
    }
    if let Scope::Own(set) = scope {
        let busy = m.status == "queued" || m.status == "running";
        let (set1, id1, version) = (set.clone(), m.id.clone(), sh.version.clone());
        let (set2, id2, title, open) = (
            set.clone(),
            m.id.clone(),
            m.title.clone(),
            sh.dialog.clone(),
        );
        let mut acts = div().class("fo-actions");
        if !busy {
            acts = acts.child(action("Regenerate", "tertiary", move || {
                let (set, id, version) = (set1.clone(), id1.clone(), version.clone());
                spawn_local(async move {
                    if api::regenerate(set, id).await.is_ok() {
                        version.update(|n| *n += 1);
                    }
                });
            }));
        }
        acts = acts.child(action("Delete", "tertiary", move || {
            open.set(Some(Dialog::DeleteMaterial {
                set: set2.clone(),
                id: id2.clone(),
                title: title.clone(),
            }));
        }));
        head = head.child(acts);
    }
    let mut out = div().class("fo-material").child(head);
    out = match m.status.as_str() {
        "failed" => out.child(p().class("error").text(m.error.clone())),
        "ready" => out.child(match m.kind.as_str() {
            "summary" => summary(scope.clone(), m.id.clone(), sh),
            "notes" => notes(scope.clone(), m.id.clone(), sh),
            "glossary" => glossary(scope.clone(), m.id.clone(), sh),
            "mindmap" => mind(scope.clone(), m.id.clone(), sh),
            "quiz" => quiz(scope.clone(), m, sh),
            _ => View::Empty,
        }),
        _ => out.child(progress(m.progress, &m.step, "Waiting its turn")),
    };
    out.into_view()
}

/// The tab of a kind of material.
#[must_use]
pub fn tab(d: &SetDetail, scope: &Scope, tab: &str, sh: &Shared) -> View {
    let kind = kind_of(tab);
    let label = kind_label(kind);
    let made: Vec<&MaterialInfo> = d.materials.iter().filter(|m| m.kind == kind).collect();
    let mut page = div().class("fo-materials");
    if made.is_empty() {
        let usable = d.sources.iter().any(|s| s.status != "failed");
        let line = if !scope.editable() {
            format!("This set has no {} yet.", label.to_lowercase())
        } else if usable {
            format!(
                "There is no {} yet. Generate the study materials from your documents.",
                label.to_lowercase()
            )
        } else {
            "Add documents first. Everything is made from them.".to_string()
        };
        let mut empty = div().class("fo-empty").child(p().text(line));
        if let Scope::Own(set) = scope {
            let (open, set, version) = (sh.dialog.clone(), set.clone(), sh.version.clone());
            empty = empty.child(if usable {
                action("Generate study materials", "primary", move || {
                    let (set, version) = (set.clone(), version.clone());
                    spawn_local(async move {
                        if api::generate_all(set).await.is_ok() {
                            version.update(|n| *n += 1);
                        }
                    });
                })
            } else {
                action("Add documents", "primary", move || {
                    open.set(Some(Dialog::AddDocs { set: set.clone() }));
                })
            });
        }
        page = page.child(empty);
    }
    for m in &made {
        page = page.child(material(m, scope, sh));
    }
    if kind == "flashcards" {
        page = page.child(cards(scope, sh));
    }
    page.into_view()
}
