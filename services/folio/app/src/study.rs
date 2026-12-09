//! Learning: the flashcard session, the quiz and exam runner, and the report that follows.

use std::cell::Cell;
use std::rc::Rc;

use folio_core::content::Kind;
use folio_core::schedule::{self, Grade, State};
use folio_core::wire::{
    AnswerForm, AttemptView, CardView, MarkForm, QuestionView, Report, ReviewItem, Verdict,
};
use quench_ui::prelude::*;
use quench_ui::router::link;

use crate::api::{self, spawn_local};
use crate::state::{Load, resource};
use crate::ui::{action, failure, loading, muted};
use crate::util::{clock, count, home_url, set_url};

// ---------------------------------------------------------------------------------------------
// Flashcards
// ---------------------------------------------------------------------------------------------

const fn state_of(c: &CardView) -> State {
    State {
        ease: c.ease,
        interval: c.interval,
        reps: c.reps,
        lapses: c.lapses,
    }
}

fn grade_button(c: &CardView, grade: Grade, next: impl Fn() + 'static) -> View {
    let id = c.id.clone();
    let hint = schedule::preview(state_of(c), grade);
    button()
        .attr("type", "button")
        .class(format!("fui-btn fo-grade fo-grade-{}", grade.number()))
        .child(span().text(grade.label()))
        .child(span().class("fo-hint").text(hint))
        .on_click(move || {
            let id = id.clone();
            spawn_local(async move {
                let _ = api::review_card(id, grade.number()).await;
            });
            next();
        })
        .into_view()
}

/// The cards due now, one at a time: the front, then the back and the four ways to say how it went.
#[must_use]
pub fn session(set: &str) -> View {
    let again = create_signal(0_u32);
    let queue = {
        let (set, again) = (set.to_string(), again.clone());
        resource(
            move || again.get(),
            move |_| {
                let set = set.clone();
                async move {
                    api::study_queue(set)
                        .await
                        .map_err(|e| e.message().to_string())
                }
            },
        )
    };
    let (at, shown, done) = (
        create_signal(0_usize),
        create_signal(false),
        create_signal(0_u32),
    );
    let set = set.to_string();
    View::dynamic(move || match queue.get() {
        Load::Loading => loading(),
        Load::Failed(e) => failure(&e),
        Load::Ready(q) => {
            let (index, total) = (at.get(), q.cards.len());
            let Some(card) = q.cards.get(index).cloned() else {
                return finished(&set, done.get(), q.more, &again, &at, &shown, &done);
            };
            let (reveal, flip) = (shown.clone(), shown.clone());
            let advance = {
                let (at, shown, done) = (at.clone(), shown.clone(), done.clone());
                move || {
                    shown.set(false);
                    at.update(|n| *n += 1);
                    done.update(|n| *n += 1);
                }
            };
            let mut face = div()
                .class("fo-flash")
                .child(div().class("fo-flash-count fui-muted").text(format!(
                    "{} of {}",
                    index + 1,
                    total
                )))
                .child(div().class("fo-flash-front").text(card.front.clone()));
            if shown.get() {
                face = face
                    .child(div().class("fo-flash-back").text(card.back.clone()))
                    .child(
                        div().class("fo-grades").children(
                            [Grade::Again, Grade::Hard, Grade::Good, Grade::Easy]
                                .into_iter()
                                .map(|g| grade_button(&card, g, advance.clone())),
                        ),
                    );
                if !card.source.is_empty() {
                    face = face.child(
                        div()
                            .class("fui-muted")
                            .text(format!("From {} {}", card.source, card.locator)),
                    );
                }
            } else {
                face = face.child(
                    button()
                        .class("fui-btn fui-btn-primary")
                        .text("Show answer")
                        .on_click(move || reveal.set(true)),
                );
            }
            let _ = flip;
            face.into_view()
        }
    })
}

fn finished(
    set: &str,
    reviewed: u32,
    more: u32,
    again: &Signal<u32>,
    at: &Signal<usize>,
    shown: &Signal<bool>,
    done: &Signal<u32>,
) -> View {
    let mut page = div().class("fo-flash fo-done");
    page = if reviewed == 0 {
        page.child(h2().text("Nothing to study right now"))
            .child(muted(
                "Every card is scheduled for later. Come back tomorrow.",
            ))
    } else {
        page.child(h2().text("Done for now"))
            .child(p().text(format!(
                "You went through {}.",
                count(reviewed, "card", "cards")
            )))
    };
    if more > 0 {
        let (again, at, shown, done) = (again.clone(), at.clone(), shown.clone(), done.clone());
        page = page.child(action(
            &format!("{more} more are waiting: go on"),
            "primary",
            move || {
                at.set(0);
                shown.set(false);
                done.set(0);
                again.update(|n| *n += 1);
            },
        ));
    }
    page.child(
        link(&set_url(set, "cards"))
            .class("fui-link")
            .text("Back to the flashcards"),
    )
    .into_view()
}

// ---------------------------------------------------------------------------------------------
// Quizzes and exams
// ---------------------------------------------------------------------------------------------

/// What a person has given for a question so far, and what the quiz said about it.
#[derive(Clone, Default)]
struct Given {
    value: Option<String>,
    verdict: Option<Verdict>,
}

fn answers_of(a: &AttemptView) -> Vec<Given> {
    let mut out = vec![Given::default(); a.questions.len()];
    for r in &a.answers {
        if let Some(slot) = out.get_mut(r.position as usize) {
            slot.value = Some(r.given.clone());
        }
    }
    out
}

fn choice_buttons(
    q: &QuestionView,
    current: Option<String>,
    locked: bool,
    pick: impl Fn(String) + Clone + 'static,
) -> View {
    let options: Vec<(String, String)> = match q.kind {
        Kind::TrueFalse => vec![
            ("true".into(), "True".into()),
            ("false".into(), "False".into()),
        ],
        _ => q
            .choices
            .iter()
            .enumerate()
            .map(|(i, c)| (i.to_string(), c.clone()))
            .collect(),
    };
    div()
        .class("fo-options")
        .children(options.into_iter().map(|(value, label)| {
            let on = current.as_deref() == Some(value.as_str());
            let pick = pick.clone();
            button()
                .attr("type", "button")
                .class(if on {
                    "fo-option fo-picked"
                } else {
                    "fo-option"
                })
                .attr_bool("disabled", move || locked)
                .text(label)
                .on_click(move || pick(value.clone()))
                .into_view()
        }))
        .into_view()
}

/// The runner of a quiz or exam in progress.
fn runner(a: AttemptView, reload: Signal<u32>) -> View {
    let exam = a.mode == "exam";
    let (id, limit, base) = (a.id.clone(), a.limit, a.used);
    let questions = Rc::new(a.questions.clone());
    let given = create_signal(answers_of(&a));
    let at = create_signal(a.answers.len().min(questions.len().saturating_sub(1)));
    let typed = create_signal(String::new());
    let elapsed = create_signal(0_u32);
    let over = Rc::new(Cell::new(false));

    let finish = {
        let (id, elapsed) = (id.clone(), elapsed.clone());
        move || {
            let (id, reload, used) = (id.clone(), reload.clone(), base + elapsed.get());
            spawn_local(async move {
                if api::finish(id, used).await.is_ok() {
                    reload.update(|n| *n += 1);
                }
            });
        }
    };

    // The clock: counts up, and in a timed exam ends it when the time is gone.
    {
        let (elapsed, over, finish) = (elapsed.clone(), over.clone(), finish.clone());
        spawn_local(async move {
            loop {
                api::sleep(1000).await;
                if over.get() {
                    break;
                }
                elapsed.update(|n| *n += 1);
                if limit > 0 && base + elapsed.get() >= limit {
                    over.set(true);
                    finish();
                    break;
                }
            }
        });
    }

    let submit = {
        let (id, given, elapsed) = (id.clone(), given.clone(), elapsed.clone());
        move |position: usize, value: String| {
            given.update(|g| g[position].value = Some(value.clone()));
            let (id, given, used) = (id.clone(), given.clone(), base + elapsed.get());
            spawn_local(async move {
                let form = AnswerForm {
                    position: position as u32,
                    given: value,
                    correct: None,
                    used,
                };
                if let Ok(v) = api::answer(id, form).await
                    && !exam
                {
                    given.update(|g| g[position].verdict = Some(v));
                }
            });
        }
    };

    let questions_view = questions.clone();
    View::dynamic(move || {
        let i = at.get();
        let q = &questions_view[i];
        let now = given.get()[i].clone();
        let locked = !exam && now.verdict.is_some();
        let mut card = div()
            .class("fo-runner")
            .child(
                div()
                    .class("fo-run-head")
                    .child(span().text(format!("Question {} of {}", i + 1, questions_view.len())))
                    .child(span().class("fo-badge").text(q.kind.label()))
                    .child(span().class("fo-clock").text_fn({
                        let elapsed = elapsed.clone();
                        move || {
                            if limit > 0 {
                                clock(limit.saturating_sub(base + elapsed.get()))
                            } else {
                                clock(base + elapsed.get())
                            }
                        }
                    })),
            )
            .child(h2().class("fo-q").text(q.question.clone()));
        if q.kind == Kind::Short {
            let (write, read) = (typed.clone(), typed.clone());
            if now.value.is_none() || exam {
                card = card.child(
                    element("textarea")
                        .class("fui-textarea")
                        .attr("rows", "4")
                        .attr_fn("value", move || read.get())
                        .on_input(move |v| write.set(v.to_string())),
                );
                if !exam {
                    let (submit, typed) = (submit.clone(), typed.clone());
                    card = card.child(action("Check my answer", "primary", move || {
                        submit(i, typed.get());
                    }));
                }
            }
        } else {
            let submit = submit.clone();
            card = card.child(choice_buttons(q, now.value.clone(), locked, move |v| {
                submit(i, v);
            }));
        }
        if let Some(v) = &now.verdict {
            let (class, line) = match v.correct {
                Some(true) => ("fo-verdict fo-right", "Correct".to_string()),
                Some(false) => (
                    "fo-verdict fo-wrong",
                    format!("Not quite. The answer: {}", v.answer),
                ),
                None => ("fo-verdict", format!("A good answer: {}", v.answer)),
            };
            let mut box_ = div().class(class).child(p().text(line));
            if !v.explanation.is_empty() {
                box_ = box_.child(p().class("fui-muted").text(v.explanation.clone()));
            }
            if !v.feedback.is_empty() {
                box_ = box_.child(p().class("fui-muted").text(v.feedback.clone()));
            }
            if v.correct.is_none() || !v.feedback.is_empty() {
                let (id, given) = (id.clone(), given.clone());
                let mark = move |right: bool| {
                    let (id, given) = (id.clone(), given.clone());
                    spawn_local(async move {
                        if api::mark(
                            id,
                            MarkForm {
                                position: i as u32,
                                correct: right,
                            },
                        )
                        .await
                        .is_ok()
                        {
                            given.update(|g| {
                                if let Some(v) = g[i].verdict.as_mut() {
                                    v.correct = Some(right);
                                }
                            });
                        }
                    });
                };
                let (yes, no) = (mark.clone(), mark);
                let mut actions = div().class("fo-actions");
                // The model marked it: the student can overrule it, the other way only.
                if v.correct != Some(true) {
                    actions = actions.child(action("I had it", "secondary", move || yes(true)));
                }
                if v.correct != Some(false) {
                    actions = actions.child(action("I missed it", "secondary", move || no(false)));
                }
                box_ = box_.child(actions);
            }
            card = card.child(box_);
        }
        let last = i + 1 == questions_view.len();
        let kind_here = q.kind;
        let (prev, next, done, submit_next, typed_next) = (
            at.clone(),
            at.clone(),
            finish.clone(),
            submit.clone(),
            typed.clone(),
        );
        let mut nav = div().class("fo-actions");
        if exam && i > 0 {
            let (prev, typed, given) = (prev, typed.clone(), given.clone());
            nav = nav.child(action("Previous", "secondary", move || {
                prev.set(i - 1);
                typed.set(given.get()[i - 1].value.clone().unwrap_or_default());
            }));
        }
        let (typed_move, given_move) = (typed.clone(), given.clone());
        if !last {
            nav = nav.child(action(
                if exam { "Next" } else { "Next question" },
                "primary",
                move || {
                    if exam && kind_here == Kind::Short && !typed_next.get().is_empty() {
                        submit_next(i, typed_next.get());
                    }
                    next.set(i + 1);
                    typed_move.set(given_move.get()[i + 1].value.clone().unwrap_or_default());
                },
            ));
        }
        if last || exam {
            let (typed_last, submit_last, questions_last) =
                (typed.clone(), submit.clone(), Rc::clone(&questions_view));
            nav = nav.child(action(
                if exam { "Finish the exam" } else { "Finish" },
                if last { "primary" } else { "secondary" },
                move || {
                    if exam && questions_last[i].kind == Kind::Short && !typed_last.get().is_empty()
                    {
                        submit_last(i, typed_last.get());
                    }
                    done();
                },
            ));
        }
        card.child(nav).into_view()
    })
}

// ---------------------------------------------------------------------------------------------
// The report
// ---------------------------------------------------------------------------------------------

fn percent(correct: u32, total: u32) -> u32 {
    (correct * 100).checked_div(total).unwrap_or(0)
}

fn review_item(item: &ReviewItem, id: &str, again: &Signal<u32>) -> View {
    let q = &item.question;
    let (class, mark) = match item.correct {
        Some(true) => ("fo-item fo-right", "✓"),
        Some(false) => ("fo-item fo-wrong", "✗"),
        None => ("fo-item", "?"),
    };
    let shown = |v: &str| -> String {
        match q.kind {
            Kind::Choice => v
                .parse::<usize>()
                .ok()
                .and_then(|n| q.choices.get(n).cloned())
                .unwrap_or_else(|| v.to_string()),
            Kind::TrueFalse => {
                if v == "true" {
                    "True".into()
                } else if v == "false" {
                    "False".into()
                } else {
                    v.to_string()
                }
            }
            Kind::Short => v.to_string(),
        }
    };
    let answer = q.answer.clone().unwrap_or_default();
    let mut row = div()
        .class(class)
        .child(
            div()
                .class("fo-q-head")
                .child(span().class("fo-mark").text(mark))
                .child(span().text(format!("{}. {}", item.position + 1, q.question))),
        )
        .child(
            p().child(span().class("fui-muted").text("Your answer: "))
                .text(if item.given.is_empty() {
                    "(none)".to_string()
                } else {
                    shown(&item.given)
                }),
        )
        .child(
            p().child(span().class("fui-muted").text("Answer: "))
                .text(shown(&answer)),
        );
    if let Some(e) = &q.explanation
        && !e.is_empty()
    {
        row = row.child(p().class("fui-muted").text(e.clone()));
    }
    if !item.source.is_empty() {
        row = row.child(
            p().class("fui-muted")
                .text(format!("From {} {}", item.source, item.locator)),
        );
    }
    if !item.feedback.is_empty() {
        row = row.child(p().class("fui-muted").text(item.feedback.clone()));
    }
    let by_model = !item.feedback.is_empty();
    if (item.correct.is_none() || by_model) && !item.given.is_empty() {
        let (id, position, again) = (id.to_string(), item.position, again.clone());
        let mark = move |right: bool| {
            let (id, again) = (id.clone(), again.clone());
            spawn_local(async move {
                if api::mark(
                    id,
                    MarkForm {
                        position,
                        correct: right,
                    },
                )
                .await
                .is_ok()
                {
                    again.update(|n| *n += 1);
                }
            });
        };
        let (yes, no) = (mark.clone(), mark);
        let mut actions = div().class("fo-actions");
        // The model marked it: the student can overrule it, the other way only.
        if item.correct != Some(true) {
            actions = actions.child(action("Mark right", "secondary", move || yes(true)));
        }
        if item.correct != Some(false) {
            actions = actions.child(action("Mark wrong", "secondary", move || no(false)));
        }
        row = row.child(actions);
    }
    row.into_view()
}

fn report_view(r: &Report, again: &Signal<u32>) -> View {
    let pct = percent(r.correct, r.total);
    let mut weak: Vec<_> = r.topics.iter().filter(|t| t.asked > 0).collect();
    weak.sort_by_key(|t| t.percent());
    let mut page = div()
        .class("fo-report")
        .child(h1().text(r.title.clone()))
        .child(
            div()
                .class("fo-score")
                .child(span().class("fo-score-n").text(format!("{pct}%")))
                .child(span().text(format!(
                    "{} of {} correct · {}",
                    r.correct,
                    r.total,
                    clock(r.seconds)
                ))),
        );
    if r.unmarked > 0 {
        page = page.child(p().class("fui-notice").text(format!(
            "{} not marked yet: read your short answers below and mark them.",
            count(r.unmarked, "answer is", "answers are")
        )));
    }
    if !weak.is_empty() {
        page = page
            .child(h2().text("By topic"))
            .child(div().class("fo-topics").children(weak.iter().map(|t| {
                let p = t.percent();
                div()
                    .class(if p < 60 {
                        "fo-topic fo-topic-weak"
                    } else {
                        "fo-topic"
                    })
                    .child(span().class("fo-topic-name").text(t.topic.clone()))
                    .child(
                        div().class("fo-bar").child(
                            div()
                                .class("fo-bar-fill")
                                .css("width", move || format!("{p}%")),
                        ),
                    )
                    .child(span().text(format!("{p}% ({}/{})", t.correct, t.asked)))
                    .into_view()
            })));
        let worst: Vec<String> = weak
            .iter()
            .filter(|t| t.percent() < 60)
            .map(|t| t.topic.clone())
            .collect();
        if !worst.is_empty() {
            page = page.child(p().text(format!("Revise: {}.", worst.join(", "))));
        }
    }
    page = page.child(
        div()
            .class("fo-actions")
            .child(
                link(
                    &r.items
                        .first()
                        .map_or_else(home_url, |i| set_url(&i.set_id, "exam")),
                )
                .class("fui-btn fui-btn-primary fui-btn-sm")
                .text("Another exam"),
            )
            .child(
                link(&home_url())
                    .class("fui-btn fui-btn-secondary fui-btn-sm")
                    .text("Library"),
            ),
    );
    page.child(h2().text("Every question"))
        .children(r.items.iter().map(|i| review_item(i, &r.id, again)))
        .into_view()
}

/// Whether an exam is still being written.
fn writing(status: &str) -> bool {
    status == "queued" || status == "running"
}

/// Where to go back to from an exam that cannot be taken: its set, or the library.
fn back_link(a: &AttemptView) -> View {
    let (to, label) = if a.set_id.is_empty() {
        (home_url(), "Back to the library")
    } else {
        (set_url(&a.set_id, "exam"), "Back to the exam")
    };
    link(&to).class("fui-link").text(label).into_view()
}

/// The page of an exam that is being written: a bar, and what is being done.
fn being_written(a: &AttemptView) -> View {
    div()
        .class("fo-generating")
        .child(h1().text(a.title.clone()))
        .child(h3().text("Writing your exam"))
        .child(crate::ui::progress(a.progress, &a.step, "Waiting its turn"))
        .child(p().class("fui-muted").text("Every exam is written anew from your documents, so no two attempts are alike. This takes a minute or two; the page starts the exam by itself."))
        .child(back_link(a))
        .into_view()
}

/// The page of an exam that could not be written.
fn not_written(a: &AttemptView) -> View {
    div()
        .class("fo-generating")
        .child(h1().text(a.title.clone()))
        .child(p().class("error").text(if a.error.is_empty() {
            "The exam could not be written.".to_string()
        } else {
            a.error.clone()
        }))
        .child(back_link(a))
        .into_view()
}

/// A quiz or exam: to take if it is open, to read if it is done.
#[must_use]
pub fn attempt(id: &str) -> View {
    let again = create_signal(0_u32);
    let data = {
        let (id, again) = (id.to_string(), again.clone());
        resource(
            move || again.get(),
            move |_| {
                let id = id.clone();
                async move {
                    let a = api::attempt(id.clone())
                        .await
                        .map_err(|e| e.message().to_string())?;
                    if a.finished {
                        api::report(id)
                            .await
                            .map(|r| (None, Some(r)))
                            .map_err(|e| e.message().to_string())
                    } else {
                        Ok((Some(a), None))
                    }
                }
            },
        )
    };
    // An exam is written for each attempt: until it is, the page shows how far the writing is.
    crate::state::poll(
        {
            let data = data.clone();
            move || matches!(data.get(), Load::Ready((Some(a), _)) if writing(&a.status))
        },
        &again,
    );
    div()
        .class("fo-page")
        .child(View::dynamic(move || match data.get() {
            Load::Loading => loading(),
            Load::Failed(e) => failure(&e),
            Load::Ready((Some(a), _)) if writing(&a.status) => being_written(&a),
            Load::Ready((Some(a), _)) if a.status == "failed" => not_written(&a),
            Load::Ready((Some(a), _)) => runner(a, again.clone()),
            Load::Ready((None, Some(r))) => report_view(&r, &again),
            Load::Ready(_) => View::Empty,
        }))
        .into_view()
}
