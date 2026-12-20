//! The device manager's screens: the devices, one device with its books, and the "send to a device" part of a book's page.

use quench_ui::prelude::*;
use quench_ui::router::{Router, link};
use scriptorium_core::{BookDevice, NewDevice, device::KINDS};

use crate::live::{Problem, Request, State};
use crate::screens::{Env, badge, not_found, waiting};

fn kind_label(env: &Env, kind: &str) -> String {
    env.t.t(&format!("ui_kind_{kind}"))
}

/// What a book on a device is doing, as a name and a colour.
fn state_label(env: &Env, state: &str) -> (String, &'static str) {
    let tone = match state {
        "present" => "green",
        "queued" => "blue",
        _ => "gray",
    };
    (env.t.t(&format!("ui_device_state_{state}")), tone)
}

/// The devices of the person, and the form to add one.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "builds the whole devices screen (form and cards) as one view tree"
)]
pub fn devices(env: &Env, state: &State) -> View {
    let (env, state) = (env.clone(), state.clone());
    View::dynamic(move || {
        let Some(list) = state.devices.get() else {
            return waiting(&env);
        };
        let name = create_signal(String::new());
        let kind = create_signal(KINDS[0].to_string());
        let add = {
            let (go_env, go_name, go_kind) = (env.clone(), name.clone(), kind.clone());
            form()
                .attr("id", "add-device-form")
                .class("sc-add")
                .on_submit(move || {
                    let typed = go_name.get_untracked();
                    if typed.trim().is_empty() {
                        return;
                    }
                    (go_env.ask)(Request::AddDevice(NewDevice {
                        name: typed.trim().to_string(),
                        kind: go_kind.get_untracked(),
                    }));
                    go_name.set(String::new());
                })
                .child(
                    input()
                        .attr("id", "device-name")
                        .attr("type", "text")
                        .attr("maxlength", "60")
                        .attr("placeholder", env.t.t("ui_device_name"))
                        .class("sc-input")
                        .attr_fn("value", {
                            let shown = name.clone();
                            move || shown.get()
                        })
                        .on_input(move |v| name.set(v.to_string())),
                )
                .child(
                    select()
                        .attr("id", "device-kind")
                        .attr("aria-label", env.t.t("ui_device_kind"))
                        .class("sc-input sc-kind")
                        .on_input(move |v| kind.set(v.to_string()))
                        .children(KINDS.iter().map(|k| {
                            option()
                                .attr("value", *k)
                                .text(kind_label(&env, k))
                                .into_view()
                        })),
                )
                .child(
                    button()
                        .attr("id", "add-device")
                        .attr("type", "submit")
                        .class("sc-btn sc-primary")
                        .text(env.t.t("ui_add_device")),
                )
        };
        let cards = list.iter().map(|device| {
            let seen = device.last_seen.as_deref().map_or_else(
                || env.t.t("ui_never_synced"),
                |at| {
                    format!(
                        "{} {}",
                        env.t.t("ui_last_sync"),
                        at.split('.').next().unwrap_or(at)
                    )
                },
            );
            link(&env.path(&format!("/devices/{}", device.id)))
                .attr("data-device", device.id.clone())
                .class("sc-device")
                .child(strong().text(device.name.clone()))
                .child(badge(&kind_label(&env, &device.kind), "gray"))
                .child(span().class("sc-muted").text(seen))
                .child(span().class("sc-muted").text(format!(
                    "{} {} · {} {}",
                    device.books,
                    env.t.t("ui_books_held"),
                    device.queued,
                    env.t.t("ui_books_waiting")
                )))
                .into_view()
        });
        div()
            .class("sc-page")
            .child(h1().text(env.t.t("ui_nav_devices")))
            .child(p().class("sc-muted").text(env.t.t("ui_devices_help")))
            .child(add)
            .child(if list.is_empty() {
                p().attr("id", "no-devices")
                    .class("fui-empty")
                    .text(env.t.t("ui_no_devices"))
                    .into_view()
            } else {
                div().class("sc-devices").children(cards).into_view()
            })
            .into_view()
    })
}

/// One device: what it holds, what waits for it, and the way to take a book off or the device away.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "builds the whole device screen (header, books, actions) as one view tree"
)]
pub fn device(env: &Env, state: &State, router: &Router, id: String) -> View {
    let (env, state, router) = (env.clone(), state.clone(), router.clone());
    View::dynamic(move || {
        if state.problem.get() == Some(Problem::NotFound) {
            return not_found(&env);
        }
        let Some(detail) = state.device.get().filter(|d| d.device.id == id) else {
            return waiting(&env);
        };
        let device = &detail.device;
        let rows = detail.books.iter().map(|held| {
            let (label, tone) = state_label(&env, &held.state);
            let remove = {
                let (env, device_id, book) = (env.clone(), device.id.clone(), held.book_id.clone());
                button()
                    .attr("type", "button")
                    .attr("data-remove", held.book_id.clone())
                    .class("sc-btn")
                    .attr("disabled", if held.state == "remove" { "true" } else { "" })
                    .on_click(move || {
                        (env.ask)(Request::Unqueue {
                            device: device_id.clone(),
                            book: book.clone(),
                        });
                    })
                    .text(env.t.t(if held.state == "queued" {
                        "ui_cancel_send"
                    } else {
                        "ui_remove_from_device"
                    }))
            };
            div()
                .class("sc-held")
                .attr("data-book", held.book_id.clone())
                .attr("data-state", held.state.clone())
                .child(
                    link(&env.path(&format!("/books/{}", held.book_id)))
                        .class("sc-quiet sc-held-title")
                        .text(held.title.clone()),
                )
                .child(span().class("sc-muted").text(held.format.to_uppercase()))
                .child(badge(&label, tone))
                .child((held.state != "queued").then(|| {
                    span().class("sc-muted").text(format!(
                        "{} · {}%",
                        env.t.t(&format!("ui_status_{}", held.status)),
                        held.percent
                    ))
                }))
                .child(remove)
                .into_view()
        });
        let delete = {
            let (go_env, go_router, device_id) = (env.clone(), router.clone(), device.id.clone());
            button()
                .attr("id", "delete-device")
                .attr("type", "button")
                .class("sc-btn sc-danger")
                .on_click(move || {
                    (go_env.ask)(Request::RemoveDevice(device_id.clone()));
                    go_router.navigate(&go_env.path("/devices"));
                })
                .text(env.t.t("ui_forget_device"))
        };
        div()
            .class("sc-page")
            .child(
                div().class("sc-crumbs").child(
                    link(&env.path("/devices"))
                        .attr("id", "devices-back")
                        .class("sc-quiet")
                        .text(env.t.t("ui_back_to_devices")),
                ),
            )
            .child(
                div()
                    .class("sc-head")
                    .child(h1().attr("id", "device-title").text(device.name.clone()))
                    .child(badge(&kind_label(&env, &device.kind), "gray")),
            )
            .child(
                p().class("sc-muted")
                    .text(device.last_seen.as_deref().map_or_else(
                        || env.t.t("ui_never_synced"),
                        |at| {
                            format!(
                                "{} {}",
                                env.t.t("ui_last_sync"),
                                at.split('.').next().unwrap_or(at)
                            )
                        },
                    )),
            )
            .child(if detail.books.is_empty() {
                p().attr("id", "no-books")
                    .class("fui-empty")
                    .text(env.t.t("ui_device_empty"))
                    .into_view()
            } else {
                div().class("sc-held-list").children(rows).into_view()
            })
            .child(div().class("sc-actions").child(delete))
            .into_view()
    })
}

/// On a book's page: each device, whether it has the book, and the button to send it there or take it off.
#[must_use]
pub fn on_book(env: &Env, state: &State, book: &str) -> View {
    let (env, state, book) = (env.clone(), state.clone(), book.to_string());
    View::dynamic(move || {
        let Some((of, list)) = state.book_devices.get() else {
            return View::Empty;
        };
        if of != book {
            return View::Empty;
        }
        let rows = list.iter().map(|d: &BookDevice| {
            let action = {
                let (env, device, book, has) =
                    (env.clone(), d.id.clone(), book.clone(), d.state.is_some());
                button()
                    .attr("type", "button")
                    .attr("data-device", d.id.clone())
                    .class(if has { "sc-btn" } else { "sc-btn sc-primary" })
                    .on_click(move || {
                        let (device, book) = (device.clone(), book.clone());
                        (env.ask)(if has {
                            Request::Unqueue { device, book }
                        } else {
                            Request::Queue { device, book }
                        });
                    })
                    .text(env.t.t(if has {
                        "ui_remove_from_device"
                    } else {
                        "ui_send_to_device"
                    }))
            };
            div()
                .class("sc-held")
                .attr("data-state", d.state.clone().unwrap_or_default())
                .child(strong().text(d.name.clone()))
                .child(span().class("sc-muted").text(kind_label(&env, &d.kind)))
                .child(d.state.as_deref().map(|s| {
                    let (label, tone) = state_label(&env, s);
                    badge(&label, tone)
                }))
                .child(action)
                .into_view()
        });
        div()
            .class("sc-on-devices")
            .attr("id", "on-devices")
            .child(h3().text(env.t.t("ui_nav_devices")))
            .child(if list.is_empty() {
                link(&env.path("/devices"))
                    .attr("id", "add-first-device")
                    .class("sc-quiet")
                    .text(env.t.t("ui_add_first_device"))
                    .into_view()
            } else {
                div().children(rows).into_view()
            })
            .into_view()
    })
}
