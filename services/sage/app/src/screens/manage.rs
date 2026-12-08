//! The dialogs that manage things in bulk: a conversation's share link, all links, what Sage remembers, many chats at once.
//!
//! Lists have a checkbox per row (`state.picked`), "select all", and a button that acts on what is ticked; nothing is removed
//! without the person pressing one.

use quench_ui::prelude::*;
use sage_core::{MemoryItem, ShareInfo};

use super::Env;
use super::dialogs::panel;
use crate::live::{Dialog, Request, State};

/// Ticks or unticks one row.
fn toggle(state: &State, id: &str) {
    state.picked.update(|list| {
        if let Some(at) = list.iter().position(|x| x == id) {
            list.remove(at);
        } else {
            list.push(id.to_string());
        }
    });
}

/// The checkbox of a row.
pub(super) fn pick_box(env: &Env, state: &State, id: &str) -> Element {
    let (on, flip, id) = (state.clone(), state.clone(), id.to_string());
    let mine = id.clone();
    input()
        .attr("type", "checkbox")
        .class("sg-pick")
        .attr("data-pick", id.clone())
        .attr("aria-label", env.t.t("ui_select_row"))
        .attr_bool("checked", move || on.picked.get().contains(&mine))
        .on_click(move || toggle(&flip, &id))
}

/// "Select all" / "Select none" over `ids`.
pub(super) fn select_all(env: &Env, state: &State, ids: Vec<String>) -> Element {
    let state = state.clone();
    let all_ticked = state
        .picked
        .with(|p| !ids.is_empty() && ids.iter().all(|i| p.contains(i)));
    button()
        .attr("type", "button")
        .attr("id", "select-all")
        .class("fui-btn fui-btn-secondary")
        .attr_bool("disabled", {
            let none = ids.is_empty();
            move || none
        })
        .on_click(move || {
            state
                .picked
                .set(if all_ticked { Vec::new() } else { ids.clone() });
        })
        .text(env.t.t(if all_ticked {
            "ui_select_none"
        } else {
            "ui_select_all"
        }))
}

fn close(env: &Env, state: &State) -> Element {
    let state = state.clone();
    button()
        .attr("type", "button")
        .attr("id", "dialog-cancel")
        .class("fui-btn fui-btn-secondary")
        .on_click(move || {
            state.picked.set(Vec::new());
            state.dialog.set(None);
        })
        .text(env.t.t("ui_common_close"))
}

/// An address cut into lines that fit the phone's width: the native renderer does not break a long word itself.
fn broken(text: &str) -> Vec<String> {
    const LINE: usize = 30;
    let chars: Vec<char> = text.chars().collect();
    chars.chunks(LINE).map(|c| c.iter().collect()).collect()
}

/// The address of a link, below the service's path prefix.
fn link_path(env: &Env, token: &str) -> String {
    format!("{}/ui/shared/{token}", env.base)
}

/// The link of one conversation: make it, copy it, bring it up to date, stop it.
pub(super) fn share(env: &Env, state: &State, conversation_id: &str) -> View {
    let id = conversation_id.to_string();
    let link: Option<ShareInfo> = state
        .shares
        .with(|l| l.iter().find(|s| s.conversation_id == id).cloned());
    let mut body = div().child(p().class("sg-muted").text(env.t.t("ui_share_help")));
    let mut footer = vec![close(env, state).into_view()];
    if let Some(link) = link {
        let path = link_path(env, &link.token);
        let shown = if env.mobile {
            // The phone has no page to follow or copy from: the address is shown and the share sheet (which has *Copy*) takes it.
            let ask = env.ask.clone();
            div()
                .class("sg-share-link")
                .child(
                    div()
                        .attr("id", "share-link")
                        .class("sg-link-text")
                        .children(
                            broken(&format!("{}/sage{path}", state.origin.get_untracked()))
                                .into_iter()
                                .map(|line| p().class("sg-link-line").text(line).into_view()),
                        ),
                )
                .child(
                    button()
                        .attr("type", "button")
                        .attr("id", "share-copy")
                        .class("fui-btn fui-btn-primary")
                        .on_click(move || ask(Request::ShareLink(path.clone())))
                        .text(env.t.t("ui_share_open")),
                )
        } else {
            div()
                .class("sg-share-link")
                .child(
                    a().attr("id", "share-link")
                        .attr("href", path.clone())
                        .attr("target", "_blank")
                        .attr("rel", "noopener noreferrer")
                        .text(path.clone()),
                )
                .child(
                    button()
                        .attr("type", "button")
                        .attr("id", "share-copy")
                        .class("fui-btn fui-btn-primary sg-copy")
                        .attr("data-copy-path", path)
                        .text(env.t.t("ui_share_copy")),
                )
        };
        body = body.child(shown);
        body = body.child(p().class("sg-muted").attr("id", "share-when").text(format!(
            "{} {}",
            env.t.t("ui_share_snapshot"),
            link.created_at.get(..10).unwrap_or(&link.created_at)
        )));
        let (ask, again) = (env.ask.clone(), id.clone());
        footer.push(
            button()
                .attr("type", "button")
                .attr("id", "share-update")
                .class("fui-btn fui-btn-secondary")
                .on_click(move || ask(Request::Share(again.clone())))
                .text(env.t.t("ui_share_update"))
                .into_view(),
        );
        let (ask, stop) = (env.ask.clone(), id);
        footer.push(
            button()
                .attr("type", "button")
                .attr("id", "share-stop")
                .class("fui-btn fui-btn-danger")
                .on_click(move || ask(Request::Unshare(stop.clone())))
                .text(env.t.t("ui_share_stop"))
                .into_view(),
        );
    } else {
        let ask = env.ask.clone();
        footer.push(
            button()
                .attr("type", "button")
                .attr("id", "share-create")
                .class("fui-btn fui-btn-primary")
                .on_click(move || ask(Request::Share(id.clone())))
                .text(env.t.t("ui_share_create"))
                .into_view(),
        );
    }
    panel(env, state, env.t.t("ui_share_title"), body, footer)
}

/// All the person's links, to stop one or many.
pub(super) fn links(env: &Env, state: &State) -> View {
    let list = state.shares.get();
    let mut rows = div().attr("id", "links").class("sg-pick-list");
    if list.is_empty() {
        rows = rows.child(
            div()
                .class("sg-empty-note")
                .attr("id", "links-empty")
                .text(env.t.t("ui_links_empty")),
        );
    }
    for link in &list {
        let ask = env.ask.clone();
        let token = link.token.clone();
        rows = rows.child(
            div()
                .class("sg-pick-row")
                .attr("data-token", link.token.clone())
                .child(pick_box(env, state, &link.token))
                .child(
                    a().class("sg-pick-text")
                        .attr("href", link_path(env, &link.token))
                        .attr("target", "_blank")
                        .attr("rel", "noopener noreferrer")
                        .text(if link.title.trim().is_empty() {
                            env.t.t("ui_chat_untitled")
                        } else {
                            link.title.clone()
                        }),
                )
                .child(
                    span().class("sg-muted").text(
                        link.created_at
                            .get(..10)
                            .unwrap_or(&link.created_at)
                            .to_string(),
                    ),
                )
                .child(
                    button()
                        .attr("type", "button")
                        .class("sg-btn sg-small")
                        .attr("data-action", "stop-one")
                        .on_click(move || ask(Request::UnshareMany(vec![token.clone()])))
                        .text(env.t.t("ui_share_stop")),
                ),
        );
    }
    let ids: Vec<String> = list.iter().map(|l| l.token.clone()).collect();
    let picked: Vec<String> = state
        .picked
        .get()
        .into_iter()
        .filter(|p| ids.contains(p))
        .collect();
    let ask = env.ask.clone();
    let stop = button()
        .attr("type", "button")
        .attr("id", "links-stop")
        .class("fui-btn fui-btn-danger")
        .attr_bool("disabled", {
            let none = picked.is_empty();
            move || none
        })
        .on_click({
            let picked = picked.clone();
            move || ask(Request::UnshareMany(picked.clone()))
        })
        .text(
            env.t
                .tr("ui_links_stop_selected", &[("count", picked.len().into())]),
        );
    panel(
        env,
        state,
        env.t.t("ui_links_title"),
        div()
            .child(p().class("sg-muted").text(env.t.t("ui_links_help")))
            .child(rows),
        vec![
            close(env, state).into_view(),
            select_all(env, state, ids).into_view(),
            stop.into_view(),
        ],
    )
}

fn memory_row(env: &Env, state: &State, item: &MemoryItem) -> Element {
    let ask = env.ask.clone();
    let id = item.id.clone();
    div()
        .class("sg-pick-row")
        .attr("data-memory", item.id.clone())
        .child(pick_box(env, state, &item.id))
        .child(span().class("sg-pick-text").text(item.text.clone()))
        .child(
            button()
                .attr("type", "button")
                .class("sg-btn sg-small sg-icon-btn")
                .attr("data-action", "forget-one")
                .attr("title", env.t.t("ui_memory_forget"))
                .attr("aria-label", env.t.t("ui_memory_forget"))
                .on_click(move || ask(Request::ForgetMemories(vec![id.clone()])))
                .text("×"),
        )
}

/// What Sage remembers: switch it, add to it, forget some or all.
#[allow(
    clippy::too_many_lines,
    reason = "builds the whole dialog as one view tree"
)]
pub(super) fn memory(env: &Env, state: &State) -> View {
    let Some(view) = state.memory.get() else {
        return panel(
            env,
            state,
            env.t.t("ui_memory_title"),
            div().child(p().class("sg-muted").text(env.t.t("ui_memory_loading"))),
            vec![close(env, state).into_view()],
        );
    };
    let switch = {
        let (ask, enabled) = (env.ask.clone(), view.enabled);
        label()
            .class("sg-switch")
            .child(
                input()
                    .attr("type", "checkbox")
                    .attr("id", "memory-switch")
                    .attr_bool("checked", move || enabled)
                    .on_click(move || ask(Request::SwitchMemory(!enabled))),
            )
            .child(span().text(env.t.t("ui_memory_switch")))
    };
    let mut rows = div().attr("id", "memories").class("sg-pick-list");
    if view.items.is_empty() {
        rows = rows.child(
            div()
                .class("sg-empty-note")
                .attr("id", "memory-empty")
                .text(env.t.t("ui_memory_empty")),
        );
    }
    for item in &view.items {
        rows = rows.child(memory_row(env, state, item));
    }
    let add = {
        let (ask, field) = (env.ask.clone(), state.memory_text.clone());
        form()
            .attr("id", "memory-form")
            .class("sg-memory-add")
            .on_submit(move || {
                let text = field.value_untracked();
                if !text.trim().is_empty() {
                    ask(Request::AddMemory(text));
                }
            })
            .child(
                state
                    .memory_text
                    .bind(input())
                    .attr("type", "text")
                    .class("fui-input")
                    .attr("maxlength", "240")
                    .attr("placeholder", env.t.t("ui_memory_placeholder")),
            )
            .child(
                button()
                    .attr("type", "submit")
                    .attr("id", "memory-add")
                    .class("fui-btn fui-btn-primary")
                    .text(env.t.t("ui_memory_add")),
            )
    };
    let ids: Vec<String> = view.items.iter().map(|m| m.id.clone()).collect();
    let picked: Vec<String> = state
        .picked
        .get()
        .into_iter()
        .filter(|p| ids.contains(p))
        .collect();
    let forget_picked = {
        let ask = env.ask.clone();
        button()
            .attr("type", "button")
            .attr("id", "memory-forget-selected")
            .class("fui-btn fui-btn-danger")
            .attr_bool("disabled", {
                let none = picked.is_empty();
                move || none
            })
            .on_click({
                let picked = picked.clone();
                move || ask(Request::ForgetMemories(picked.clone()))
            })
            .text(env.t.tr(
                "ui_memory_forget_selected",
                &[("count", picked.len().into())],
            ))
    };
    let forget_all = {
        let (ask, ids) = (env.ask.clone(), ids.clone());
        button()
            .attr("type", "button")
            .attr("id", "memory-forget-all")
            .class("fui-btn fui-btn-danger")
            .attr_bool("disabled", {
                let none = ids.is_empty();
                move || none
            })
            .on_click(move || ask(Request::ForgetMemories(ids.clone())))
            .text(env.t.t("ui_memory_forget_all"))
    };
    panel(
        env,
        state,
        env.t.t("ui_memory_title"),
        div()
            .child(p().class("sg-muted").text(env.t.t("ui_memory_help")))
            .child(switch)
            .child(add)
            .child(rows),
        vec![
            close(env, state).into_view(),
            select_all(env, state, ids).into_view(),
            forget_picked.into_view(),
            forget_all.into_view(),
        ],
    )
}

/// Several chats about to be deleted: say how many, and delete only on the button.
pub(super) fn delete_many(env: &Env, state: &State, ids: &[String]) -> View {
    let cancel = {
        let state = state.clone();
        button()
            .attr("type", "button")
            .attr("id", "dialog-cancel")
            .class("fui-btn fui-btn-secondary")
            .on_click(move || state.dialog.set(None))
            .text(env.t.t("ui_common_cancel"))
            .into_view()
    };
    let yes = {
        let (ask, ids, state) = (env.ask.clone(), ids.to_vec(), state.clone());
        button()
            .attr("type", "button")
            .attr("id", "dialog-confirm")
            .class("fui-btn fui-btn-danger")
            .on_click(move || {
                state.selecting.set(false);
                ask(Request::DeleteConversations(ids.clone()));
            })
            .text(env.t.t("ui_common_delete"))
            .into_view()
    };
    panel(
        env,
        state,
        env.t.t("ui_modal_delete_title"),
        div().child(
            p().attr("id", "delete-many-text").text(
                env.t
                    .tr("ui_chats_delete_many_text", &[("count", ids.len().into())]),
            ),
        ),
        vec![cancel, yes],
    )
}

/// Opens the dialog of one conversation's link (and has the host read the links first).
pub fn open_share(env: &Env, state: &State, conversation_id: &str) {
    (env.ask)(Request::Shares);
    state
        .dialog
        .set(Some(Dialog::Share(conversation_id.to_string())));
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_address_is_cut_into_short_lines_that_join_back() {
        let url = "http://10.0.2.2:8099/sage/ui/shared/abcdef0123456789abcdef0123456789";
        let lines = super::broken(url);
        assert!(lines.len() > 1 && lines.iter().all(|l| l.chars().count() <= 30));
        assert_eq!(lines.concat(), url);
    }
}
