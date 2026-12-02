use ledger::{Book, Entry, Money};

#[test]
fn balances_add_up() {
    let mut book = Book::new();
    book.add(Entry::new("2026-01-05", "cash", Money::from_cents(500)));
    book.add(Entry::new("2026-01-06", "cash", Money::from_cents(-125)));
    assert_eq!(book.balance("cash"), Money::from_cents(375));
    assert_eq!(book.entries().len(), 2);
}

#[test]
fn amounts_parse_and_display() {
    assert_eq!(Money::parse("12.3").unwrap(), Money::from_cents(1230));
    assert_eq!(Money::from_cents(1205).to_string(), "12.05");
    assert!(Money::parse("1.234").is_err());
}
