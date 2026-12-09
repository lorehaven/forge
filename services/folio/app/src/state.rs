//! Data the screens wait for, and what they share.

use std::cell::Cell;
use std::future::Future;
use std::rc::Rc;

use quench_ui::prelude::*;

use crate::api::spawn_local;

/// A value that arrives from the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Load<T> {
    Loading,
    Ready(T),
    Failed(String),
}

/// Fetches whenever what `key` reads changes; an answer that arrives after a newer request was
/// made is dropped. What was shown stays until the new answer arrives, so a page that is read again every few seconds does
/// not blink.
pub fn resource<K, T, F, Fut>(key: impl Fn() -> K + 'static, fetch: F) -> Signal<Load<T>>
where
    K: 'static,
    T: 'static,
    F: Fn(K) -> Fut + 'static,
    Fut: Future<Output = Result<T, String>> + 'static,
{
    let out = create_signal(Load::Loading);
    let latest = Rc::new(Cell::new(0_u32));
    let sink = out.clone();
    create_effect(move || {
        let k = key();
        let n = latest.get().wrapping_add(1);
        latest.set(n);
        if !sink.with_untracked(|v| matches!(v, Load::Ready(_))) {
            sink.set(Load::Loading);
        }
        let (sink, latest) = (sink.clone(), latest.clone());
        let work = fetch(k);
        spawn_local(async move {
            let result = work.await;
            if latest.get() == n {
                sink.set(match result {
                    Ok(v) => Load::Ready(v),
                    Err(e) => Load::Failed(e),
                });
            }
        });
    });
    out
}

/// Whether the person may write, as far as the page knows: true until the service says otherwise, so a place is not
/// hidden and then shown.
#[must_use]
pub fn writer() -> Signal<bool> {
    let write = create_signal(true);
    let out = write.clone();
    spawn_local(async move {
        if let Ok(me) = crate::api::me().await {
            out.set(me.write);
        }
    });
    write
}

/// How often a page asks again while something is being read or made, and for how long at most.
const POLL_MS: u32 = 2500;
const POLL_LIMIT: u32 = 240;

/// Bumps `version` every few seconds for as long as `working` says something is in progress, so what reads it asks again.
pub fn poll(working: impl Fn() -> bool + 'static, version: &Signal<u32>) {
    let polls = Rc::new(Cell::new(0_u32));
    let version = version.clone();
    create_effect(move || {
        if working() && polls.get() < POLL_LIMIT {
            polls.set(polls.get() + 1);
            let version = version.clone();
            spawn_local(async move {
                crate::api::sleep(POLL_MS).await;
                version.update(|n| *n += 1);
            });
        }
    });
}

/// A dialog that is open over a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dialog {
    NewSet,
    EditSet {
        id: String,
        title: String,
        description: String,
    },
    DeleteSet {
        id: String,
        title: String,
    },
    /// Documents to add; confirming makes everything from them.
    AddDocs {
        set: String,
    },
    DeleteMaterial {
        set: String,
        id: String,
        title: String,
    },
    DeleteSource {
        set: String,
        id: String,
        name: String,
    },
    AddCard {
        set: String,
    },
    EditCard {
        id: String,
        front: String,
        back: String,
    },
    DeleteCard {
        id: String,
    },
    Share {
        set: String,
        title: String,
    },
}

/// State that lives across pages.
#[derive(Clone)]
#[allow(missing_debug_implementations)] // signals have no `Debug`
pub struct Shared {
    /// The dialog open over the page, if any.
    pub dialog: Signal<Option<Dialog>>,
    /// Counts changes made by editing, so what was read before is read again.
    pub version: Signal<u32>,
}

impl Shared {
    #[must_use]
    pub fn new() -> Self {
        Self {
            dialog: create_signal(None),
            version: create_signal(0),
        }
    }
}

impl Default for Shared {
    fn default() -> Self {
        Self::new()
    }
}
