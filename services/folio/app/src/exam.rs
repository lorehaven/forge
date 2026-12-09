//! A set's exams: start one (on the set, and on others if wanted), and the attempts at the set so far.

use folio_core::wire::ExamForm;
use quench_ui::prelude::*;
use quench_ui::router::{link, use_router};

use crate::api::{self, spawn_local};
use crate::state::{Load, resource};
use crate::ui::{Errors, action, check, errors_of, failure, loading, muted, number};
use crate::util::{attempt_url, day_of};

fn exam_form(preselect: &str) -> View {
    let sets = resource(
        || (),
        |()| async { api::list_sets().await.map_err(|e| e.message().to_string()) },
    );
    let chosen = create_signal(Vec::<String>::new());
    let (amount, timed) = (
        create_signal("20".to_string()),
        create_signal("30".to_string()),
    );
    let weak = create_signal(false);
    let errors: Errors = create_signal(Vec::new());
    let busy = create_signal(false);
    let go = use_router();
    let start = {
        let (chosen, amount, timed, weak, errors, busy) = (
            chosen.clone(),
            amount.clone(),
            timed.clone(),
            weak.clone(),
            errors.clone(),
            busy.clone(),
        );
        move || {
            if busy.get() {
                return;
            }
            busy.set(true);
            errors.set(Vec::new());
            let form = ExamForm {
                sets: chosen.get(),
                count: amount.get().trim().parse().unwrap_or(0),
                minutes: timed.get().trim().parse().unwrap_or(0),
                focus_weak: weak.get(),
            };
            let (errors, busy, go) = (errors.clone(), busy.clone(), go.clone());
            spawn_local(async move {
                match api::start_exam(form).await {
                    Ok(a) => go.navigate(&attempt_url(&a.id)),
                    Err(e) => errors.set(errors_of(&e)),
                }
                busy.set(false);
            });
        }
    };
    let preselect = preselect.to_string();
    let list = {
        let chosen = chosen.clone();
        View::dynamic(move || match sets.get() {
            Load::Loading => loading(),
            Load::Failed(e) => failure(&e),
            Load::Ready(list) => div()
                .class("fo-pick")
                .children(list.iter().map(|s| {
                    let (id, chosen) = (s.id.clone(), chosen.clone());
                    let on = create_signal(id == preselect);
                    {
                        let on = on.clone();
                        create_effect(move || {
                            let yes = on.get();
                            chosen.update(|c| {
                                c.retain(|x| *x != id);
                                if yes {
                                    c.push(id.clone());
                                }
                            });
                        });
                    }
                    check(&s.title, &on)
                }))
                .into_view(),
        })
    };
    div()
        .class("fo-exam-form")
        .child(h2().text("New exam"))
        .child(p().class("fui-muted").text("The questions are written from the documents when you start, so each exam is new. Tick other sets to take a joint exam. Answers are shown at the end."))
        .child(list)
        .child(number("Questions", &amount, &errors, "count", "3 to 100"))
        .child(number("Minutes", &timed, &errors, "minutes", "0 for no time limit"))
        .child(check("Ask more about the topics I got wrong", &weak))
        .child(crate::ui::error_view(&errors, "sets"))
        .child(crate::ui::error_view(&errors, ""))
        .child(action("Write the exam", "primary", start))
        .into_view()
}

fn history(set: &str) -> View {
    let set = set.to_string();
    let data = resource(
        || (),
        |()| async { api::attempts().await.map_err(|e| e.message().to_string()) },
    );
    div()
        .class("fo-history")
        .child(h2().text("Taken so far"))
        .child(View::dynamic(move || match data.get() {
            Load::Loading => loading(),
            Load::Failed(e) => failure(&e),
            Load::Ready(list) => {
                let list: Vec<_> = list.into_iter().filter(|a| a.set_id == set).collect();
                if list.is_empty() {
                    return muted("Nothing yet.");
                }
                div()
                    .children(list.iter().map(|a| {
                        let score = match a.status.as_str() {
                            "queued" | "running" => "being written".to_string(),
                            "failed" => "could not be written".to_string(),
                            _ if a.open => "in progress".to_string(),
                            _ => format!("{} / {}", a.correct, a.total),
                        };
                        div()
                            .class("fo-attempt")
                            .child(
                                link(&attempt_url(&a.id))
                                    .class("fui-link")
                                    .text(a.title.clone()),
                            )
                            .child(span().class("fui-muted").text(format!(
                                "{} · {}",
                                day_of(&a.finished),
                                score
                            )))
                            .into_view()
                    }))
                    .into_view()
            }
        }))
        .into_view()
}

/// The Exam tab of a set: start an exam on it (and on others, if wanted), and the attempts at it so far. Writing an exam
/// takes the `write` grant, so a reader sees the attempts and a line saying why there is no form.
#[must_use]
pub fn set_exam(set: &str) -> View {
    let who = resource(
        || (),
        |()| async { api::me().await.map_err(|e| e.message().to_string()) },
    );
    let preselect = set.to_string();
    div()
        .class("fo-exams-tab")
        .child(View::dynamic(move || match who.get() {
            Load::Loading => loading(),
            Load::Failed(e) => failure(&e),
            Load::Ready(m) if m.write => exam_form(&preselect),
            Load::Ready(_) => muted("You may look at what is here, but writing a new exam needs permission to make materials."),
        }))
        .child(history(set))
        .into_view()
}
