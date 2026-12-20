//! Devices: registering, queueing a book from the web, and the sync an app on the device does, against a real Postgres.

use crate::support::{READER, Shelf, database, skipped};
use quench_db::prelude::Database;
use scriptorium_core::{NewDevice, QueueBook, SyncHolding, SyncRequest};
use scriptorium_service::domain::books::{self, Filter};
use scriptorium_service::domain::devices::{self, Queued, Refused};
use scriptorium_service::domain::{progress, scan};

const SOLO1: &str =
    "ebooks/Mahanenko, Vasily/Solo/01 - Solo (2025)/Mahanenko, Vasily - Solo 01 - Solo (2025)";
const SOLO2: &str =
    "ebooks/Mahanenko, Vasily/Solo/02 - Solo (2025)/Mahanenko, Vasily - Solo 02 - Solo (2025)";

fn new(name: &str, kind: &str) -> NewDevice {
    NewDevice {
        name: name.into(),
        kind: kind.into(),
    }
}

async fn ids(db: &quench_db::prelude::Db) -> Vec<String> {
    books::list(db, READER, &Filter::default(), 100, 0)
        .await
        .unwrap()
        .books
        .into_iter()
        .map(|b| b.id)
        .collect()
}

fn queue(book: &str) -> QueueBook {
    QueueBook {
        book_id: book.into(),
        format: None,
    }
}

fn listed(book: &str) -> SyncHolding {
    SyncHolding {
        book_id: book.into(),
        ..SyncHolding::default()
    }
}

#[quench_test::test]
async fn devices_are_registered_by_name_and_only_valid_ones() {
    let Some((db, _guard)) = database().await else {
        return skipped("devices_are_registered_by_name_and_only_valid_ones");
    };
    let boox = devices::create(&db, READER, &new(" Boox Go 7 ", "eink"))
        .await
        .unwrap()
        .expect("registered");
    assert_eq!(
        (boox.name.as_str(), boox.kind.as_str(), boox.books),
        ("Boox Go 7", "eink", 0)
    );
    assert_eq!(boox.last_seen, None);
    assert_eq!(
        devices::create(&db, READER, &new("Boox Go 7", "phone"))
            .await
            .unwrap(),
        Err(Refused::Taken)
    );
    assert_eq!(
        devices::create(&db, READER, &new("", "phone"))
            .await
            .unwrap(),
        Err(Refused::Name)
    );
    assert_eq!(
        devices::create(&db, READER, &new("x", "toaster"))
            .await
            .unwrap(),
        Err(Refused::Kind)
    );
    for n in 0..19 {
        devices::create(&db, READER, &new(&format!("d{n}"), "phone"))
            .await
            .unwrap()
            .unwrap();
    }
    assert_eq!(
        devices::create(&db, READER, &new("one more", "phone"))
            .await
            .unwrap(),
        Err(Refused::TooMany)
    );
    assert_eq!(devices::list(&db, READER).await.unwrap().len(), 20);
    assert!(devices::delete(&db, READER, &boox.id).await.unwrap());
    assert!(!devices::delete(&db, READER, &boox.id).await.unwrap());
    assert!(
        devices::detail(&db, READER, &boox.id)
            .await
            .unwrap()
            .is_none()
    );
    // Someone else's device is not found.
    let other = devices::list(&db, READER).await.unwrap().remove(0);
    assert!(
        devices::detail(&db, "somebody-else", &other.id)
            .await
            .unwrap()
            .is_none()
    );
}

#[quench_test::test]
async fn a_queued_book_is_fetched_then_held_then_removed() {
    let Some((db, _guard)) = database().await else {
        return skipped("a_queued_book_is_fetched_then_held_then_removed");
    };
    let shelf = Shelf::new(&[
        &format!("{SOLO1}.epub"),
        &format!("{SOLO1}.pdf"),
        &format!("{SOLO2}.mobi"),
    ]);
    scan::run_in(&db, &shelf.root).await.unwrap();
    let all = ids(&db).await;
    let (a, b) = (all[0].clone(), all[1].clone());
    let phone = devices::create(&db, READER, &new("Pixel", "phone"))
        .await
        .unwrap()
        .unwrap();

    // The format is chosen for the kind of device; a book that is not there is refused.
    let Queued::Done(held) = devices::queue(&db, READER, &phone.id, &queue(&a))
        .await
        .unwrap()
    else {
        panic!("queued")
    };
    assert_eq!(
        (held.state.as_str(), held.format.as_str()),
        ("queued", "epub")
    );
    assert_eq!(
        devices::queue(&db, READER, &phone.id, &queue("nope"))
            .await
            .unwrap(),
        Queued::NoBook
    );
    assert_eq!(
        devices::queue(&db, READER, "nope", &queue(&a))
            .await
            .unwrap(),
        Queued::NoDevice
    );
    let pdf = QueueBook {
        book_id: a.clone(),
        format: Some("mobi".into()),
    };
    assert_eq!(
        devices::queue(&db, READER, &phone.id, &pdf).await.unwrap(),
        Queued::NoFormat
    );
    assert_eq!(devices::list(&db, READER).await.unwrap()[0].queued, 1);

    // The device syncs without it: it is told to fetch it.
    let reply = devices::sync(&db, READER, &phone.id, &SyncRequest::default())
        .await
        .unwrap()
        .unwrap();
    assert!(
        reply.now > 1_700_000_000,
        "the reply carries the service's clock"
    );
    assert_eq!(reply.download.len(), 1);
    assert_eq!(
        (
            reply.download[0].book_id.as_str(),
            reply.download[0].format.as_str()
        ),
        (a.as_str(), "epub")
    );
    assert!(reply.remove.is_empty());
    assert!(
        devices::list(&db, READER).await.unwrap()[0]
            .last_seen
            .is_some()
    );

    // Next sync it lists the book: it is held, nothing more to fetch.
    let request = SyncRequest {
        holdings: vec![listed(&a)],
    };
    let reply = devices::sync(&db, READER, &phone.id, &request)
        .await
        .unwrap()
        .unwrap();
    assert!(reply.download.is_empty() && reply.remove.is_empty());
    let detail = devices::detail(&db, READER, &phone.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((detail.device.books, detail.device.queued), (1, 0));
    assert_eq!(detail.books[0].state, "present");

    // A book the device has of its own accord is recorded too; one the library does not know is ignored.
    let request = SyncRequest {
        holdings: vec![listed(&a), listed(&b), listed("ghost")],
    };
    devices::sync(&db, READER, &phone.id, &request)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        devices::detail(&db, READER, &phone.id)
            .await
            .unwrap()
            .unwrap()
            .books
            .len(),
        2
    );

    // Removing from the web tells the device; when it stops listing the book, the row goes.
    assert!(devices::unqueue(&db, READER, &phone.id, &a).await.unwrap());
    let reply = devices::sync(&db, READER, &phone.id, &request)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reply.remove, [a.clone()]);
    let request = SyncRequest {
        holdings: vec![listed(&b)],
    };
    let reply = devices::sync(&db, READER, &phone.id, &request)
        .await
        .unwrap()
        .unwrap();
    assert!(reply.remove.is_empty());
    let detail = devices::detail(&db, READER, &phone.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        detail
            .books
            .iter()
            .map(|h| h.book_id.clone())
            .collect::<Vec<_>>(),
        [b.clone()]
    );

    // A book that is queued and then unqueued is simply dropped.
    devices::queue(&db, READER, &phone.id, &queue(&a))
        .await
        .unwrap();
    assert!(devices::unqueue(&db, READER, &phone.id, &a).await.unwrap());
    assert!(!devices::unqueue(&db, READER, &phone.id, &a).await.unwrap());
    assert_eq!(devices::list(&db, READER).await.unwrap()[0].queued, 0);
    // A device that is not there at all gets nothing.
    assert!(
        devices::sync(&db, READER, "nope", &SyncRequest::default())
            .await
            .unwrap()
            .is_none()
    );
}

#[quench_test::test]
async fn what_the_person_did_on_the_device_reaches_their_progress() {
    let Some((db, _guard)) = database().await else {
        return skipped("what_the_person_did_on_the_device_reaches_their_progress");
    };
    let shelf = Shelf::new(&[&format!("{SOLO1}.epub")]);
    scan::run_in(&db, &shelf.root).await.unwrap();
    let book = ids(&db).await.remove(0);
    let eink = devices::create(&db, READER, &new("Boox", "eink"))
        .await
        .unwrap()
        .unwrap();

    // Read 40% on the device, no date: the person had nothing, so they move forward.
    let mut held = listed(&book);
    held.percent = Some(40);
    held.locator = Some("c:2:0.5000".into());
    devices::sync(
        &db,
        READER,
        &eink.id,
        &SyncRequest {
            holdings: vec![held.clone()],
        },
    )
    .await
    .unwrap();
    let (status, percent, locator) = progress::read(&db, READER, &book).await.unwrap().unwrap();
    assert_eq!(
        (status.as_str(), percent, locator.as_deref()),
        ("reading", 40, Some("c:2:0.5000"))
    );
    let detail = devices::detail(&db, READER, &eink.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(detail.books[0].percent, 40);
    assert_eq!(detail.books[0].status, "reading");

    // An undated report behind where the person is changes nothing: the web reader got further.
    progress::set(
        &db,
        READER,
        &book,
        &scriptorium_core::SetProgress {
            percent: Some(70),
            ..Default::default()
        },
    )
    .await
    .unwrap()
    .unwrap()
    .unwrap();
    held.percent = Some(50);
    devices::sync(
        &db,
        READER,
        &eink.id,
        &SyncRequest {
            holdings: vec![held.clone()],
        },
    )
    .await
    .unwrap();
    assert_eq!(
        progress::read(&db, READER, &book).await.unwrap().unwrap().1,
        70
    );

    // A report dated after the last change wins, even backwards; one dated before does not.
    // The web reader's change is an hour old now.
    db.execute(&format!(
        "UPDATE scriptorium.progress SET updated_at = NOW() - interval '1 hour' WHERE username = '{READER}'"
    ))
    .await
    .unwrap();
    held.at = Some(1_000);
    held.percent = Some(10);
    devices::sync(
        &db,
        READER,
        &eink.id,
        &SyncRequest {
            holdings: vec![held.clone()],
        },
    )
    .await
    .unwrap();
    assert_eq!(
        progress::read(&db, READER, &book).await.unwrap().unwrap().1,
        70
    );
    // A clock far in the future counts as now: newer than an hour ago, so it still wins here.
    held.at = Some(4_000_000_000);
    devices::sync(
        &db,
        READER,
        &eink.id,
        &SyncRequest {
            holdings: vec![held.clone()],
        },
    )
    .await
    .unwrap();
    assert_eq!(
        progress::read(&db, READER, &book).await.unwrap().unwrap().1,
        10
    );

    // Marking it read on the device is carried over.
    held.at = None;
    held.percent = None;
    held.status = Some("read".into());
    devices::sync(
        &db,
        READER,
        &eink.id,
        &SyncRequest {
            holdings: vec![held],
        },
    )
    .await
    .unwrap();
    assert_eq!(
        progress::read(&db, READER, &book).await.unwrap().unwrap().0,
        "read"
    );
}

#[quench_test::test]
async fn the_book_page_shows_which_devices_have_it() {
    let Some((db, _guard)) = database().await else {
        return skipped("the_book_page_shows_which_devices_have_it");
    };
    let shelf = Shelf::new(&[&format!("{SOLO1}.epub")]);
    scan::run_in(&db, &shelf.root).await.unwrap();
    let book = ids(&db).await.remove(0);
    let boox = devices::create(&db, READER, &new("Boox", "eink"))
        .await
        .unwrap()
        .unwrap();
    devices::create(&db, READER, &new("Pixel", "phone"))
        .await
        .unwrap()
        .unwrap();
    devices::queue(&db, READER, &boox.id, &queue(&book))
        .await
        .unwrap();
    let states: Vec<(String, Option<String>)> = devices::of_book(&db, READER, &book)
        .await
        .unwrap()
        .into_iter()
        .map(|d| (d.name, d.state))
        .collect();
    assert_eq!(
        states,
        [
            ("Boox".into(), Some("queued".into())),
            ("Pixel".into(), None)
        ]
    );
}
