use scriptorium_core::offline::{Change, Shelf};
use scriptorium_core::{SyncReply, Wanted};

fn reading(percent: i32) -> Change {
    Change {
        percent: Some(percent),
        ..Change::default()
    }
}

fn wanted(book: &str) -> Wanted {
    Wanted {
        book_id: book.into(),
        title: "T".into(),
        format: "epub".into(),
    }
}

#[quench_test::test]
fn what_the_person_does_offline_is_kept_dated_and_waiting() {
    let mut shelf = Shelf::default();
    shelf.add("b1", "epub");
    assert_eq!(shelf.waiting(), 0);
    assert!(shelf.record("b1", &reading(30), 1_000));
    assert!(shelf.record("b1", &reading(55), 2_000));
    assert!(!shelf.record("nope", &reading(5), 2_000));
    assert_eq!(shelf.waiting(), 1);
    let book = &shelf.books[0];
    assert_eq!(
        (book.status.as_str(), book.percent, book.at),
        ("reading", 55, Some(2_000))
    );
    let (request, _) = shelf.begin_sync();
    assert_eq!(request.holdings[0].at, Some(2_000));
    assert_eq!(request.holdings[0].percent, Some(55));
}

#[quench_test::test]
fn a_failed_sync_loses_nothing_and_a_good_one_clears_what_it_carried() {
    let mut shelf = Shelf::default();
    shelf.add("b1", "epub");
    shelf.record("b1", &reading(30), 1_000);
    // The network was down: the request was made, nothing came back. The next try carries the same change.
    let (_, _lost) = shelf.begin_sync();
    assert_eq!(shelf.waiting(), 1);
    let (request, pending) = shelf.begin_sync();
    assert_eq!(request.holdings[0].at, Some(1_000));
    let reply = SyncReply {
        now: 5_000,
        ..SyncReply::default()
    };
    shelf.finish_sync(&pending, &reply, 4_000);
    assert_eq!(shelf.waiting(), 0);
    assert_eq!(shelf.books[0].percent, 30);
    // What is not waiting any more goes undated.
    assert_eq!(shelf.begin_sync().0.holdings[0].at, None);
}

#[quench_test::test]
fn a_change_made_while_a_sync_was_under_way_still_waits() {
    let mut shelf = Shelf::default();
    shelf.add("b1", "epub");
    shelf.record("b1", &reading(30), 1_000);
    let (_, pending) = shelf.begin_sync();
    shelf.record("b1", &reading(40), 1_100);
    shelf.finish_sync(&pending, &SyncReply::default(), 1_200);
    assert_eq!(shelf.waiting(), 1);
    assert_eq!(shelf.books[0].percent, 40);
}

#[quench_test::test]
fn the_services_clock_dates_the_changes_made_after_a_long_offline_gap() {
    let mut shelf = Shelf::default();
    shelf.add("b1", "epub");
    let (_, pending) = shelf.begin_sync();
    // The device's clock is 100 s behind the service's.
    shelf.finish_sync(
        &pending,
        &SyncReply {
            now: 10_100,
            ..SyncReply::default()
        },
        10_000,
    );
    assert_eq!(shelf.skew, 100);
    shelf.record("b1", &reading(10), 20_000);
    assert_eq!(shelf.books[0].at, Some(20_100));
    // A reply without a clock leaves the skew as it was.
    let (_, pending) = shelf.begin_sync();
    shelf.finish_sync(&pending, &SyncReply::default(), 30_000);
    assert_eq!(shelf.skew, 100);
}

#[quench_test::test]
fn the_reply_says_what_to_fetch_and_to_delete_only_where_it_matters() {
    let mut shelf = Shelf::default();
    shelf.add("have", "epub");
    shelf.add("old", "epub");
    let (_, pending) = shelf.begin_sync();
    let reply = SyncReply {
        download: vec![wanted("have"), wanted("new")],
        remove: vec!["old".into(), "never-here".into()],
        now: 1,
    };
    let work = shelf.finish_sync(&pending, &reply, 1);
    assert_eq!(work.download, [wanted("new")]);
    assert_eq!(work.remove, ["old"]);
    shelf.remove("old");
    shelf.add("new", "epub");
    assert_eq!(shelf.books.len(), 2);
    assert!(shelf.holds("new") && !shelf.holds("old"));
}

#[quench_test::test]
fn marking_a_book_read_or_unread_sets_what_follows() {
    let mut shelf = Shelf::default();
    shelf.add("b1", "epub");
    shelf.record("b1", &reading(100), 1);
    assert_eq!(
        (shelf.books[0].status.as_str(), shelf.books[0].percent),
        ("read", 100)
    );
    shelf.record(
        "b1",
        &Change {
            status: Some("unread".into()),
            locator: Some("c:1:0.5".into()),
            ..Change::default()
        },
        2,
    );
    let book = &shelf.books[0];
    assert_eq!(
        (book.status.as_str(), book.percent, book.locator.clone()),
        ("unread", 0, None)
    );
    shelf.record(
        "b1",
        &Change {
            locator: Some("c:2:0.1".into()),
            percent: Some(20),
            ..Change::default()
        },
        3,
    );
    assert_eq!(shelf.books[0].locator.as_deref(), Some("c:2:0.1"));
}

#[quench_test::test]
fn the_shelf_survives_being_written_down_and_read_back() {
    let mut shelf = Shelf::default();
    shelf.add("b1", "epub");
    shelf.record("b1", &reading(30), 1_000);
    let text = quench_serde::json::to_string(&shelf);
    let back: Shelf = quench_serde::json::from_str(&text).unwrap();
    assert_eq!(back, shelf);
    assert_eq!(back.waiting(), 1);
}
