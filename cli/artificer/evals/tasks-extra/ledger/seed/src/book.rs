use crate::{Entry, Money};

/// All entries, in the order they were added.
#[derive(Debug, Default)]
pub struct Book {
    entries: Vec<Entry>,
}

impl Book {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, entry: Entry) {
        self.entries.push(entry);
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The sum of an account's entries (zero for an unknown account).
    pub fn balance(&self, account: &str) -> Money {
        self.entries
            .iter()
            .filter(|e| e.account == account)
            .fold(Money::default(), |sum, e| sum + e.amount)
    }
}
