//! A tiny stock keeper.

use std::collections::HashMap;

#[derive(Debug, Default)]
pub struct Inventory {
    items: HashMap<String, u32>,
}

impl Inventory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add `qty` units of `name`.
    pub fn add(&mut self, name: &str, qty: u32) {
        *self.items.entry(name.to_string()).or_insert(0) += qty;
    }

    /// Remove `qty` units of `name`; fails when there is not enough stock.
    pub fn remove(&mut self, name: &str, qty: u32) -> Result<(), String> {
        let have = self.qty(name);
        if have < qty {
            return Err(format!("not enough {name}: have {have}, need {qty}"));
        }
        self.items.insert(name.to_string(), have - qty);
        Ok(())
    }

    /// Units in stock (0 for unknown items).
    pub fn qty(&self, name: &str) -> u32 {
        self.items.get(name).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_remove_qty() {
        let mut inv = Inventory::new();
        inv.add("bolt", 5);
        inv.add("bolt", 2);
        assert_eq!(inv.qty("bolt"), 7);
        assert!(inv.remove("bolt", 3).is_ok());
        assert!(inv.remove("bolt", 10).is_err());
        assert_eq!(inv.qty("nut"), 0);
    }
}
