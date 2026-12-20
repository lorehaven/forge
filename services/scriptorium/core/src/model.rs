//! The JSON the API speaks.

use quench_serde::{Deserialize, Serialize};

/// A reader's state for one book, in the order a person goes through it.
pub const STATUSES: [&str; 3] = ["unread", "reading", "read"];

/// A person's own state for a book.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Unread,
    Reading,
    Read,
}

impl Status {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unread => "unread",
            Self::Reading => "reading",
            Self::Read => "read",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "unread" => Some(Self::Unread),
            "reading" => Some(Self::Reading),
            "read" => Some(Self::Read),
            _ => None,
        }
    }
}

/// What narrows the list of books, as it is written in a page's address (`?author=..&status=reading`) and in the API's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BookQuery {
    pub q: String,
    pub author: String,
    pub series: String,
    pub collection: String,
    pub tag: String,
    pub status: String,
    /// From 1.
    pub page: i64,
}

/// `text` as one query value: everything but unreserved characters is `%XX`.
#[must_use]
pub fn encode(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

impl BookQuery {
    /// From the decoded `name=value` pairs of an address. What is not known is left out.
    #[must_use]
    pub fn from_pairs(pairs: &[(String, String)]) -> Self {
        let mut query = Self {
            page: 1,
            ..Self::default()
        };
        for (name, value) in pairs {
            let value = value.trim().to_string();
            match name.as_str() {
                "q" => query.q = value,
                "author" => query.author = value,
                "series" => query.series = value,
                "collection" => query.collection = value,
                "tag" => query.tag = value,
                "status" => query.status = value,
                "page" => query.page = value.parse().unwrap_or(1).max(1),
                _ => {}
            }
        }
        query
    }

    /// `a=1&b=2` with the parts that are set, without a leading `?`.
    #[must_use]
    pub fn to_query(&self) -> String {
        let page = self.page.to_string();
        let parts = [
            ("q", self.q.as_str()),
            ("author", &self.author),
            ("series", &self.series),
            ("collection", &self.collection),
            ("tag", &self.tag),
            ("status", &self.status),
            ("page", if self.page > 1 { &page } else { "" }),
        ];
        parts
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(n, v)| format!("{n}={}", encode(v)))
            .collect::<Vec<_>>()
            .join("&")
    }

    /// The same query with one part changed and the page back at the first.
    #[must_use]
    pub fn with(&self, name: &str, value: &str) -> Self {
        let mut next = self.clone();
        match name {
            "q" => next.q = value.to_string(),
            "author" => next.author = value.to_string(),
            "series" => next.series = value.to_string(),
            "collection" => next.collection = value.to_string(),
            "tag" => next.tag = value.to_string(),
            "status" => next.status = value.to_string(),
            _ => {}
        }
        next.page = 1;
        next
    }
}

/// A name that books are browsed by (an author, a series, a collection, a tag), with how many books carry it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facet {
    pub id: String,
    pub name: String,
    pub count: i64,
}

/// An author as the Authors page shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Author {
    pub id: String,
    /// As shown: "Surname, Given" (the surname alone for a name of one word).
    pub name: String,
    pub given: String,
    pub surname: String,
    /// How many books.
    pub count: i64,
    /// Whether a photo of them is held (`/api/v1/authors/{id}/photo`).
    pub has_photo: bool,
}

/// A series as the Series page shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeriesCard {
    pub id: String,
    pub name: String,
    /// Whose it is: the main author of its books.
    pub author: Option<Facet>,
    /// How many books.
    pub count: i64,
    /// Up to three of its books that have a cover, in reading order: the picture of the series is these laid over each other.
    pub covers: Vec<String>,
}

/// The background job (the metadata sync): what it is doing and what it has written so far.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub name: Option<String>,
    pub running: bool,
    pub error: Option<String>,
    /// The log from the offset the caller asked for.
    pub log: String,
    /// Where the log ends: the offset to ask from next time.
    pub offset: u64,
}

/// A person's name, put right by hand: the given name(s) (may be empty) and the surname.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameAuthor {
    #[serde(default)]
    pub given: String,
    pub surname: String,
}

/// Starts a job.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartJob {
    /// `metadata`.
    pub name: String,
    /// Look again for what an earlier run found nothing for.
    #[serde(default)]
    pub retry: bool,
}

/// Whether a job was started (not when one is running already).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    pub started: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Book {
    pub id: String,
    pub title: String,
    /// Display names, the first being the main author.
    pub authors: Vec<Facet>,
    pub series: Option<Facet>,
    pub series_index: Option<i32>,
    pub year: Option<i32>,
    pub collection: Facet,
    pub formats: Vec<String>,
    pub tags: Vec<String>,
    pub has_cover: bool,
    /// Not 0 when the cover is one found online or put there by hand (which can be taken off): when it was set, in seconds, to tell
    /// a changed picture from the old one in a browser's cache.
    #[serde(default)]
    pub cover_rev: i64,
    /// This person's state for the book.
    pub status: String,
    /// How far through, 0 to 100.
    pub percent: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Me {
    pub username: String,
}

/// What the reading view needs of an EPUB: the chapters, in order, as paths inside the book, and where the person was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReaderInfo {
    pub title: String,
    pub chapters: Vec<String>,
    /// The chapter to open, from the person's last position (the first when they have none).
    pub chapter: usize,
    /// How far down that chapter, from 0 to 1000 (thousandths, so the model stays comparable).
    pub at: i32,
}

/// One page of a list of books and how many there are in all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookPage {
    pub books: Vec<Book>,
    pub total: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub book_id: String,
    pub status: String,
    pub percent: i32,
    /// Where the reader left off, in the words of the format (a page, an EPUB location).
    pub locator: Option<String>,
    pub updated_at: String,
}

/// What a reader reports: any part may be left out and then stays as it is.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SetProgress {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub percent: Option<i32>,
    #[serde(default)]
    pub locator: Option<String>,
}

/// A device a person reads on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// The last sync, if there was one.
    pub last_seen: Option<String>,
    /// How many books it holds.
    pub books: i64,
    /// How many are waiting to be fetched by it.
    pub queued: i64,
}

/// A device to register.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewDevice {
    pub name: String,
    pub kind: String,
}

/// A book on a device, or waiting to be put there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holding {
    pub book_id: String,
    pub title: String,
    pub format: String,
    /// `queued`, `present` or `remove`.
    pub state: String,
    /// What the device last reported of the book.
    pub percent: i32,
    pub status: String,
    pub updated_at: String,
}

/// A device and its books.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceDetail {
    pub device: Device,
    pub books: Vec<Holding>,
}

/// A book to put on a device; the format is chosen for the kind of device when it is left out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueBook {
    pub book_id: String,
    #[serde(default)]
    pub format: Option<String>,
}

/// One book a device lists at a sync, with what the person did with it there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncHolding {
    pub book_id: String,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub percent: Option<i32>,
    #[serde(default)]
    pub locator: Option<String>,
    /// When the person last changed it on the device, in seconds since 1970. A newer change wins over what the service has.
    #[serde(default)]
    pub at: Option<i64>,
}

/// Everything a device holds, as it syncs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncRequest {
    pub holdings: Vec<SyncHolding>,
}

/// A book for the device to fetch: from `/api/v1/books/{book_id}/file/{format}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wanted {
    pub book_id: String,
    pub title: String,
    pub format: String,
}

/// What a device is to do after a sync: fetch these, delete those.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncReply {
    pub download: Vec<Wanted>,
    pub remove: Vec<String>,
    /// The service's clock, in seconds since 1970: a device that was offline for long dates its own changes against it.
    #[serde(default)]
    pub now: i64,
}

/// One of a person's devices and whether it has a given book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookDevice {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// `queued`, `present` or `remove`; none when the device does not have the book.
    pub state: Option<String>,
}
