//! Dialogs: new and edited sets, the documents to add (and make everything from), cards, sharing, and the confirmations
//! for removing. Saving goes through the API; what it changes is read again afterwards (`Shared::version`).

use folio_core::wire::{CardForm, SetForm, SourceForm};
use quench_ui::prelude::*;
use quench_ui::router::use_router;

use crate::api::{self, ApiError, spawn_local};
use crate::state::{Dialog, Load, Shared, resource};
use crate::ui::{Errors, area, button_row, errors_of, failure, loading, modal, muted, text};
use crate::util::{home_url, set_url, share_link};

/// What a dialog does when its call comes back: close and reload, or show why not.
#[derive(Clone)]
struct Saver {
    sh: Shared,
    errors: Errors,
    saving: Signal<bool>,
}

impl Saver {
    fn new(sh: &Shared) -> Self {
        Self {
            sh: sh.clone(),
            errors: create_signal(Vec::new()),
            saving: create_signal(false),
        }
    }

    /// Runs `call`; on success closes the dialog, bumps the version and runs `then` with what came back.
    fn run<T: 'static>(
        &self,
        call: impl std::future::Future<Output = Result<T, ApiError>> + 'static,
        then: impl Fn(T) + 'static,
    ) {
        if self.saving.get() {
            return;
        }
        self.saving.set(true);
        self.errors.set(Vec::new());
        let me = self.clone();
        spawn_local(async move {
            match call.await {
                Ok(v) => {
                    me.sh.dialog.set(None);
                    me.sh.version.update(|n| *n += 1);
                    then(v);
                }
                Err(e) => me.errors.set(errors_of(&e)),
            }
            me.saving.set(false);
        });
    }
}

fn new_set(sh: &Shared) -> View {
    let (title, description) = (create_signal(String::new()), create_signal(String::new()));
    let s = Saver::new(sh);
    let go = use_router();
    let save = {
        let (s, title, description) = (s.clone(), title.clone(), description.clone());
        move || {
            let form = SetForm {
                title: title.get(),
                description: description.get(),
            };
            let go = go.clone();
            s.run(api::create_set(form), move |info| {
                go.navigate(&set_url(&info.id, ""));
            });
        }
    };
    modal(
        "New set",
        div()
            .child(text(
                "Title",
                &title,
                &s.errors,
                "title",
                "What is it about? A course, a chapter, an exam.",
            ))
            .child(area(
                "Description",
                &description,
                &s.errors,
                "description",
                3,
            ))
            .into_view(),
        button_row(sh, "Create", &s.saving, save, false),
        sh,
    )
}

fn edit_set(sh: &Shared, id: &str, old_title: &str, old_description: &str) -> View {
    let (title, description) = (
        create_signal(old_title.to_string()),
        create_signal(old_description.to_string()),
    );
    let s = Saver::new(sh);
    let id = id.to_string();
    let save = {
        let (s, title, description) = (s.clone(), title.clone(), description.clone());
        move || {
            s.run(
                api::rename_set(
                    id.clone(),
                    SetForm {
                        title: title.get(),
                        description: description.get(),
                    },
                ),
                |()| {},
            );
        }
    };
    modal(
        "Rename set",
        div()
            .child(text("Title", &title, &s.errors, "title", ""))
            .child(area(
                "Description",
                &description,
                &s.errors,
                "description",
                3,
            ))
            .into_view(),
        button_row(sh, "Save", &s.saving, save, false),
        sh,
    )
}

fn delete_set(sh: &Shared, id: &str, name: &str) -> View {
    let s = Saver::new(sh);
    let (id, go) = (id.to_string(), use_router());
    let save = {
        let s = s.clone();
        move || {
            let go = go.clone();
            s.run(api::delete_set(id.clone()), move |()| {
                go.navigate(&home_url());
            });
        }
    };
    modal(
        "Delete set",
        div()
            .child(p().text(format!(
                "“{name}” will be deleted with its sources, materials, flashcards and links."
            )))
            .child(error_line(&s.errors))
            .into_view(),
        button_row(sh, "Delete", &s.saving, save, true),
        sh,
    )
}

fn error_line(errors: &Errors) -> View {
    crate::ui::error_view(errors, "")
}

/// The documents of a set to add: files, a web page, pasted text. Each goes in as it is added and is read in the
/// background; confirming makes the summary, notes, flashcards, quiz, glossary and mind map from all of them.
fn add_docs(sh: &Shared, set: &str) -> View {
    let again = create_signal(0_u32);
    let detail = {
        let (set, again) = (set.to_string(), again.clone());
        resource(
            move || again.get(),
            move |_| {
                let set = set.clone();
                async move { api::set(set).await.map_err(|e| e.message().to_string()) }
            },
        )
    };
    crate::state::poll(
        {
            let detail = detail.clone();
            move || matches!(detail.get(), Load::Ready(d) if d.sources.iter().any(|s| s.status == "queued" || s.status == "reading"))
        },
        &again,
    );
    let (url, pasted, pasted_name) = (
        create_signal(String::new()),
        create_signal(String::new()),
        create_signal(String::new()),
    );
    let (errors, saving, said): (Errors, Signal<bool>, Signal<String>) = (
        create_signal(Vec::new()),
        create_signal(false),
        create_signal(String::new()),
    );

    // The shell's upload script sends each chosen file and writes the outcome into this hidden input.
    let report = {
        let (again, said) = (again.clone(), said.clone());
        input()
            .attr("type", "hidden")
            .attr("id", "upload-result")
            .on_input(move |raw| {
                let parsed = quench_serde::json::parse(raw).ok();
                let status = parsed
                    .as_ref()
                    .and_then(|v| v.get("status").and_then(quench_serde::Value::as_i64))
                    .unwrap_or(0);
                if (200..300).contains(&status) {
                    said.set(String::new());
                    again.update(|n| *n += 1);
                } else {
                    said.set(
                        parsed
                            .and_then(|v| {
                                v.get("body").and_then(|b| b.as_str().map(str::to_string))
                            })
                            .and_then(|b| quench_serde::json::parse(&b).ok())
                            .and_then(|b| {
                                b.get("error").and_then(|e| e.as_str().map(str::to_string))
                            })
                            .unwrap_or_else(|| "The file could not be added.".to_string()),
                    );
                }
            })
    };
    let file = {
        let said = said.clone();
        input()
            .class("sr-only")
            .attr("type", "file")
            .attr("multiple", "multiple")
            .attr(
                "accept",
                ".pdf,.docx,.pptx,.md,.markdown,.txt,.html,.htm,.csv,.png,.jpg,.jpeg,.webp",
            )
            .attr("data-upload-url", api::upload_url(set))
            .attr("data-upload-result", "upload-result")
            .on_change(move |_| said.set("Uploading…".to_string()))
    };
    let choose = element("label")
        .class("fui-btn fui-btn-secondary")
        .child(forge_shell::icon("plus"))
        .child(span().text("Choose files"))
        .child(file);

    let add = |kind: &'static str, name: Signal<String>, value: Signal<String>| {
        let (set, again, errors) = (set.to_string(), again.clone(), errors.clone());
        move || {
            let (set, again, errors, name, value) = (
                set.clone(),
                again.clone(),
                errors.clone(),
                name.clone(),
                value.clone(),
            );
            errors.set(Vec::new());
            spawn_local(async move {
                match api::add_source(
                    set,
                    SourceForm {
                        kind: kind.to_string(),
                        name: name.get(),
                        value: value.get(),
                    },
                )
                .await
                {
                    Ok(_) => {
                        value.set(String::new());
                        name.set(String::new());
                        again.update(|n| *n += 1);
                    }
                    Err(e) => errors.set(errors_of(&e)),
                }
            });
        }
    };
    let add_url = add("url", create_signal(String::new()), url.clone());
    let add_text = add("text", pasted_name.clone(), pasted.clone());

    let list = {
        let (set, again, detail) = (set.to_string(), again.clone(), detail.clone());
        View::dynamic(move || match detail.get() {
            Load::Loading => loading(),
            Load::Failed(e) => failure(&e),
            Load::Ready(d) if d.sources.is_empty() => muted("Nothing added yet."),
            Load::Ready(d) => div()
                .class("fo-source-list")
                .children(d.sources.iter().map(|s| {
                    let (set, id, again) = (set.clone(), s.id.clone(), again.clone());
                    let mut line = div()
                        .class("fo-source")
                        .child(
                            div()
                                .class("fo-source-main")
                                .child(span().class("fo-source-name").text(s.name.clone())),
                        )
                        .child(crate::ui::status_badge(&s.status));
                    if !s.error.is_empty() {
                        line =
                            line.child(div().class("error fo-source-error").text(s.error.clone()));
                    }
                    line.child(crate::ui::action("Remove", "tertiary", move || {
                        let (set, id, again) = (set.clone(), id.clone(), again.clone());
                        spawn_local(async move {
                            if api::delete_source(set, id).await.is_ok() {
                                again.update(|n| *n += 1);
                            }
                        });
                    }))
                    .into_view()
                }))
                .into_view(),
        })
    };
    let said_view = {
        let said = said.clone();
        View::dynamic(move || {
            let text = said.get();
            if text.is_empty() {
                View::Empty
            } else {
                p().class(if text == "Uploading…" {
                    "fui-muted"
                } else {
                    "error"
                })
                .text(text)
                .into_view()
            }
        })
    };
    let body = div()
        .class("fo-add-docs")
        .child(p().class("fui-muted").text("Add your documents: PDF, Word, PowerPoint, Markdown, text, HTML, or a picture of text. When you confirm, Folio makes a summary, notes, flashcards, a quiz, a glossary and a mind map from all of them."))
        .child(div().class("fo-add-row").child(choose).child(report))
        .child(said_view)
        .child(
            div()
                .class("fo-add-row")
                .child(div().class("fo-grow").child(text("Web page", &url, &errors, "value", "A public address, starting with https://")))
                .child(crate::ui::action("Add", "secondary", add_url)),
        )
        .child(text("Name of the pasted text", &pasted_name, &errors, "name", "Optional."))
        .child(area("Or paste text", &pasted, &errors, "value", 4))
        .child(div().class("fo-actions").child(crate::ui::action("Add the text", "secondary", add_text)))
        .child(h3().text("In this set"))
        .child(list)
        .child(error_line(&errors));

    let usable = {
        let detail = detail.clone();
        create_memo(
            move || matches!(detail.get(), Load::Ready(d) if d.sources.iter().any(|s| s.status != "failed")),
        )
    };
    let confirm = {
        let (set, sh, errors, saving) =
            (set.to_string(), sh.clone(), errors.clone(), saving.clone());
        move || {
            if saving.get() {
                return;
            }
            saving.set(true);
            errors.set(Vec::new());
            let (set, sh, errors, saving) =
                (set.clone(), sh.clone(), errors.clone(), saving.clone());
            spawn_local(async move {
                match api::generate_all(set).await {
                    Ok(_) => {
                        sh.dialog.set(None);
                        sh.version.update(|n| *n += 1);
                    }
                    Err(e) => errors.set(errors_of(&e)),
                }
                saving.set(false);
            });
        }
    };
    let (cancel, busy) = (sh.dialog.clone(), saving.clone());
    let footer = div()
        .class("fo-buttons")
        .child(
            button()
                .class("fui-btn fui-btn-secondary")
                .text("Cancel")
                .on_click(move || cancel.set(None)),
        )
        .child(
            button()
                .class("fui-btn fui-btn-primary")
                .attr_bool("disabled", move || busy.get() || !usable.get())
                .text("Generate study materials")
                .on_click(confirm),
        );
    modal("Add documents", body.into_view(), footer.into_view(), sh)
}

fn confirm(
    sh: &Shared,
    title: &str,
    line: String,
    label: &str,
    call: impl Fn(&Saver) + 'static,
) -> View {
    let s = Saver::new(sh);
    let save = {
        let s = s.clone();
        move || call(&s)
    };
    modal(
        title,
        div()
            .child(p().text(line))
            .child(error_line(&s.errors))
            .into_view(),
        button_row(sh, label, &s.saving, save, true),
        sh,
    )
}

fn card_form(
    sh: &Shared,
    title: &str,
    front: &str,
    back: &str,
    call: impl Fn(&Saver, CardForm) + 'static,
) -> View {
    let (f, b) = (
        create_signal(front.to_string()),
        create_signal(back.to_string()),
    );
    let s = Saver::new(sh);
    let save = {
        let (s, f, b) = (s.clone(), f.clone(), b.clone());
        move || {
            call(
                &s,
                CardForm {
                    front: f.get(),
                    back: b.get(),
                },
            );
        }
    };
    modal(
        title,
        div()
            .child(area("Front", &f, &s.errors, "front", 3))
            .child(area("Back", &b, &s.errors, "back", 4))
            .into_view(),
        button_row(sh, "Save", &s.saving, save, false),
        sh,
    )
}

/// The links of a set, and the way to make or stop one. The list is read again when one is made or stopped, without closing.
fn share(sh: &Shared, set: &str, title: &str) -> View {
    let again = create_signal(0_u32);
    let links = {
        let (set, again) = (set.to_string(), again.clone());
        resource(
            move || again.get(),
            move |_| {
                let set = set.clone();
                async move { api::shares(set).await.map_err(|e| e.message().to_string()) }
            },
        )
    };
    let make = {
        let (again, set) = (again.clone(), set.to_string());
        move || {
            let (again, set) = (again.clone(), set.clone());
            spawn_local(async move {
                if api::share(set).await.is_ok() {
                    again.update(|n| *n += 1);
                }
            });
        }
    };
    let list = {
        let again = again.clone();
        View::dynamic(move || match links.get() {
            Load::Loading => loading(),
            Load::Failed(e) => failure(&e),
            Load::Ready(list) if list.is_empty() => muted(
                "No link yet. Anyone with a link can read the set and copy it into their own library; they cannot change yours.",
            ),
            Load::Ready(list) => div()
                .class("fo-links")
                .children(list.iter().map(|l| {
                    let (token, again) = (l.token.clone(), again.clone());
                    div()
                        .class("fo-link-row")
                        .child(element("code").text(share_link(&l.token)))
                        .child(crate::ui::action("Stop sharing", "tertiary", move || {
                            let (token, again) = (token.clone(), again.clone());
                            spawn_local(async move {
                                if api::unshare(token).await.is_ok() {
                                    again.update(|n| *n += 1);
                                }
                            });
                        }))
                        .into_view()
                }))
                .into_view(),
        })
    };
    let close = sh.dialog.clone();
    let footer = div()
        .class("fo-buttons")
        .child(crate::ui::action("Make a link", "primary", make))
        .child(crate::ui::action("Close", "secondary", move || {
            close.set(None);
        }));
    modal(&format!("Share “{title}”"), list, footer.into_view(), sh)
}

/// The open dialog, over whatever page is showing.
#[must_use]
pub fn layer(sh: &Shared) -> View {
    let sh = sh.clone();
    View::dynamic(move || match sh.dialog.get() {
        None => View::Empty,
        Some(Dialog::NewSet) => new_set(&sh),
        Some(Dialog::EditSet {
            id,
            title,
            description,
        }) => edit_set(&sh, &id, &title, &description),
        Some(Dialog::DeleteSet { id, title }) => delete_set(&sh, &id, &title),
        Some(Dialog::AddDocs { set }) => add_docs(&sh, &set),
        Some(Dialog::DeleteMaterial { set, id, title }) => confirm(
            &sh,
            "Delete material",
            format!("“{title}” will be deleted."),
            "Delete",
            move |s| {
                s.run(api::delete_material(set.clone(), id.clone()), |()| {});
            },
        ),
        Some(Dialog::DeleteSource { set, id, name }) => confirm(
            &sh,
            "Remove source",
            format!("“{name}” will be removed from this set. What was made from it stays."),
            "Remove",
            move |s| {
                s.run(api::delete_source(set.clone(), id.clone()), |()| {});
            },
        ),
        Some(Dialog::AddCard { set }) => card_form(&sh, "New flashcard", "", "", move |s, form| {
            s.run(api::add_card(set.clone(), form), |_| {});
        }),
        Some(Dialog::EditCard { id, front, back }) => {
            card_form(&sh, "Edit flashcard", &front, &back, move |s, form| {
                s.run(api::edit_card(id.clone(), form), |()| {});
            })
        }
        Some(Dialog::DeleteCard { id }) => confirm(
            &sh,
            "Delete flashcard",
            "This card and its schedule will be deleted.".to_string(),
            "Delete",
            move |s| {
                s.run(api::delete_card(id.clone()), |()| {});
            },
        ),
        Some(Dialog::Share { set, title }) => share(&sh, &set, &title),
    })
}
