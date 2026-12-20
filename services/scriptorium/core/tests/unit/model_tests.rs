use scriptorium_core::{STATUSES, Status};

#[quench_test::test]
fn every_status_round_trips_through_its_name() {
    for name in STATUSES {
        assert_eq!(Status::parse(name).unwrap().as_str(), name);
    }
}

#[quench_test::test]
fn an_unknown_status_is_refused() {
    assert!(Status::parse("finished").is_none());
    assert!(Status::parse("").is_none());
}
