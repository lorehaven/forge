use scriptorium_core::{SetProgress, Status};
use scriptorium_service::domain::progress::{Refused, merge};

fn report(status: Option<&str>, percent: Option<i32>) -> SetProgress {
    SetProgress {
        status: status.map(str::to_string),
        percent,
        locator: None,
    }
}

#[quench_test::test]
fn a_percentage_starts_a_book_and_finishes_it() {
    assert_eq!(
        merge(None, &report(None, Some(40))).unwrap().0,
        Status::Reading
    );
    assert_eq!(
        merge(None, &report(None, Some(100))).unwrap().0,
        Status::Read
    );
}

#[quench_test::test]
fn marking_read_fills_the_bar_and_unread_empties_it() {
    let (status, percent, _) = merge(
        Some(("reading", 30, Some("p9"))),
        &report(Some("read"), None),
    )
    .unwrap();
    assert_eq!((status, percent), (Status::Read, 100));
    let (status, percent, locator) = merge(
        Some(("reading", 30, Some("p9"))),
        &report(Some("unread"), None),
    )
    .unwrap();
    assert_eq!((status, percent, locator), (Status::Unread, 0, None));
}

#[quench_test::test]
fn a_report_without_a_status_keeps_what_was_there() {
    let (status, percent, locator) =
        merge(Some(("reading", 30, Some("p9"))), &SetProgress::default()).unwrap();
    assert_eq!(
        (status, percent, locator.as_deref()),
        (Status::Reading, 30, Some("p9"))
    );
}

#[quench_test::test]
fn nonsense_is_refused() {
    assert_eq!(
        merge(None, &report(Some("finished"), None)).unwrap_err(),
        Refused::Status
    );
    assert_eq!(
        merge(None, &report(None, Some(101))).unwrap_err(),
        Refused::Percent
    );
    assert_eq!(
        merge(None, &report(None, Some(-1))).unwrap_err(),
        Refused::Percent
    );
}
