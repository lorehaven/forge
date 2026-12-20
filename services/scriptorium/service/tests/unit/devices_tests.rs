use scriptorium_service::domain::devices::{device_wins, trusted_at};

#[quench_test::test]
fn a_person_with_nothing_moves_forward_on_any_progress() {
    assert!(device_wins(None, Some(5), None, None));
    assert!(device_wins(None, None, Some("reading"), None));
    assert!(!device_wins(None, Some(0), None, None));
    assert!(!device_wins(None, None, Some("unread"), None));
}

#[quench_test::test]
fn an_undated_report_only_moves_the_person_forward() {
    let held = Some(("reading", 50, 1_000));
    assert!(device_wins(held, Some(60), None, None));
    assert!(!device_wins(held, Some(50), None, None));
    assert!(!device_wins(held, Some(20), None, None));
    assert!(device_wins(held, None, Some("read"), None));
    assert!(!device_wins(
        Some(("read", 100, 1_000)),
        None,
        Some("read"),
        None
    ));
}

#[quench_test::test]
fn a_dated_report_wins_when_it_is_newer() {
    let held = Some(("reading", 50, 1_000));
    assert!(device_wins(held, Some(10), None, Some(1_001)));
    assert!(!device_wins(held, Some(90), None, Some(1_000)));
    assert!(!device_wins(held, Some(90), None, Some(999)));
}

#[quench_test::test]
fn a_report_of_nothing_changes_nothing() {
    assert!(!device_wins(
        Some(("reading", 50, 1)),
        None,
        None,
        Some(9_999)
    ));
    assert!(!device_wins(None, None, None, None));
}

#[quench_test::test]
fn a_time_from_the_future_or_from_nowhere_is_not_believed() {
    assert_eq!(trusted_at(Some(900), 1_000), Some(900));
    assert_eq!(trusted_at(Some(5_000), 1_000), Some(1_000));
    assert_eq!(trusted_at(Some(-1), 1_000), None);
    assert_eq!(trusted_at(None, 1_000), None);
}
