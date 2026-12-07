//! The Pulley section: devices that run a pulley agent, whether each is up, and what it last said about its jobs; and, on
//! a device that allows it, running its jobs and editing its configuration.
//!
//! What may be done is offered only to people with `deploy`, and only what the device's own settings allow (the report's
//! `allow`): the device refuses the rest anyway.

use gantry_core::pulley::{Level, Note, bytes, notes, span as length, worst};
use gantry_core::wire::kinds;
use gantry_core::wire::{JobReport, Report};
use gantry_core::{PulleyCommand, PulleyDevice, PulleyGive};
use quench_ui::form::Field;
use quench_ui::prelude::*;
use quench_ui::router::link;

use super::{Env, act, act_confirmed, is_not_found, not_found, section, table_head, waiting};
use crate::live::{PulleyEdit, Request, State};
use std::rc::Rc;

/// `online`, `offline` or `never` (seen).
const fn status_word(device: &PulleyDevice) -> &'static str {
    match (device.silent_secs, device.online) {
        (None, _) => "never",
        (Some(_), true) => "online",
        (Some(_), false) => "offline",
    }
}

/// Online, offline or never seen: a word with the dot of its colour.
fn status(env: &Env, device: &PulleyDevice) -> Element {
    let word = status_word(device);
    let class = match word {
        "online" => "gt-state gt-state-succeeded",
        "offline" => "gt-state gt-state-failed",
        _ => "gt-state gt-state-not_installed",
    };
    span()
        .class(class)
        .attr("data-status", word)
        .child(span().class("gt-dot"))
        .child(span().text(env.t.t(&format!("ui_pulley_{word}"))))
}

fn note_text(env: &Env, note: &Note) -> String {
    let args: Vec<(&str, quench_ui::i18n::Value)> = note
        .args
        .iter()
        .map(|(name, value)| (*name, value.clone().into()))
        .collect();
    env.tr(note.key, &args)
}

/// How long ago a time the device gave was, by the device's clock, plus how old the report itself is.
fn ago(report: &Report, reported_secs: Option<i64>, at: i64) -> String {
    length(report.agent.sent - at + reported_secs.unwrap_or(0))
}

/// The key of a device that was just added or re-keyed, with the agent's settings to copy: it is not shown again.
fn key_panel(env: &Env, state: &State) -> View {
    let (env, key) = (env.clone(), state.pulley_key.clone());
    View::dynamic(move || {
        let Some(added) = key.get() else {
            return View::Empty;
        };
        let dismiss = key.clone();
        div()
            .attr("id", "pulley-key")
            .class("fui-notice fui-notice-ok")
            .child(p().text(env.tr(
                "ui_pulley_enroll_intro",
                &[("device", added.id.clone().into())],
            )))
            .child(
                element("pre")
                    .class("gt-log")
                    .attr("id", "pulley-enroll-command")
                    .text(added.enroll_command()),
            )
            .child(p().class("gt-desc").text(env.t.t("ui_pulley_enroll_next")))
            .child(
                element("details")
                    .attr("id", "pulley-key-file")
                    .child(element("summary").text(env.t.t("ui_pulley_key_manual")))
                    .child(p().text(env.t.t("ui_pulley_key_intro")))
                    .child(
                        element("pre")
                            .class("gt-log")
                            .attr("id", "pulley-agent-toml")
                            .text(added.agent_toml()),
                    )
                    .child(p().class("gt-desc").text(env.t.t("ui_pulley_key_next"))),
            )
            .child(
                button()
                    .attr("type", "button")
                    .attr("id", "pulley-key-done")
                    .class("gt-btn")
                    .on_click(move || dismiss.set(None))
                    .text(env.t.t("ui_pulley_key_done")),
            )
            .into_view()
    })
}

fn add_form(env: &Env, state: &State) -> View {
    let (env, info) = (env.clone(), state.info.clone());
    View::dynamic(move || {
        if !info.get().may("deploy") {
            return View::Empty;
        }
        let name = Field::new("pulley-name", "");
        let (ask, value) = (std::rc::Rc::clone(&env.ask), name.clone());
        form()
            .attr("id", "pulley-add")
            .class("gt-form gt-inline-form")
            .on_submit(move || {
                let id = value.value_untracked().trim().to_string();
                if !id.is_empty() {
                    ask(Request::PulleyAdd(id));
                }
            })
            .child(
                name.input()
                    .class("gt-input")
                    .attr("type", "text")
                    .attr("autocomplete", "off")
                    .attr("spellcheck", "false")
                    .attr("pattern", "[a-z0-9][a-z0-9-]{0,62}")
                    .attr("placeholder", env.t.t("ui_pulley_name")),
            )
            .child(
                button()
                    .attr("type", "submit")
                    .class("gt-btn gt-btn-primary")
                    .text(env.t.t("ui_pulley_add")),
            )
            .into_view()
    })
}

fn card(env: &Env, device: &PulleyDevice) -> Element {
    let mut card = link(&env.path(&format!("/pulley/{}", device.id)))
        .class("gt-app")
        .attr("data-device", device.id.clone())
        .attr("data-status", status_word(device))
        .child(
            div()
                .class("gt-app-head")
                .child(strong().class("gt-app-name").text(device.id.clone()))
                .child(status(env, device)),
        );
    if let Some(report) = &device.report {
        let agent = &report.agent;
        card = card.child(p().class("gt-app-version").text(format!(
            "{} · {} · pulley {}",
            agent.hostname, agent.os, agent.version
        )));
        let failing = report
            .jobs
            .iter()
            .filter(|job| {
                job.runs
                    .first()
                    .is_some_and(gantry_core::wire::RunReport::failed)
            })
            .count();
        card = card.child(p().class("gt-desc").text(env.tr(
            "ui_pulley_jobs",
            &[
                ("count", report.jobs.len().to_string().into()),
                ("failing", failing.to_string().into()),
            ],
        )));
    }
    let seen = device.silent_secs.map_or_else(
        || env.t.t("ui_pulley_never_seen"),
        |secs| env.tr("ui_pulley_seen", &[("ago", length(secs).into())]),
    );
    let mut foot = div()
        .class("gt-app-foot")
        .child(span().class("gt-muted").text(seen));
    if let Some(level) = worst(device).filter(|level| *level != Level::Info)
        && let Some(note) = notes(device).into_iter().next()
    {
        let (class, glyph) = if level == Level::Error {
            ("gt-error gt-alert-short", "circle-alert")
        } else {
            ("gt-update gt-alert-short", "triangle-alert")
        };
        foot = foot.child(
            span()
                .class(class)
                .child(forge_shell::icon(glyph))
                .child(span().text(env.t.t(&format!("{}_short", note.key)))),
        );
    }
    card.child(foot)
}

/// Every device, with the form to add one.
#[must_use]
pub fn devices(env: &Env, state: &State) -> View {
    let list = {
        let (env, devices, problem) = (
            env.clone(),
            state.pulley_devices.clone(),
            state.problem.clone(),
        );
        View::dynamic(move || {
            let Some(devices) = devices.get() else {
                return if problem.get().is_some() {
                    View::Empty
                } else {
                    waiting(&env)
                };
            };
            if devices.is_empty() {
                return p()
                    .attr("id", "no-devices")
                    .class("fui-empty")
                    .text(env.t.t("ui_pulley_none"))
                    .into_view();
            }
            let mut grid = div().class("gt-grid").attr("id", "devices");
            for device in &devices {
                grid = grid.child(card(&env, device));
            }
            grid.into_view()
        })
    };
    div()
        .class("gt-page")
        .child(
            div()
                .class("home-header")
                .child(h3().text(env.t.t("ui_nav_pulley")))
                .child(p().class("gt-desc").text(env.t.t("ui_pulley_intro"))),
        )
        .child(key_panel(env, state))
        .child(add_form(env, state))
        .child(list)
        .into_view()
}

fn row(cells: Vec<Element>) -> Element {
    let mut tr = element("tr");
    for cell in cells {
        tr = tr.child(element("td").child(cell));
    }
    tr
}

fn text(value: impl Into<String>) -> Element {
    span().text(value.into())
}

fn facts(env: &Env, device: &PulleyDevice) -> Element {
    let mut body = element("tbody");
    let mut fact = |key: &str, value: String| {
        body = std::mem::replace(&mut body, element("tbody")).child(row(vec![
            span().class("gt-muted").text(env.t.t(key)),
            text(value),
        ]));
    };
    fact(
        "ui_pulley_last_contact",
        device.silent_secs.map_or_else(
            || env.t.t("ui_pulley_never_seen"),
            |secs| env.tr("ui_pulley_ago", &[("ago", length(secs).into())]),
        ),
    );
    if let Some(report) = &device.report {
        let agent = &report.agent;
        let at = |time: i64| {
            env.tr(
                "ui_pulley_ago",
                &[("ago", ago(report, device.reported_secs, time).into())],
            )
        };
        fact("ui_pulley_host", agent.hostname.clone());
        fact(
            "ui_pulley_system",
            if agent.arch.is_empty() {
                agent.os.clone()
            } else {
                format!("{} ({})", agent.os, agent.arch)
            },
        );
        fact("ui_pulley_version", agent.version.clone());
        fact("ui_pulley_agent_started", at(agent.started));
        if let Some(booted) = agent.booted {
            fact("ui_pulley_booted", at(booted));
        }
        fact("ui_pulley_last_report", at(agent.sent));
    }
    fact(
        "ui_pulley_added",
        format!(
            "{} · {}",
            gantry_core::format::when(&device.created_at),
            device.created_by
        ),
    );
    element("table")
        .class("gt-table")
        .attr("id", "pulley-facts")
        .child(body)
}

/// How the last run went, with when, and what it copied or why it failed.
fn last_run(env: &Env, report: &Report, reported_secs: Option<i64>, job: &JobReport) -> Element {
    job.runs.first().map_or_else(
        || span().class("gt-muted").text(env.t.t("ui_pulley_no_runs")),
        |run| {
            let when = ago(report, reported_secs, run.finished);
            let mut cell = div();
            cell = match run.outcome.as_str() {
                "failed" => cell
                    .child(
                        span()
                            .class("gt-state gt-state-failed")
                            .child(span().class("gt-dot"))
                            .child(
                                span()
                                    .text(format!("{} · {when}", env.t.t("ui_pulley_run_failed"))),
                            ),
                    )
                    .child(p().class("gt-error").text(run.error.clone())),
                "no_changes" => cell.child(
                    span()
                        .class("gt-state gt-state-succeeded")
                        .child(span().class("gt-dot"))
                        .child(
                            span()
                                .text(format!("{} · {when}", env.t.t("ui_pulley_run_no_changes"))),
                        ),
                ),
                _ => cell.child(
                    span()
                        .class("gt-state gt-state-succeeded")
                        .child(span().class("gt-dot"))
                        .child(span().text(format!(
                            "{} · {when} · {} · {}",
                            env.t.t("ui_pulley_run_synced"),
                            env.tr(
                                "ui_pulley_files",
                                &[("count", run.files.to_string().into())]
                            ),
                            bytes(run.bytes)
                        ))),
                ),
            };
            cell
        },
    )
}

/// Whether the person may give this device commands that run things (`run`) or write files (`config`).
fn may(state: &State, report: &Report, what: &str) -> bool {
    state.info.get_untracked().may("deploy")
        && match what {
            "config" => report.allow.config,
            _ => report.allow.run,
        }
}

fn give(device: &str, give: PulleyGive) -> Request {
    Request::PulleyGive {
        device: device.to_string(),
        give,
    }
}

fn job_buttons(env: &Env, device: &str, job: &str) -> Element {
    div()
        .class("gt-right")
        .child(act(
            env,
            &format!("pulley-run-{job}"),
            &env.t.t("ui_pulley_run"),
            "",
            give(device, PulleyGive::job(kinds::RUN, job)),
        ))
        .child(act(
            env,
            &format!("pulley-dry-{job}"),
            &env.t.t("ui_pulley_dry_run"),
            "",
            give(device, PulleyGive::job(kinds::DRY_RUN, job)),
        ))
}

fn job_row(
    env: &Env,
    report: &Report,
    reported_secs: Option<i64>,
    job: &JobReport,
    buttons: Option<&str>,
) -> Element {
    let what = div()
        .child(strong().text(job.id.clone()))
        .child(p().class("gt-desc").text(job.desc.clone()));
    let path = div()
        .child(span().text(job.src.clone()))
        .child(p().class("gt-desc").text(format!(
            "→ {}{}",
            job.dest,
            if job.delete {
                format!(" · {}", env.t.t("ui_pulley_deletes"))
            } else {
                String::new()
            }
        )));
    let every = text(job.interval.map_or_else(
        || env.t.t("ui_pulley_by_hand"),
        |secs| length(i64::try_from(secs).unwrap_or(i64::MAX)),
    ));
    let source = job.source.as_ref().map_or_else(
        || span().class("gt-muted").text("—"),
        |source| {
            let (class, key) = match source.state.as_str() {
                "ready" => ("gt-state gt-state-succeeded", "ui_pulley_source_ready"),
                "unreachable" => ("gt-state gt-state-failed", "ui_pulley_source_unreachable"),
                _ => ("gt-state gt-state-missing", "ui_pulley_source_not_ready"),
            };
            let mut cell = span()
                .class(class)
                .attr("title", source.reason.clone())
                .child(span().class("gt-dot"))
                .child(span().text(env.t.t(key)));
            if !source.is_ready() {
                cell = cell.child(span().class("gt-muted").text(ago(
                    report,
                    reported_secs,
                    source.since,
                )));
            }
            cell
        },
    );
    let now = match (&job.live, job.state.as_str()) {
        (Some(live), "running") => text(format!(
            "{} {}% · {}/s",
            env.t.t(if live.phase == "scanning" {
                "ui_pulley_scanning"
            } else {
                "ui_pulley_syncing"
            }),
            live.percent,
            bytes(live.rate)
        )),
        (_, "interrupted") => span()
            .class("gt-update")
            .text(env.t.t("ui_pulley_interrupted")),
        _ => span().class("gt-muted").text(env.t.t("ui_pulley_idle")),
    };
    let last = last_run(env, report, reported_secs, job);
    let mut cells = vec![what, path, every, source, now, last];
    if let Some(device) = buttons {
        cells.push(job_buttons(env, device, &job.id));
    }
    row(cells).attr("data-job", job.id.clone())
}

fn jobs(env: &Env, state: &State, device: &PulleyDevice, report: &Report) -> Element {
    let runs = may(state, report, "run");
    if report.jobs.is_empty() {
        return p()
            .attr("id", "pulley-no-jobs")
            .class("fui-empty fui-empty-sm")
            .text(env.t.t("ui_pulley_no_jobs"));
    }
    let mut body = element("tbody");
    for job in &report.jobs {
        body = body.child(job_row(
            env,
            report,
            device.reported_secs,
            job,
            runs.then_some(device.id.as_str()),
        ));
    }
    let mut head = vec![
        "ui_pulley_col_job",
        "ui_pulley_col_paths",
        "ui_pulley_col_every",
        "ui_pulley_col_source",
        "ui_pulley_col_now",
        "ui_pulley_col_last",
    ];
    if runs {
        head.push("");
    }
    element("table")
        .class("gt-table")
        .attr("id", "pulley-jobs")
        .child(table_head(env, &head))
        .child(body)
}

/// A new configuration file starts from this.
const NEW_FILE: &str =
    "[[jobs]]\nid = \"\"\ndesc = \"\"\nsrc = \"\"\ndest = \"\"\ninterval = 3600\n";

fn config_buttons(
    env: &Env,
    state: &State,
    device: &str,
    file: &gantry_core::wire::ConfigFile,
) -> Option<Element> {
    let name = file.name.clone()?;
    let mut buttons = div().class("gt-right");
    if let Some(text) = file.content.clone() {
        let (edit, base) = (state.pulley_edit.clone(), file.sha256.clone());
        let editing = name.clone();
        buttons = buttons.child(
            button()
                .attr("type", "button")
                .attr("id", format!("pulley-edit-{name}"))
                .class("gt-btn")
                .on_click(move || {
                    edit.set(Some(PulleyEdit {
                        name: editing.clone(),
                        base_sha256: base.clone(),
                        text: text.clone(),
                    }));
                })
                .text(env.t.t("ui_pulley_edit")),
        );
    }
    Some(buttons.child(act_confirmed(
        env,
        state,
        &format!("pulley-delete-{name}"),
        &env.t.t("ui_pulley_delete"),
        "danger",
        env.tr(
            "ui_pulley_confirm_delete",
            &[
                ("file", name.clone().into()),
                ("device", device.to_string().into()),
            ],
        ),
        give(device, PulleyGive::write(&name, None, &file.sha256)),
    )))
}

fn configs(env: &Env, state: &State, device: &str, report: &Report) -> Element {
    let writes = may(state, report, "config");
    let mut list = div().attr("id", "pulley-configs").class("gt-part");
    if writes {
        let edit = state.pulley_edit.clone();
        list = list.child(
            div().class("gt-right").child(
                button()
                    .attr("type", "button")
                    .attr("id", "pulley-new-config")
                    .class("gt-btn")
                    .on_click(move || {
                        edit.set(Some(PulleyEdit {
                            text: NEW_FILE.to_string(),
                            ..PulleyEdit::default()
                        }));
                    })
                    .text(env.t.t("ui_pulley_new_config")),
            ),
        );
    }
    if report.configs.is_empty() {
        return list.child(p().class("gt-muted").text(env.t.t("ui_pulley_no_configs")));
    }
    for file in &report.configs {
        let short: String = file.sha256.chars().take(12).collect();
        let head = format!("{} · {} · {short}", file.path, bytes(file.bytes));
        let mut entry = element("details")
            .attr("data-config", file.path.clone())
            .child(element("summary").text(head));
        entry = match (&file.content, &file.error) {
            (_, Some(error)) => entry.child(p().class("gt-error").text(error.clone())),
            (Some(content), None) => {
                entry.child(element("pre").class("gt-log").text(content.clone()))
            }
            (None, None) => entry.child(
                p().class("gt-muted")
                    .text(env.t.t("ui_pulley_config_large")),
            ),
        };
        if writes && let Some(buttons) = config_buttons(env, state, device, file) {
            entry = entry.child(buttons);
        }
        list = list.child(entry);
    }
    list
}

fn actions(env: &Env, state: &State, device: &PulleyDevice) -> View {
    if !state.info.get_untracked().may("deploy") {
        return View::Empty;
    }
    div()
        .class("gt-right")
        .child(act_confirmed(
            env,
            state,
            "pulley-rekey",
            &env.t.t("ui_pulley_rekey"),
            "",
            env.tr(
                "ui_pulley_confirm_rekey",
                &[("device", device.id.clone().into())],
            ),
            Request::PulleyRekey(device.id.clone()),
        ))
        .child(act_confirmed(
            env,
            state,
            "pulley-remove",
            &env.t.t("ui_pulley_remove"),
            "danger",
            env.tr(
                "ui_pulley_confirm_remove",
                &[("device", device.id.clone().into())],
            ),
            Request::PulleyRemove(device.id.clone()),
        ))
        .into_view()
}

/// One device: whether it is up and what to know about it, its jobs and its configuration.
#[must_use]
pub fn device(env: &Env, state: &State, id: String) -> View {
    let crumb = p()
        .class("gt-crumb")
        .child(link(&env.path("/pulley")).text(env.t.t("ui_nav_pulley")))
        .child(span().text(format!(" / {id}")));
    let tail = div()
        .child(editor(env, state, &id))
        .child(section(env, "ui_pulley_commands"))
        .child(commands(env, state, &id));
    let body = {
        let (env, state) = (env.clone(), state.clone());
        View::dynamic(move || {
            if is_not_found(&state) {
                return not_found(&env);
            }
            let Some(device) = state.pulley_device.get().filter(|d| d.id == id) else {
                return if state.problem.get().is_some() {
                    View::Empty
                } else {
                    waiting(&env)
                };
            };
            let mut page = div()
                .class("gt-part")
                .child(
                    div()
                        .class("gt-group-head")
                        .child(
                            div()
                                .class("gt-group-title")
                                .child(h3().text(device.id.clone()))
                                .child(status(&env, &device)),
                        )
                        .child(actions(&env, &state, &device)),
                )
                .child(key_panel(&env, &state));
            let mut list = div().attr("id", "pulley-notes");
            for note in notes(&device) {
                list = list.child(
                    p().class(note.level.class())
                        .attr("data-note", note.key)
                        .text(note_text(&env, &note)),
                );
            }
            page = page
                .child(list)
                .child(section(&env, "ui_pulley_device"))
                .child(facts(&env, &device));
            if let Some(report) = &device.report {
                page = page
                    .child(section(&env, "ui_pulley_jobs_title"))
                    .child(toolbar(&env, &state, &device.id, report))
                    .child(jobs(&env, &state, &device, report))
                    .child(section(&env, "ui_pulley_configs"))
                    .child(configs(&env, &state, &device.id, report));
            }
            page.into_view()
        })
    };
    div()
        .class("gt-page")
        .child(crumb)
        .child(body)
        .child(tail)
        .into_view()
}

/// Run all and reload, or why they are not offered.
fn toolbar(env: &Env, state: &State, device: &str, report: &Report) -> Element {
    if !state.info.get_untracked().may("deploy") {
        return div();
    }
    let mut bar = div().attr("id", "pulley-toolbar");
    if report.allow.run {
        bar = bar.child(
            div()
                .class("gt-right")
                .child(act(
                    env,
                    "pulley-run-all",
                    &env.t.t("ui_pulley_run_all"),
                    "primary",
                    give(device, PulleyGive::job(kinds::RUN, "all")),
                ))
                .child(act(
                    env,
                    "pulley-reload",
                    &env.t.t("ui_pulley_reload"),
                    "",
                    give(device, PulleyGive::job(kinds::RELOAD, "")),
                )),
        );
    } else {
        bar = bar.child(
            p().class("gt-desc")
                .attr("id", "pulley-no-run")
                .text(env.t.t("ui_pulley_not_allowed_run")),
        );
    }
    if !report.allow.config {
        bar = bar.child(
            p().class("gt-desc")
                .attr("id", "pulley-no-config")
                .text(env.t.t("ui_pulley_not_allowed_config")),
        );
    }
    if report.allow.update {
        bar = bar.child(div().class("gt-right").child(act_confirmed(
            env,
            state,
            "pulley-update",
            &env.t.t("ui_pulley_update"),
            "",
            env.tr(
                "ui_pulley_confirm_update",
                &[
                    ("device", device.to_string().into()),
                    ("version", report.agent.version.clone().into()),
                ],
            ),
            give(device, PulleyGive::job(kinds::UPDATE, "")),
        )));
    } else {
        bar = bar.child(
            p().class("gt-desc")
                .attr("id", "pulley-no-update")
                .text(env.t.t("ui_pulley_not_allowed_update")),
        );
    }
    bar
}

/// The open configuration file, with its text to change. Apart from the device's part of the page, so what is typed is
/// not lost when the device is asked for again.
fn editor(env: &Env, state: &State, device: &str) -> View {
    let (env, edit, device) = (env.clone(), state.pulley_edit.clone(), device.to_string());
    View::dynamic(move || {
        let Some(open) = edit.get() else {
            return View::Empty;
        };
        let is_new = open.name.is_empty();
        let name = Field::new("pulley-config-name", "");
        let text = Field::new("pulley-config-text", &open.text);
        let error = create_signal(None::<String>);
        let send = {
            let (ask, edit, name, text, error, device, open) = (
                Rc::clone(&env.ask),
                edit.clone(),
                name.clone(),
                text.clone(),
                error.clone(),
                device.clone(),
                open.clone(),
            );
            let bad_name = env.t.t("ui_pulley_bad_name");
            move || {
                let file = if open.name.is_empty() {
                    name.value_untracked().trim().to_string()
                } else {
                    open.name.clone()
                };
                if !gantry_core::wire::is_config_name(&file) {
                    error.set(Some(bad_name.clone()));
                    return;
                }
                ask(give(
                    &device,
                    PulleyGive::write(&file, Some(text.value_untracked()), &open.base_sha256),
                ));
                edit.set(None);
            }
        };
        let close = edit.clone();
        let mut form = form()
            .attr("id", "pulley-editor")
            .class("gt-form")
            .on_submit(send)
            .child(h3().text(if is_new {
                env.t.t("ui_pulley_new_config")
            } else {
                open.name
            }));
        if is_new {
            form = form.child(
                name.input()
                    .class("gt-input")
                    .attr("type", "text")
                    .attr("autocomplete", "off")
                    .attr("spellcheck", "false")
                    .attr("placeholder", "jobs.toml"),
            );
        }
        form.child(
            text.bind(textarea())
                .attr("spellcheck", "false")
                .attr("rows", "20")
                .class("gt-yaml"),
        )
        .child(p().class("gt-desc").text(env.t.t("ui_pulley_editor_note")))
        .child(View::dynamic({
            move || {
                error.get().map_or(View::Empty, |why| {
                    p().class("gt-error")
                        .attr("role", "alert")
                        .text(why)
                        .into_view()
                })
            }
        }))
        .child(
            div()
                .class("gt-right")
                .child(
                    button()
                        .attr("type", "button")
                        .attr("id", "pulley-editor-cancel")
                        .class("gt-btn")
                        .on_click(move || close.set(None))
                        .text(env.t.t("ui_pulley_editor_cancel")),
                )
                .child(
                    button()
                        .attr("type", "submit")
                        .attr("id", "pulley-editor-save")
                        .class("gt-btn gt-btn-primary")
                        .text(env.t.t("ui_pulley_editor_save")),
                ),
        )
        .into_view()
    })
}

/// What a command is, for the person: "Run docs", "Write jobs.toml".
fn command_label(env: &Env, command: &PulleyCommand) -> String {
    match command.kind.as_str() {
        kinds::RUN if command.job == "all" => env.t.t("ui_pulley_cmd_run_all"),
        kinds::RUN => env.tr("ui_pulley_cmd_run", &[("job", command.job.clone().into())]),
        kinds::DRY_RUN => env.tr(
            "ui_pulley_cmd_dry_run",
            &[("job", command.job.clone().into())],
        ),
        kinds::RELOAD => env.t.t("ui_pulley_cmd_reload"),
        kinds::UPDATE => env.t.t("ui_pulley_cmd_update"),
        kinds::WRITE_CONFIG if command.deletes => env.tr(
            "ui_pulley_cmd_delete",
            &[("file", command.name.clone().into())],
        ),
        kinds::WRITE_CONFIG => env.tr(
            "ui_pulley_cmd_write",
            &[("file", command.name.clone().into())],
        ),
        other => other.to_string(),
    }
}

fn command_state(env: &Env, command: &PulleyCommand) -> Element {
    let look = match command.state.as_str() {
        "queued" => "missing",
        "sent" | "running" => "running",
        "succeeded" => "succeeded",
        "cancelled" => "not_installed",
        _ => "failed",
    };
    span()
        .class(format!("gt-state gt-state-{look}"))
        .child(span().class("gt-dot"))
        .child(span().text(env.t.t(&format!("ui_pulley_cmd_{}", command.state))))
}

fn command_entry(env: &Env, state: &State, command: &PulleyCommand, first: bool) -> Element {
    let summary = element("summary")
        .child(strong().text(command_label(env, command)))
        .child(text(" "))
        .child(command_state(env, command))
        .child(span().class("gt-muted").text(format!(
            " · {} · {}",
            command.requested_by,
            env.tr("ui_pulley_ago", &[("ago", length(command.age_secs).into())])
        )));
    let mut entry = element("details")
        .attr("data-command", command.id.clone())
        .attr("data-state", command.state.clone())
        .child(summary);
    // The newest, and what is still going, are shown open.
    if first || command.is_active() {
        entry = entry.attr("open", "true");
    }
    if let Some(error) = &command.error {
        entry = entry.child(p().class("gt-error").text(error.clone()));
    }
    if command.truncated {
        entry = entry.child(p().class("gt-muted").text(env.t.t("ui_pulley_output_end")));
    }
    if !command.output.is_empty() {
        entry = entry.child(element("pre").class("gt-log").text(command.output.clone()));
    } else if command.state == "queued" {
        entry = entry.child(p().class("gt-muted").text(env.t.t("ui_pulley_cmd_waiting")));
    }
    if command.state == "queued" && state.info.get_untracked().may("deploy") {
        entry = entry.child(div().class("gt-right").child(act(
            env,
            &format!("pulley-cancel-{}", command.id),
            &env.t.t("ui_pulley_cancel"),
            "",
            Request::PulleyCancel {
                device: command.device.clone(),
                id: command.id.clone(),
            },
        )));
    }
    entry
}

/// What the device was asked to do, newest first, with what it said.
fn commands(env: &Env, state: &State, device: &str) -> View {
    let (env, state, device) = (env.clone(), state.clone(), device.to_string());
    View::dynamic(move || {
        let Some(list) = state.pulley_commands.get() else {
            return View::Empty;
        };
        let mut part = div().attr("id", "pulley-commands").class("gt-part");
        if list.is_empty() {
            return part
                .child(p().class("gt-muted").text(env.t.t("ui_pulley_no_commands")))
                .into_view();
        }
        for (n, command) in list.iter().filter(|c| c.device == device).enumerate() {
            part = part.child(command_entry(&env, &state, command, n == 0));
        }
        part.into_view()
    })
}
