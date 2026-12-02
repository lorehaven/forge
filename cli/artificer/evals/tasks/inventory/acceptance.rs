use inventory::Inventory;

fn sample() -> Inventory {
    let mut inv = Inventory::new();
    inv.add("bolt", 10);
    inv.add("nut", 3);
    inv.add("washer", 0);
    inv.add("gear", 7);
    inv
}

#[test]
fn existing_behaviour_is_kept() {
    let mut inv = sample();
    assert_eq!(inv.qty("bolt"), 10);
    assert!(inv.remove("bolt", 4).is_ok());
    assert_eq!(inv.qty("bolt"), 6);
    assert!(inv.remove("nut", 4).unwrap_err().contains("not enough"));
}

#[test]
fn totals() {
    assert_eq!(sample().total_items(), 20);
    assert_eq!(Inventory::new().total_items(), 0);
}

#[test]
fn low_stock_is_sorted_and_strict() {
    let inv = sample();
    assert_eq!(inv.low_stock(7), vec!["nut".to_string(), "washer".to_string()]);
    assert_eq!(inv.low_stock(8), vec!["gear".to_string(), "nut".to_string(), "washer".to_string()]);
    assert!(inv.low_stock(0).is_empty());
    let mut inv = sample();
    inv.remove("nut", 3).unwrap();
    assert!(inv.low_stock(1).contains(&"nut".to_string()), "an item removed down to 0 is still listed");
}

#[test]
fn rename_moves_stock_or_changes_nothing() {
    let mut inv = sample();
    assert!(inv.rename("nut", "hex nut").is_ok());
    assert_eq!(inv.qty("hex nut"), 3);
    assert_eq!(inv.qty("nut"), 0);
    assert!(inv.rename("missing", "x").is_err());
    assert!(inv.rename("bolt", "gear").is_err());
    assert_eq!(inv.qty("bolt"), 10);
    assert_eq!(inv.qty("gear"), 7);
    assert_eq!(inv.total_items(), 20);
    assert!(!inv.low_stock(100).contains(&"nut".to_string()), "the old name is gone");
}
