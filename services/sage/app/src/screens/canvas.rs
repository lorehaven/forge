//! The canvas: an artifact (a page, a drawing, a document, long code) beside the chat, to look at, edit and take away.
//!
//! A page and a drawing run in a sandbox frame (see the sandbox page the service serves): the frame has no origin of its own to
//! reach the app with, and the page it is served with cannot touch the network. Nothing the person edits here is sent anywhere
//! until they choose "use in chat", which quotes the text into the message they are writing.

use std::rc::Rc;

use sage_core::artifact::{Kind, file_name, page_of};

use super::Env;
use super::markdown::render;
use crate::live::{Canvas, CanvasTab, Request, State};
use quench_ui::prelude::*;

/// The text as it is now: in the code tab what is typed, otherwise what was last taken from it.
fn current(state: &State, canvas: &Canvas) -> String {
    match canvas.tab {
        CanvasTab::Code => state.canvas_text.value_untracked(),
        CanvasTab::Preview => canvas.text.clone(),
    }
}

/// Changes the open canvas, taking the typed text first.
fn change(state: &State, edit: impl FnOnce(&mut Canvas)) {
    state.canvas.update(|c| {
        if let Some(c) = c {
            c.text = match c.tab {
                CanvasTab::Code => state.canvas_text.value_untracked(),
                CanvasTab::Preview => c.text.clone(),
            };
            edit(c);
        }
    });
}

fn tab_button(
    env: &Env,
    state: &State,
    id: &str,
    label: &str,
    tab: CanvasTab,
    shown: CanvasTab,
) -> Element {
    let state = state.clone();
    let _ = env;
    button()
        .attr("type", "button")
        .attr("id", id.to_string())
        .class(if tab == shown {
            "sg-tab sg-tab-active"
        } else {
            "sg-tab"
        })
        .on_click(move || {
            change(&state, |c| c.tab = tab);
            if tab == CanvasTab::Code {
                let text = state
                    .canvas
                    .with_untracked(|c| c.as_ref().map(|c| c.text.clone()));
                state.canvas_text.set(&text.unwrap_or_default());
            }
        })
        .text(label.to_string())
}

fn version_nav(env: &Env, state: &State, canvas: &Canvas) -> Option<Element> {
    if canvas.versions.len() < 2 {
        return None;
    }
    let step = |id: &str, label: &str, forward: bool, enabled: bool| {
        let state = state.clone();
        button()
            .attr("type", "button")
            .attr("id", id.to_string())
            .class("sg-btn sg-small sg-icon-btn")
            .attr("title", label.to_string())
            .attr_bool("disabled", move || !enabled)
            .on_click(move || {
                change(&state, |c| {
                    c.at = if forward {
                        (c.at + 1).min(c.versions.len() - 1)
                    } else {
                        c.at.saturating_sub(1)
                    };
                    c.text.clone_from(&c.versions[c.at]);
                });
                let text = state
                    .canvas
                    .with_untracked(|c| c.as_ref().map(|c| c.text.clone()));
                state.canvas_text.set(&text.unwrap_or_default());
            })
            .text(if forward { "›" } else { "‹" })
    };
    Some(
        div()
            .class("sg-versions")
            .child(step(
                "canvas-prev",
                &env.t.t("ui_canvas_previous"),
                false,
                canvas.at > 0,
            ))
            .child(span().attr("id", "canvas-version").text(format!(
                "{} {}/{}",
                env.t.t("ui_canvas_version"),
                canvas.at + 1,
                canvas.versions.len()
            )))
            .child(step(
                "canvas-next",
                &env.t.t("ui_canvas_next"),
                true,
                canvas.at + 1 < canvas.versions.len(),
            )),
    )
}

fn body(env: &Env, state: &State, canvas: &Canvas) -> View {
    match canvas.tab {
        CanvasTab::Code => state
            .canvas_text
            .bind(textarea())
            .class("sg-canvas-text")
            .attr("spellcheck", "false")
            .attr("aria-label", env.t.t("ui_canvas_code"))
            .into_view(),
        CanvasTab::Preview if canvas.kind == Kind::Markdown => div()
            .class("sg-content sg-canvas-doc")
            .attr("id", "canvas-preview")
            .children(render(env, &[], "canvas", &canvas.text))
            .into_view(),
        // A host with no browser frame draws the page or the drawing itself.
        CanvasTab::Preview if env.mobile => match canvas.kind {
            Kind::Svg => super::page::drawing(&canvas.text).into_view(),
            Kind::Mermaid => match sage_core::diagram::render_svg(&canvas.text) {
                Ok(svg) => super::page::drawing(&svg).into_view(),
                Err(why) => p().class("sg-content").text(why).into_view(),
            },
            _ => div()
                .class("sg-content sg-canvas-doc")
                .attr("id", "canvas-preview")
                .child(super::page::page(&canvas.text))
                .into_view(),
        },
        CanvasTab::Preview => element("iframe")
            .attr("id", "canvas-preview")
            .class("sg-canvas-frame")
            .attr("sandbox", "allow-scripts")
            .attr("data-sandbox", "")
            .attr("data-page", page_of(canvas.kind, &canvas.text))
            .attr("src", format!("{}/ui/assets/sandbox.html", env.base))
            .attr("title", env.t.t("ui_canvas_preview"))
            .into_view(),
    }
}

/// Copy, download, and quoting the text into the message being written.
fn foot(env: &Env, state: &State, open: &Canvas) -> Element {
    let copy_target = if open.tab == CanvasTab::Code {
        "canvas-text"
    } else {
        "canvas-copy"
    };
    let download = {
        let (state, open) = (state.clone(), open.clone());
        move || {
            let text = current(&state, &open);
            let mime = match open.kind {
                Kind::Html => "text/html;charset=utf-8",
                Kind::Svg => "image/svg+xml",
                _ => "text/plain;charset=utf-8",
            };
            quench_ui::platform::download(&file_name(&open.lang, open.kind), mime, text.as_bytes());
        }
    };
    let quote = {
        let (env, state, open) = (env.clone(), state.clone(), open.clone());
        move || {
            let text = current(&state, &open);
            let said = state.message.value_untracked();
            let lead = if said.trim().is_empty() {
                String::new()
            } else {
                format!("{}\n\n", said.trim_end())
            };
            state.message.set(&format!(
                "{lead}{}\n\n```{}\n{}\n```\n",
                env.t.t("ui_canvas_quote"),
                open.lang,
                text.trim_end_matches('\n')
            ));
            // On the phone the composer is behind the canvas: close it to show what was quoted.
            if env.mobile {
                state.canvas.set(None);
            }
        }
    };
    div()
        .class("sg-canvas-foot")
        .child(if env.mobile {
            // No page script to copy: the share sheet has *Copy* among the apps.
            let (state, open, ask) = (state.clone(), open.clone(), Rc::clone(&env.ask));
            button()
                .attr("type", "button")
                .attr("id", "canvas-copy-button")
                .class("sg-btn sg-small sg-copy")
                .on_click(move || ask(Request::ShareText(current(&state, &open))))
                .text(env.t.t("ui_share_open"))
        } else {
            button()
                .attr("type", "button")
                .attr("id", "canvas-copy-button")
                .class("sg-btn sg-small sg-copy")
                .attr("data-copy-target", copy_target)
                .text(env.t.t("ui_code_copy"))
        })
        .child(
            button()
                .attr("type", "button")
                .attr("id", "canvas-download")
                .class("sg-btn sg-small")
                .on_click(download)
                .text(env.t.t("ui_canvas_download")),
        )
        .child(div().class("sg-grow"))
        .child(
            button()
                .attr("type", "button")
                .attr("id", "canvas-quote")
                .class("sg-btn sg-small sg-primary")
                .on_click(quote)
                .text(env.t.t("ui_canvas_use")),
        )
}

/// The panel, empty while no artifact is open.
pub fn canvas(env: &Env, state: &State) -> View {
    let (env, state) = (env.clone(), state.clone());
    View::dynamic(move || {
        let Some(open) = state.canvas.get() else {
            return View::Empty;
        };
        let close = {
            let state = state.clone();
            button()
                .attr("type", "button")
                .attr("id", "canvas-close")
                .class("sg-btn sg-small sg-icon-btn")
                .attr("title", env.t.t("ui_canvas_close"))
                .on_click(move || state.canvas.set(None))
                .text("×")
        };
        let mut tabs = div().class("sg-tabs");
        if open.kind.has_preview() {
            tabs = tabs.child(tab_button(
                &env,
                &state,
                "canvas-tab-preview",
                &env.t.t("ui_canvas_preview"),
                CanvasTab::Preview,
                open.tab,
            ));
        }
        tabs = tabs.child(tab_button(
            &env,
            &state,
            "canvas-tab-code",
            &env.t.t("ui_canvas_code"),
            CanvasTab::Code,
            open.tab,
        ));
        let head = div()
            .class("sg-canvas-head")
            .child(span().class("sg-code-lang").text(open.lang.clone()))
            .child(tabs)
            .child(version_nav(&env, &state, &open))
            .child(div().class("sg-grow"))
            .child(close);

        let foot = foot(&env, &state, &open);
        div()
            .attr("id", "canvas")
            .class("sg-canvas")
            .child(head)
            .child(
                div()
                    .class("sg-canvas-body")
                    .child(body(&env, &state, &open)),
            )
            .child(foot)
            // What "copy" reads while the preview shows (the code tab's own box is read live).
            .child(
                textarea()
                    .attr("id", "canvas-copy")
                    .attr("hidden", "")
                    .attr("readonly", "")
                    .text(open.text.clone()),
            )
            .into_view()
    })
}
