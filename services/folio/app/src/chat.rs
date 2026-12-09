//! The chat with a set: questions answered from its sources, with the passages cited.

use folio_core::wire::{ChatForm, ChatTurn, Citation};
use quench_ui::prelude::*;

use crate::api::{self, spawn_local};
use crate::ui::muted;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Message {
    role: &'static str,
    text: String,
    citations: Vec<Citation>,
    failed: bool,
}

fn bubble(m: &Message) -> View {
    let mut out = div().class(format!("fo-msg fo-msg-{}", m.role)).child(
        div()
            .class(if m.failed {
                "fo-msg-text error"
            } else {
                "fo-msg-text"
            })
            .text(m.text.clone()),
    );
    if !m.citations.is_empty() {
        out = out.child(
            element("ol")
                .class("fo-cites")
                .children(m.citations.iter().map(|c| {
                    li().child(span().class("fo-cite-n").text(format!("[{}] ", c.n)))
                        .child(span().class("fo-cite-src").text(if c.locator.is_empty() {
                            c.source.clone()
                        } else {
                            format!("{} · {}", c.source, c.locator)
                        }))
                        .child(div().class("fui-muted fo-cite-text").text(c.text.clone()))
                        .into_view()
                })),
        );
    }
    out.into_view()
}

/// The conversation about one set.
#[must_use]
pub fn view(set: &str) -> View {
    let messages = create_signal(Vec::<Message>::new());
    let draft = create_signal(String::new());
    let waiting = create_signal(false);
    let set = set.to_string();
    let send = {
        let (messages, draft, waiting) = (messages.clone(), draft.clone(), waiting.clone());
        move || {
            let question = draft.get().trim().to_string();
            if question.is_empty() || waiting.get() {
                return;
            }
            let history: Vec<ChatTurn> = messages
                .get()
                .iter()
                .filter(|m| !m.failed)
                .map(|m| ChatTurn {
                    role: m.role.to_string(),
                    text: m.text.clone(),
                })
                .collect();
            messages.update(|m| {
                m.push(Message {
                    role: "user",
                    text: question.clone(),
                    citations: vec![],
                    failed: false,
                });
            });
            draft.set(String::new());
            waiting.set(true);
            let (set, messages, waiting) = (set.clone(), messages.clone(), waiting.clone());
            spawn_local(async move {
                let reply = match api::chat(set, ChatForm { question, history }).await {
                    Ok(a) => Message {
                        role: "assistant",
                        text: a.answer,
                        citations: a.citations,
                        failed: false,
                    },
                    Err(e) => Message {
                        role: "assistant",
                        text: e.message().to_string(),
                        citations: vec![],
                        failed: true,
                    },
                };
                messages.update(|m| m.push(reply));
                waiting.set(false);
            });
        }
    };
    let (write, read, key, click, busy) = (
        draft.clone(),
        draft.clone(),
        send.clone(),
        send,
        waiting.clone(),
    );
    div()
        .class("fo-chat")
        .child(View::dynamic({
            let (messages, waiting) = (messages.clone(), waiting.clone());
            move || {
                let list = messages.get();
                if list.is_empty() {
                    return muted("Ask anything about your documents. The answer comes from them, with the passages it rests on.");
                }
                let mut log = div().class("fo-log").children(list.iter().map(bubble));
                if waiting.get() {
                    log = log.child(muted("Looking through your sources…"));
                }
                log.into_view()
            }
        }))
        .child(
            div()
                .class("fo-ask")
                .child(
                    element("textarea")
                        .class("fui-textarea")
                        .attr("rows", "2")
                        .attr("placeholder", "Ask a question")
                        .attr_fn("value", move || read.get())
                        .on_input(move |v| write.set(v.to_string()))
                        .on_keydown(move |k| {
                            if k.key == "Enter" && !k.shift {
                                key();
                            }
                        }),
                )
                .child(
                    button()
                        .class("fui-btn fui-btn-primary")
                        .attr_bool("disabled", move || busy.get())
                        .text("Ask")
                        .on_click(click),
                ),
        )
        .into_view()
}
