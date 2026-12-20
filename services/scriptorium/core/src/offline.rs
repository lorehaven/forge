//! What a device keeps for itself, so that it works with no network: the books it holds and every change the person made that
//! the service has not heard of yet.
//!
//! The shelf does no I/O. The app on the device owns the file it is saved to (it is JSON), records what the person does
//! as it happens, and calls the service only when there is a network: [`Shelf::begin_sync`] makes the request, and
//! [`Shelf::finish_sync`] takes the answer. A failed sync costs nothing: the changes stay waiting and go with the next
//! one, however much later. Nothing here ever depends on being signed in.

use crate::model::{SyncHolding, SyncReply, SyncRequest, Wanted};
use quench_serde::{Deserialize, Serialize};

/// A book on the device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Local {
    pub book_id: String,
    pub format: String,
    pub status: String,
    pub percent: i32,
    pub locator: Option<String>,
    /// When the person last changed it here, in the service's seconds: set while the service has not heard of the change.
    pub at: Option<i64>,
    /// Counts the changes, so a sync that was under way while the person read on does not forget the newer one.
    pub rev: u64,
}

/// The books on a device, and what the service is yet to be told.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shelf {
    pub books: Vec<Local>,
    /// The service's clock minus the device's, in seconds, as of the last sync: dates the changes made offline.
    pub skew: i64,
}

/// A sync under way: which versions of which books went to the service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    sent: Vec<(String, u64)>,
}

/// What the device is to do after a sync.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Work {
    pub download: Vec<Wanted>,
    pub remove: Vec<String>,
}

/// What the person did to a book.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Change {
    pub status: Option<String>,
    pub percent: Option<i32>,
    pub locator: Option<String>,
}

impl Shelf {
    #[must_use]
    pub fn holds(&self, book_id: &str) -> bool {
        self.books.iter().any(|b| b.book_id == book_id)
    }

    /// How many changes the service has not heard of yet.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.books.iter().filter(|b| b.at.is_some()).count()
    }

    /// A book arrived on the device (downloaded, or put there by hand). One it holds already is left as it is.
    pub fn add(&mut self, book_id: &str, format: &str) {
        if !self.holds(book_id) {
            self.books.push(Local {
                book_id: book_id.to_string(),
                format: format.to_string(),
                status: "unread".into(),
                percent: 0,
                locator: None,
                at: None,
                rev: 0,
            });
        }
    }

    /// A book is gone from the device (the person deleted it, or the service asked and it was done).
    pub fn remove(&mut self, book_id: &str) {
        self.books.retain(|b| b.book_id != book_id);
    }

    /// The person read, or marked a book. `now` is the device's clock, in seconds since 1970. False when the book is not here.
    pub fn record(&mut self, book_id: &str, change: &Change, now: i64) -> bool {
        let skew = self.skew;
        let Some(book) = self.books.iter_mut().find(|b| b.book_id == book_id) else {
            return false;
        };
        if let Some(percent) = change.percent {
            book.percent = percent.clamp(0, 100);
        }
        book.status = match (change.status.as_deref(), change.percent) {
            (Some(named), _) => named.to_string(),
            (None, Some(p)) if p >= 100 => "read".into(),
            (None, Some(p)) if p > 0 => "reading".into(),
            _ => book.status.clone(),
        };
        match book.status.as_str() {
            "unread" => {
                book.percent = 0;
                book.locator = None;
            }
            "read" => book.percent = 100,
            _ => {}
        }
        if let Some(locator) = &change.locator
            && book.status != "unread"
        {
            book.locator = Some(locator.clone());
        }
        book.at = Some(now.saturating_add(skew));
        book.rev += 1;
        true
    }

    /// The request to send when there is a network: everything the device holds, the changes dated.
    #[must_use]
    pub fn begin_sync(&self) -> (SyncRequest, Pending) {
        let holdings = self
            .books
            .iter()
            .map(|b| SyncHolding {
                book_id: b.book_id.clone(),
                format: Some(b.format.clone()),
                status: Some(b.status.clone()),
                percent: Some(b.percent),
                locator: b.locator.clone(),
                at: b.at,
            })
            .collect();
        let sent = self
            .books
            .iter()
            .filter(|b| b.at.is_some())
            .map(|b| (b.book_id.clone(), b.rev))
            .collect();
        (SyncRequest { holdings }, Pending { sent })
    }

    /// The service answered: what it has been told is no longer waiting (unless the person read on meanwhile), and the
    /// reply says what to fetch and what to delete. `now` is the device's clock.
    pub fn finish_sync(&mut self, pending: &Pending, reply: &SyncReply, now: i64) -> Work {
        for (book_id, rev) in &pending.sent {
            if let Some(book) = self
                .books
                .iter_mut()
                .find(|b| &b.book_id == book_id && b.rev == *rev)
            {
                book.at = None;
            }
        }
        if reply.now > 0 {
            self.skew = reply.now.saturating_sub(now);
        }
        Work {
            download: reply
                .download
                .iter()
                .filter(|w| !self.holds(&w.book_id))
                .cloned()
                .collect(),
            remove: reply
                .remove
                .iter()
                .filter(|id| self.holds(id))
                .cloned()
                .collect(),
        }
    }
}
