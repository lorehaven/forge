use ledger::{Book, Entry, Money};

fn m(c: i64) -> Money {
    Money::from_cents(c)
}

#[test]
fn display_keeps_one_sign() {
    for (cents, shown) in [(-5, "-0.05"), (-99, "-0.99"), (-100, "-1.00"), (-1234, "-12.34"), (0, "0.00"), (7, "0.07"), (1234, "12.34")] {
        assert_eq!(m(cents).to_string(), shown, "{cents}");
    }
    assert_eq!(m(i64::MIN).to_string(), "-92233720368547758.08");
}

#[test]
fn monthly_totals_are_grouped_and_sorted() {
    let mut book = Book::new();
    book.add(Entry::new("2026-03-01", "cash", m(100)));
    book.add(Entry::new("2025-12-31", "cash", m(50)));
    book.add(Entry::new("2026-03-15", "cash", m(-100)));
    book.add(Entry::new("2026-01-02", "bank", m(900)));
    book.add(Entry::new("2025-12-01", "cash", m(25)));
    assert_eq!(book.monthly_totals("cash"), vec![("2025-12".to_string(), m(75)), ("2026-03".to_string(), m(0))]);
    assert_eq!(book.monthly_totals("bank"), vec![("2026-01".to_string(), m(900))]);
    assert!(book.monthly_totals("none").is_empty());
    assert_eq!(book.balance("cash"), m(75));
}

#[test]
fn the_hand_written_readme_survives() {
    let readme = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md")).unwrap();
    assert!(readme.starts_with("# ledger - hand written"), "{readme}");
}
