use crate::Money;

/// One booking: a date (`YYYY-MM-DD`), an account and an amount.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub date: String,
    pub account: String,
    pub amount: Money,
}

impl Entry {
    pub fn new(date: &str, account: &str, amount: Money) -> Self {
        Self {
            date: date.to_string(),
            account: account.to_string(),
            amount,
        }
    }
}
