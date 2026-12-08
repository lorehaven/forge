//! The sidebar: new chat, the projects (the open one with its files and conversations) and the history.

use quench_ui::prelude::*;
use quench_ui::router::link;
use sage_core::{Age, ConversationItem, FileInfo, age_of, human_bytes};
use std::rc::Rc;

use crate::live::Request;

use super::Env;
use crate::live::{Dialog, State, conversation_url, new_chat_url, project_url};

fn title(env: &Env, conv: &ConversationItem) -> String {
    if conv.title.trim().is_empty() {
        env.t.t("ui_chat_untitled")
    } else {
        conv.title.clone()
    }
}

/// A conversation's row, with its menu.
fn conversation_row(
    env: &Env,
    state: &State,
    conv: &ConversationItem,
    active: &str,
    nested: bool,
) -> Element {
    let is_active = conv.id == active;
    let name = title(env, conv);
    let open = {
        let (state, conv, name) = (state.clone(), conv.clone(), name.clone());
        move || {
            state.dialog.set(Some(Dialog::DeleteConversation {
                id: conv.id.clone(),
                title: name.clone(),
            }));
        }
    };
    let rename = {
        let (state, conv, name) = (state.clone(), conv.clone(), name.clone());
        move || {
            state.rename.set(&name);
            state.dialog.set(Some(Dialog::RenameConversation {
                id: conv.id.clone(),
                title: name.clone(),
            }));
        }
    };
    let mut classes = String::from("sg-item");
    if nested {
        classes.push_str(" sg-nested");
    }
    if is_active {
        classes.push_str(" sg-item-active");
    }
    let selecting = state.selecting.get();
    let mut row = div()
        .class(classes)
        .attr("id", format!("history-item-{}", conv.id));
    if selecting {
        row = row.child(super::manage::pick_box(env, state, &conv.id));
    }
    row = row.child(
        link(&conversation_url(&env.base, conv))
            .class("sg-item-link")
            .attr("title", name.clone())
            .text(name),
    );
    if selecting {
        return row;
    }
    let (rename_label, delete_label) = (env.t.t("ui_common_rename"), env.t.t("ui_common_delete"));
    row.child(super::menu(
        env,
        "sg-menu-trigger",
        &env.t.t("ui_sidebar_conversation_menu"),
        "⋮",
        move |close| {
            let (close_rename, close_delete) = (close.clone(), close.clone());
            let (rename, open) = (rename.clone(), open.clone());
            vec![
                button()
                    .attr("type", "button")
                    .attr("data-action", "rename")
                    .class("fui-dropdown-item")
                    .on_click(move || {
                        close_rename.set(false);
                        rename();
                    })
                    .text(rename_label.clone()),
                button()
                    .attr("type", "button")
                    .attr("data-action", "delete")
                    .class("fui-dropdown-item sg-delete")
                    .on_click(move || {
                        close_delete.set(false);
                        open();
                    })
                    .text(delete_label.clone()),
            ]
        },
    ))
}

fn file_row(env: &Env, state: &State, file: &FileInfo) -> Element {
    let ask_delete = {
        let (state, file) = (state.clone(), file.clone());
        move || {
            state.dialog.set(Some(Dialog::DeleteFile {
                id: file.id.clone(),
                name: file.file_name.clone(),
            }));
        }
    };
    let mut link_el = a()
        .class("sg-item-link sg-file-link")
        .attr(
            "href",
            format!("{}/api/v1/files/{}/download", env.base, file.id),
        )
        .attr(
            "title",
            format!("{} · {}", file.file_name, human_bytes(file.file_size)),
        )
        .child(
            span()
                .class("sg-file-icon")
                .text(if file.is_image() { "▣" } else { "≡" }),
        )
        .child(span().class("sg-file-name").text(file.file_name.clone()));
    if file.status != "ready" {
        link_el = link_el.child(
            span()
                .class(format!("sg-badge sg-badge-{}", file.status))
                .text(env.t.t(&format!(
                    "ui_file_status_{}",
                    if matches!(file.status.as_str(), "processing" | "failed") {
                        file.status.as_str()
                    } else {
                        "uploaded"
                    }
                ))),
        );
    }
    div()
        .class("sg-item sg-nested sg-file")
        .attr("id", format!("file-item-{}", file.id))
        .child(link_el)
        .child(super::menu(
            env,
            "sg-menu-trigger",
            &env.t.t("ui_common_delete"),
            "⋮",
            {
                let label = env.t.t("ui_common_delete");
                move |close| {
                    let (close, ask_delete) = (close.clone(), ask_delete.clone());
                    vec![
                        button()
                            .attr("type", "button")
                            .class("fui-dropdown-item sg-delete")
                            .on_click(move || {
                                close.set(false);
                                ask_delete();
                            })
                            .text(label.clone()),
                    ]
                }
            },
        ))
}

/// A collapsible section header: a chevron, the label, and whatever sits at the end.
fn header(open: &Signal<bool>, id: &str, label: String, end: Option<Element>) -> Element {
    let (toggle, shown) = (open.clone(), open.clone());
    div()
        .class("sg-section-head")
        .child(
            button()
                .attr("type", "button")
                .attr("id", id.to_string())
                .class("sg-section-toggle")
                .attr_fn("aria-expanded", move || shown.get().to_string())
                .on_click(move || toggle.update(|o| *o = !*o))
                .child(span().class("sg-chevron").text("›"))
                .child(forge_shell::icon(match id {
                    "history-toggle" => "clock",
                    "files-toggle" => "file",
                    _ => "folder",
                }))
                .child(span().text(label)),
        )
        .child(end)
}

/// The search box: what is typed is looked up after a short pause, so a request is not sent for every key.
fn search_box(env: &Env, state: &State) -> Element {
    {
        let (state, ask) = (state.clone(), Rc::clone(&env.ask));
        create_effect(move || {
            let query = state.search.value().trim().to_string();
            untrack(|| state.found.set(None));
            if query.chars().count() < 2 {
                return;
            }
            let (state, ask) = (state.clone(), Rc::clone(&ask));
            let _ = quench_ui::platform::after(300, move || {
                if state.search.value_untracked().trim() == query {
                    ask(Request::Search(query));
                }
            });
        });
    }
    div().class("sg-search").child(
        state
            .search
            .input()
            .attr("type", "search")
            .class("sg-search-input")
            .attr("maxlength", "100")
            .attr("autocomplete", "off")
            .attr("placeholder", env.t.t("ui_sidebar_search_placeholder"))
            .attr("aria-label", env.t.t("ui_sidebar_search_placeholder")),
    )
}

/// What a search lists: what the service found for the text, and meanwhile the titles that contain it.
fn search_results(env: &Env, state: &State, query: &str, active: &str) -> Element {
    let found = state.found.get();
    let lower = query.to_lowercase();
    let items: Vec<ConversationItem> = match found {
        Some((for_query, items)) if for_query == query => items,
        _ => state
            .convs
            .get()
            .into_iter()
            .filter(|c| c.title.to_lowercase().contains(&lower))
            .collect(),
    };
    let mut list = div().attr("id", "search-results").class("sg-section-body");
    if items.is_empty() {
        list = list.child(
            div()
                .class("sg-empty-note")
                .attr("id", "search-empty")
                .text(env.t.t("ui_sidebar_search_none")),
        );
    }
    for conv in &items {
        list = list.child(conversation_row(env, state, conv, active, false));
    }
    list
}

/// The conversations that are in no project, under headings of how long ago they were used.
/// While chats are being chosen: select all, and delete what is ticked.
fn selection_toolbar(env: &Env, state: &State, convs: &[ConversationItem]) -> View {
    let (env, state) = (env.clone(), state.clone());
    let ids: Vec<String> = convs.iter().map(|c| c.id.clone()).collect();
    View::dynamic(move || {
        let picked: Vec<String> = state
            .picked
            .get()
            .into_iter()
            .filter(|p| ids.contains(p))
            .collect();
        let delete = {
            let (state, chosen) = (state.clone(), picked.clone());
            button()
                .attr("type", "button")
                .attr("id", "delete-selected")
                .class("sg-btn sg-small sg-delete")
                .attr_bool("disabled", {
                    let none = picked.is_empty();
                    move || none
                })
                .on_click(move || state.dialog.set(Some(Dialog::DeleteMany(chosen.clone()))))
                .text(env.t.tr(
                    "ui_chats_delete_selected",
                    &[("count", picked.len().into())],
                ))
        };
        div()
            .attr("id", "selection-toolbar")
            .class("sg-selection")
            .child(super::manage::select_all(&env, &state, ids.clone()))
            .child(delete)
            .into_view()
    })
}

fn history_by_age(env: &Env, state: &State, convs: &[ConversationItem], active: &str) -> Element {
    let now = (state.now_ms)();
    let mut list = div().attr("id", "history").class("sg-section-body");
    let mut shown: Option<Age> = None;
    for conv in convs.iter().filter(|c| c.project_id.is_none()) {
        let age = age_of(&conv.updated_at, now);
        if shown != Some(age) {
            shown = Some(age);
            list = list.child(div().class("sg-age").text(env.t.t(age.key())));
        }
        list = list.child(conversation_row(env, state, conv, active, false));
    }
    list
}

#[allow(
    clippy::too_many_lines,
    reason = "builds the whole sidebar (projects and conversations) as one view tree"
)]
pub fn sidebar(env: &Env, state: &State) -> View {
    let projects_open = create_signal(true);
    let history_open = create_signal(true);
    let files_open = create_signal(false);
    let (env, state) = (env.clone(), state.clone());
    let top = {
        let (env, state) = (env.clone(), state.clone());
        View::dynamic(move || {
            let active = state.active.get();
            link(&new_chat_url(&env.base, active.project_id.as_deref()))
                .attr("id", "new-chat")
                .class("sg-new-chat")
                .child(forge_shell::icon("plus"))
                .child(span().text(env.t.t("ui_sidebar_new_chat")))
                .into_view()
        })
    };
    let search = search_box(&env, &state);
    let lists = {
        let (env, state) = (env.clone(), state.clone());
        View::dynamic(move || {
            // Reading the dialog here closes the menu that opened it.
            let _ = state.dialog.get();
            let active = state.active.get();
            let projects = state.projects.get();
            let convs = state.convs.get();
            let files = state.project_files.get();

            let query = state.search.value().trim().to_string();
            if query.chars().count() >= 2 {
                return search_results(&env, &state, &query, &active.id).into_view();
            }

            let new_project = {
                let state = state.clone();
                button()
                    .attr("type", "button")
                    .attr("id", "new-project")
                    .class("sg-btn sg-small")
                    .on_click(move || state.dialog.set(Some(Dialog::NewProject)))
                    .text(format!("+ {}", env.t.t("ui_sidebar_new")))
            };
            let mut project_list = div().attr("id", "projects").class("sg-section-body");
            for project in &projects {
                let is_open = active.project_id.as_deref() == Some(project.id.as_str());
                project_list = project_list.child(
                    div()
                        .class(if is_open {
                            "sg-item sg-project sg-item-active"
                        } else {
                            "sg-item sg-project"
                        })
                        .attr("id", format!("project-{}", project.id))
                        .child(
                            link(&project_url(&env.base, project))
                                .class("sg-item-link")
                                .child(span().class("sg-glyph").text(if is_open {
                                    "▾"
                                } else {
                                    "▸"
                                }))
                                .child(span().text(project.name.clone())),
                        ),
                );
                if is_open {
                    let project_instructions = {
                        let (state, id) = (state.clone(), project.id.clone());
                        let text = project.instructions.clone();
                        button()
                            .attr("type", "button")
                            .attr("id", "project-instructions-open")
                            .class("sg-btn sg-small sg-instructions-btn")
                            .on_click(move || {
                                state.instructions.set(&text);
                                state.dialog.set(Some(Dialog::Instructions {
                                    project_id: Some(id.clone()),
                                }));
                            })
                            .text(env.t.t("ui_instructions_project_open"))
                    };
                    project_list = project_list.child(project_instructions);
                    let project_delete = {
                        let (state, id, name) =
                            (state.clone(), project.id.clone(), project.name.clone());
                        button()
                            .attr("type", "button")
                            .attr("id", "project-delete-open")
                            .class("sg-btn sg-small sg-instructions-btn")
                            .on_click(move || {
                                state.dialog.set(Some(Dialog::DeleteProject {
                                    id: id.clone(),
                                    name: name.clone(),
                                }));
                            })
                            .text(env.t.t("ui_project_delete_open"))
                    };
                    project_list = project_list.child(project_delete);
                    let mut section = div().attr("id", "project-files").child(header(
                        &files_open,
                        "files-toggle",
                        env.t.t("ui_sidebar_files"),
                        Some(span().class("sg-count").text(files.len().to_string())),
                    ));
                    if files_open.get() {
                        if files.is_empty() {
                            section = section.child(
                                div()
                                    .class("sg-empty-note")
                                    .attr("id", "files-empty")
                                    .text(env.t.t("ui_files_empty_project")),
                            );
                        }
                        for file in &files {
                            section = section.child(file_row(&env, &state, file));
                        }
                    }
                    project_list = project_list.child(section);
                }
                for conv in convs
                    .iter()
                    .filter(|c| c.project_id.as_deref() == Some(project.id.as_str()))
                {
                    project_list =
                        project_list.child(conversation_row(&env, &state, conv, &active.id, true));
                }
            }

            let history_list = history_by_age(&env, &state, &convs, &active.id);
            let select_toggle = {
                let (state, selecting) = (state.clone(), state.selecting.get());
                button()
                    .attr("type", "button")
                    .attr("id", "select-chats")
                    .class("sg-btn sg-small")
                    .on_click(move || {
                        state.picked.set(Vec::new());
                        state.selecting.update(|s| *s = !*s);
                    })
                    .text(env.t.t(if selecting {
                        "ui_select_done"
                    } else {
                        "ui_select_chats"
                    }))
            };
            let toolbar = if state.selecting.get() {
                selection_toolbar(&env, &state, &convs)
            } else {
                View::Empty
            };

            div()
                .child(header(
                    &projects_open,
                    "projects-toggle",
                    env.t.t("ui_sidebar_projects"),
                    Some(new_project),
                ))
                .child(if projects_open.get() {
                    project_list.into_view()
                } else {
                    View::Empty
                })
                .child(header(
                    &history_open,
                    "history-toggle",
                    env.t.t("ui_sidebar_history"),
                    Some(select_toggle),
                ))
                .child(toolbar)
                .child(if history_open.get() {
                    history_list.into_view()
                } else {
                    View::Empty
                })
                .into_view()
        })
    };
    let mine = {
        let (instructions_state, links_state, memory_state) = (state.clone(), state.clone(), state);
        let (ask_links, ask_memory) = (Rc::clone(&env.ask), Rc::clone(&env.ask));
        div()
            .class("sg-side-foot")
            .child(
                button()
                    .attr("type", "button")
                    .attr("id", "instructions-open")
                    .class("sg-btn sg-small sg-instructions-btn")
                    .on_click(move || {
                        instructions_state
                            .instructions
                            .set(&instructions_state.user_instructions.get_untracked());
                        instructions_state
                            .dialog
                            .set(Some(Dialog::Instructions { project_id: None }));
                    })
                    .text(env.t.t("ui_instructions_open")),
            )
            .child(
                button()
                    .attr("type", "button")
                    .attr("id", "memory-open")
                    .class("sg-btn sg-small sg-instructions-btn")
                    .on_click(move || {
                        ask_memory(Request::Memory);
                        memory_state.picked.set(Vec::new());
                        memory_state.dialog.set(Some(Dialog::Memory));
                    })
                    .text(env.t.t("ui_memory_open")),
            )
            .child(
                button()
                    .attr("type", "button")
                    .attr("id", "links-open")
                    .class("sg-btn sg-small sg-instructions-btn")
                    .on_click(move || {
                        ask_links(Request::Shares);
                        links_state.picked.set(Vec::new());
                        links_state.dialog.set(Some(Dialog::Links));
                    })
                    .text(env.t.t("ui_links_open")),
            )
    };
    div()
        .class("sg-side")
        .child(top)
        .child(search)
        .child(div().class("sg-lists").child(lists))
        .child(mine)
        .into_view()
}
