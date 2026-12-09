//! Addresses and small helpers for showing things to people.

/// Where the address points.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    /// A set of the person's own, on one of its tabs; no tab (empty) is the overview of the set.
    Set {
        id: String,
        tab: String,
    },
    /// A quiz or an exam being taken or read back.
    Attempt(String),
    /// A set someone shared, on one of its tabs.
    Shared {
        token: String,
        tab: String,
    },
    Missing,
}

/// A place inside a set: where it is in the address, what it is called, its icon and what it is for.
#[derive(Clone, Copy, Debug)]
pub struct Tab {
    pub address: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub blurb: &'static str,
    /// Only the owner has it: a shared set is read-only.
    pub own_only: bool,
    /// Only someone who may write has it: an exam is written by the models, which takes the `write` grant.
    pub needs_write: bool,
}

const fn tab(
    address: &'static str,
    label: &'static str,
    icon: &'static str,
    blurb: &'static str,
    own_only: bool,
) -> Tab {
    Tab {
        address,
        label,
        icon,
        blurb,
        own_only,
        needs_write: false,
    }
}

impl Tab {
    /// Whether the place is shown to someone looking at their own set (`own`) or a shared one, who may or may not write.
    #[must_use]
    pub const fn shown(&self, own: bool, write: bool) -> bool {
        (own || !self.own_only) && (write || !self.needs_write)
    }
}

/// The places of a set, in order.
pub const TABS: [Tab; 10] = [
    tab(
        "sources",
        "Sources",
        "paperclip",
        "The documents, and how they were read.",
        false,
    ),
    tab(
        "summary",
        "Summary",
        "list",
        "The main points on one page.",
        false,
    ),
    tab(
        "notes",
        "Notes",
        "pen",
        "Structured notes, section by section.",
        false,
    ),
    tab(
        "cards",
        "Flashcards",
        "layers",
        "Cards to flip, and to learn by repeating.",
        false,
    ),
    tab(
        "quiz",
        "Quiz",
        "list-check",
        "Questions with the answers explained.",
        false,
    ),
    tab(
        "glossary",
        "Glossary",
        "archive",
        "Key terms and what they mean.",
        false,
    ),
    tab(
        "mindmap",
        "Mind map",
        "columns",
        "The ideas of the documents as a map.",
        false,
    ),
    tab(
        "chat",
        "Chat",
        "message",
        "Ask anything; answers cite the documents.",
        true,
    ),
    tab(
        "study",
        "Study",
        "star",
        "Go through the cards that are due.",
        true,
    ),
    Tab {
        needs_write: true,
        ..tab(
            "exam",
            "Exam",
            "clock",
            "A timed exam, written anew for each attempt.",
            true,
        )
    },
];

/// Whether `address` is a place of a set.
#[must_use]
pub fn is_tab(address: &str) -> bool {
    TABS.iter().any(|t| t.address == address)
}

/// The page of an address (the whole path, under the service's prefix).
#[must_use]
pub fn page_of(path: &str) -> Page {
    let rest = path.split_once("/ui").map_or("", |(_, r)| r);
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
    match parts.as_slice() {
        [] | ["home"] => Page::Home,
        ["a", id] => Page::Attempt((*id).to_string()),
        ["s", id] => Page::Set {
            id: (*id).to_string(),
            tab: String::new(),
        },
        ["s", id, tab, ..] if is_tab(tab) => Page::Set {
            id: (*id).to_string(),
            tab: (*tab).to_string(),
        },
        ["shared", token] => Page::Shared {
            token: (*token).to_string(),
            tab: String::new(),
        },
        ["shared", token, tab, ..] if is_tab(tab) => Page::Shared {
            token: (*token).to_string(),
            tab: (*tab).to_string(),
        },
        _ => Page::Missing,
    }
}

fn root() -> String {
    format!("{}/ui", crate::api::base())
}

#[must_use]
pub fn home_url() -> String {
    format!("{}/home", root())
}

#[must_use]
pub fn set_url(id: &str, tab: &str) -> String {
    if tab.is_empty() {
        format!("{}/s/{id}", root())
    } else {
        format!("{}/s/{id}/{tab}", root())
    }
}

#[must_use]
pub fn attempt_url(id: &str) -> String {
    format!("{}/a/{id}", root())
}

#[must_use]
pub fn shared_url(token: &str, tab: &str) -> String {
    if tab.is_empty() {
        format!("{}/shared/{token}", root())
    } else {
        format!("{}/shared/{token}/{tab}", root())
    }
}

/// The link to give someone, with the page's own origin left to the browser: a path.
#[must_use]
pub fn share_link(token: &str) -> String {
    shared_url(token, "")
}

/// `12 min`, `1 h 05 min`.
#[must_use]
pub fn minutes(m: u32) -> String {
    if m >= 60 {
        format!("{} h {:02} min", m / 60, m % 60)
    } else {
        format!("{m} min")
    }
}

/// `3:07`, for a timer.
#[must_use]
pub fn clock(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// `2026-12-08T09:30:00Z` as `2026-12-08`.
#[must_use]
pub fn day_of(iso: &str) -> String {
    iso.chars().take(10).collect()
}

/// `1 card`, `3 cards`.
#[must_use]
pub fn count(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The label of a task kind of the plan.
/// Whether anything of a set is still being read or made.
#[must_use]
pub fn busy(d: &folio_core::wire::SetDetail) -> bool {
    let waiting = |s: &str| s == "queued" || s == "running" || s == "reading";
    d.sources.iter().any(|s| waiting(&s.status)) || d.materials.iter().any(|m| waiting(&m.status))
}
