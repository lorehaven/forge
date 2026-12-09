//! Pieces every screen uses: form fields, the frame of a dialog, and the lines that say loading, failed, or empty.

use quench_ui::prelude::*;

use crate::api::{ApiError, SIGNED_OUT};
use crate::state::Shared;

/// Messages a save came back with, by the name of the field they are about.
pub type Errors = Signal<Vec<(String, String)>>;

#[must_use]
pub fn errors_of(e: &ApiError) -> Vec<(String, String)> {
    e.fields()
}

#[must_use]
pub fn loading() -> View {
    p().class("fui-muted").text("Loading…").into_view()
}

#[must_use]
pub fn muted(text: &str) -> View {
    p().class("fui-muted").text(text.to_string()).into_view()
}

/// What a failed load says, and for a lapsed session the way back in.
#[must_use]
pub fn failure(text: &str) -> View {
    let mut line = p().class("error").text(text.to_string());
    if text == SIGNED_OUT {
        line = line.child(
            a().attr("href", format!("{}/ui/login", crate::api::base()))
                .class("fui-link")
                .text(" Sign in"),
        );
    }
    line.into_view()
}

#[must_use]
pub fn error_view(errors: &Errors, field: &'static str) -> View {
    let errors = errors.clone();
    View::dynamic(move || {
        let msg = errors.with(|e| {
            e.iter()
                .find(|(f, _)| f == field || (f.is_empty() && field.is_empty()))
                .map(|(_, m)| m.clone())
        });
        match msg {
            Some(m) => div().class("fui-field-error").text(m).into_view(),
            None => View::Empty,
        }
    })
}

/// A labelled one-line field bound to `value`; `field` names it for the messages.
#[must_use]
pub fn text(
    label: &str,
    value: &Signal<String>,
    errors: &Errors,
    field: &'static str,
    hint: &str,
) -> View {
    let (read, write) = (value.clone(), value.clone());
    let mut f = div()
        .class("fui-field")
        .child(element("label").class("fui-label").text(label.to_string()))
        .child(
            input()
                .class("fui-input")
                .attr("type", "text")
                .attr_fn("value", move || read.get())
                .on_input(move |v| write.set(v.to_string())),
        );
    if !hint.is_empty() {
        f = f.child(div().class("fui-hint").text(hint.to_string()));
    }
    f.child(error_view(errors, field)).into_view()
}

/// A labelled field for a number of minutes, days or questions.
#[must_use]
pub fn number(
    label: &str,
    value: &Signal<String>,
    errors: &Errors,
    field: &'static str,
    hint: &str,
) -> View {
    let (read, write) = (value.clone(), value.clone());
    let mut f = div()
        .class("fui-field")
        .child(element("label").class("fui-label").text(label.to_string()))
        .child(
            input()
                .class("fui-input")
                .attr("type", "number")
                .attr("min", "0")
                .attr_fn("value", move || read.get())
                .on_input(move |v| write.set(v.to_string())),
        );
    if !hint.is_empty() {
        f = f.child(div().class("fui-hint").text(hint.to_string()));
    }
    f.child(error_view(errors, field)).into_view()
}

/// A labelled date field.
#[must_use]
pub fn date(
    label: &str,
    value: &Signal<String>,
    errors: &Errors,
    field: &'static str,
    hint: &str,
) -> View {
    let (read, write) = (value.clone(), value.clone());
    let mut f = div()
        .class("fui-field")
        .child(element("label").class("fui-label").text(label.to_string()))
        .child(
            input()
                .class("fui-input")
                .attr("type", "date")
                .attr_fn("value", move || read.get())
                .on_input(move |v| write.set(v.to_string())),
        );
    if !hint.is_empty() {
        f = f.child(div().class("fui-hint").text(hint.to_string()));
    }
    f.child(error_view(errors, field)).into_view()
}

#[must_use]
pub fn area(
    label: &str,
    value: &Signal<String>,
    errors: &Errors,
    field: &'static str,
    rows: u32,
) -> View {
    let (read, write) = (value.clone(), value.clone());
    div()
        .class("fui-field")
        .child(element("label").class("fui-label").text(label.to_string()))
        .child(
            element("textarea")
                .class("fui-textarea")
                .attr("rows", rows.to_string())
                .attr_fn("value", move || read.get())
                .on_input(move |v| write.set(v.to_string())),
        )
        .child(error_view(errors, field))
        .into_view()
}

#[must_use]
pub fn choice(label: &str, value: &Signal<String>, options: &[(&str, &str)]) -> View {
    let write = value.clone();
    let mut s = select()
        .class("fui-select")
        .on_change(move |v| write.set(v.to_string()));
    for (v, l) in options {
        let (read, v) = (value.clone(), (*v).to_string());
        let mark = v.clone();
        s = s.child(
            element("option")
                .attr("value", v)
                .attr_bool("selected", move || read.get() == mark)
                .text((*l).to_string()),
        );
    }
    div()
        .class("fui-field")
        .child(element("label").class("fui-label").text(label.to_string()))
        .child(s)
        .into_view()
}

/// A tick box with its words.
#[must_use]
pub fn check(label: &str, value: &Signal<bool>) -> View {
    let (read, write) = (value.clone(), value.clone());
    element("label")
        .class("fo-check")
        .child(
            input()
                .attr("type", "checkbox")
                .attr_bool("checked", move || read.get())
                .on_change(move |v| write.set(v == "true" || v == "on")),
        )
        .child(span().text(label.to_string()))
        .into_view()
}

/// The frame of every dialog: a scrim, a panel with a title, the body and the buttons.
#[must_use]
pub fn modal(title: &str, body: View, footer: View, sh: &Shared) -> View {
    let (close_x, close_scrim, close_key) =
        (sh.dialog.clone(), sh.dialog.clone(), sh.dialog.clone());
    div()
        .class("fui-modal fui-open")
        .on_keydown(move |k| {
            if k.key == "Escape" {
                close_key.set(None);
            }
        })
        .child(
            div()
                .class("fui-modal-scrim")
                .on_click(move || close_scrim.set(None)),
        )
        .child(
            div()
                .class("fui-modal-panel")
                .attr("role", "dialog")
                .attr("aria-modal", "true")
                .trap_focus()
                .child(
                    div()
                        .class("fui-modal-header")
                        .child(h2().text(title.to_string()))
                        .child(
                            button()
                                .class("fui-icon-btn")
                                .attr("title", "Close")
                                .text("✕")
                                .on_click(move || close_x.set(None)),
                        ),
                )
                .child(div().class("fui-modal-body").child(body))
                .child(div().class("fui-modal-footer").child(footer)),
        )
        .into_view()
}

/// Cancel and the main button of a dialog.
#[must_use]
pub fn button_row(
    sh: &Shared,
    save_label: &str,
    saving: &Signal<bool>,
    on_save: impl Fn() + 'static,
    danger: bool,
) -> View {
    let cancel = sh.dialog.clone();
    let busy = saving.clone();
    div()
        .class("fo-buttons")
        .child(
            button()
                .class("fui-btn fui-btn-secondary")
                .text("Cancel")
                .on_click(move || cancel.set(None)),
        )
        .child(
            button()
                .class(if danger {
                    "fui-btn fui-btn-danger"
                } else {
                    "fui-btn fui-btn-primary"
                })
                .attr_bool("disabled", move || busy.get())
                .text(save_label.to_string())
                .on_click(on_save),
        )
        .into_view()
}

/// A small button.
#[must_use]
pub fn action(label: &str, kind: &str, on_click: impl Fn() + 'static) -> View {
    button()
        .attr("type", "button")
        .class(format!("fui-btn fui-btn-{kind} fui-btn-sm"))
        .text(label.to_string())
        .on_click(on_click)
        .into_view()
}

/// A bar for work in progress: `percent` of the way, and what is being done. At zero the work is still waiting, and the
/// bar moves back and forth instead of standing empty.
#[must_use]
pub fn progress(percent: u32, step: &str, waiting: &str) -> View {
    let percent = percent.min(100);
    let said = if step.is_empty() {
        waiting.to_string()
    } else {
        step.to_string()
    };
    let label = if percent == 0 {
        said
    } else {
        format!("{said} · {percent}%")
    };
    div()
        .class(if percent == 0 {
            "fo-progress fo-progress-wait"
        } else {
            "fo-progress"
        })
        .attr("role", "progressbar")
        .attr("aria-valuemin", "0")
        .attr("aria-valuemax", "100")
        .attr("aria-valuenow", percent.to_string())
        .child(
            div().class("fo-progress-track").child(
                div()
                    .class("fo-progress-fill")
                    .css("width", move || format!("{percent}%")),
            ),
        )
        .child(div().class("fo-progress-label fui-muted").text(label))
        .into_view()
}

/// A small button with an icon before its words; `kind` is `primary`, `secondary`, `tertiary` or `danger-soft`.
#[must_use]
pub fn icon_action(label: &str, icon: &str, kind: &str, on_click: impl Fn() + 'static) -> View {
    button()
        .attr("type", "button")
        .class(format!("fui-btn fui-btn-{kind} fui-btn-sm fo-icon-btn"))
        .child(forge_shell::icon(icon))
        .child(span().text(label.to_string()))
        .on_click(on_click)
        .into_view()
}

/// A badge for a status.
#[must_use]
pub fn status_badge(status: &str) -> View {
    let (class, label) = match status {
        "ready" => ("fo-badge fo-ok", "Ready"),
        "queued" => ("fo-badge fo-wait", "Waiting"),
        "running" => ("fo-badge fo-wait", "Working…"),
        "reading" => ("fo-badge fo-wait", "Reading…"),
        "failed" => ("fo-badge fo-bad", "Failed"),
        _ => ("fo-badge", "—"),
    };
    span().class(class).text(label.to_string()).into_view()
}
