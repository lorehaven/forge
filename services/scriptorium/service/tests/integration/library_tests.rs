//! Reading a folder of books into the library and browsing it, against a real Postgres.

use crate::support::{READER, Shelf, database, skipped};
use quench_db::prelude::Database;
use scriptorium_core::SetProgress;
use scriptorium_service::domain::books::{self, Filter};
use scriptorium_service::domain::{facets, progress, scan};

const SOLO1: &str =
    "ebooks/Mahanenko, Vasily/Solo/01 - Solo (2025)/Mahanenko, Vasily - Solo 01 - Solo (2025)";
const SOLO2: &str =
    "ebooks/Mahanenko, Vasily/Solo/02 - Solo (2025)/Mahanenko, Vasily - Solo 02 - Solo (2025)";
const KITE: &str =
    "ebooks/Hosseini, Khaled/The Kite Runner (2009)/Hosseini, Khaled - The Kite Runner (2009)";

/// An EPUB with a package file that names a series and a cover.
fn epub(title: &str, series: Option<(&str, &str)>) -> Vec<u8> {
    let mut zip = quench_archive::zip::Writer::new();
    zip.add("mimetype", b"application/epub+zip").unwrap();
    zip.add(
        "META-INF/container.xml",
        br#"<container><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
    )
    .unwrap();
    let series = series.map_or(String::new(), |(name, index)| {
        format!(r#"<meta name="calibre:series" content="{name}"/><meta name="calibre:series_index" content="{index}"/>"#)
    });
    let opf = format!(
        r#"<package><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title>{series}<meta name="cover" content="c"/></metadata><manifest><item id="c" href="img/cover.jpg" media-type="image/jpeg"/></manifest></package>"#
    );
    zip.add("OEBPS/content.opf", opf.as_bytes()).unwrap();
    zip.add("OEBPS/img/cover.jpg", b"\xFF\xD8jpeg").unwrap();
    zip.finish().unwrap()
}

#[quench_test::test]
async fn an_epub_fills_in_a_series_a_weak_title_and_a_cover() {
    let Some((db, _guard)) = database().await else {
        return skipped("an_epub_fills_in_a_series_a_weak_title_and_a_cover");
    };
    let shelf = Shelf::new(&[]);
    let weak =
        "ebooks/Wong, Tao/Climbing/01 - Climbing (2023)/Wong, Tao - Climbing 01 - Climbing (2023)";
    let loose = "ebooks/Hosseini, Khaled/Thing (2020)/Hosseini, Khaled - Thing (2020)";
    shelf.put_bytes(&format!("{weak}.epub"), &epub("Climbing the Ranks", None));
    shelf.put_bytes(
        &format!("{loose}.epub"),
        &epub("Another Title", Some(("The Things", "3.0"))),
    );
    scan::run_in(&db, &shelf.root).await.expect("scan");

    let page = books::list(&db, READER, &Filter::default(), 100, 0)
        .await
        .unwrap();
    let weak_book = page
        .books
        .iter()
        .find(|b| b.series.as_ref().is_some_and(|s| s.name == "Climbing"))
        .expect("weak");
    assert_eq!(weak_book.title, "Climbing the Ranks");
    assert!(weak_book.has_cover);
    let loose_book = page
        .books
        .iter()
        .find(|b| b.title == "Thing")
        .expect("the folder's title stays where it is not weak");
    assert_eq!(
        (
            loose_book.series.as_ref().unwrap().name.as_str(),
            loose_book.series_index
        ),
        ("The Things", Some(3))
    );
    assert!(matches!(
        books::cover(&db, &loose_book.id).await.unwrap(),
        Some(books::Cover::Cached(_))
    ));

    // The EPUB is not opened again while it is unchanged, and what it said still holds after a rescan.
    scan::run_in(&db, &shelf.root).await.unwrap();
    let titles = all(&db, &Filter::default()).await;
    assert!(
        titles.contains(&"Climbing the Ranks".to_string()),
        "{titles:?}"
    );
    assert!(titles.contains(&"Thing".to_string()), "{titles:?}");
    let again = books::list(&db, READER, &Filter::default(), 100, 0)
        .await
        .unwrap();
    assert!(
        again
            .books
            .iter()
            .all(|b| b.series.is_some() && b.has_cover)
    );
    for book in [weak_book, loose_book] {
        if let Some(books::Cover::Cached(name)) = books::cover(&db, &book.id).await.unwrap() {
            let _ = std::fs::remove_file(scriptorium_service::domain::db::covers_dir().join(name));
        }
    }
}

fn shelf() -> Shelf {
    Shelf::new(&[
        &format!("{SOLO1}.epub"),
        &format!("{SOLO1}.pdf"),
        &format!("{SOLO2}.epub"),
        &format!("{KITE}.epub"),
        "psychology/Aronson E. - Człowiek istota społeczna.pdf",
    ])
}

async fn all(db: &quench_db::prelude::Db, filter: &Filter) -> Vec<String> {
    books::list(db, READER, filter, 100, 0)
        .await
        .expect("list")
        .books
        .into_iter()
        .map(|b| b.title)
        .collect()
}

#[quench_test::test]
async fn a_scan_turns_the_folder_into_books_with_their_formats() {
    let Some((db, _guard)) = database().await else {
        return skipped("a_scan_turns_the_folder_into_books_with_their_formats");
    };
    let shelf = shelf();
    let report = scan::run_in(&db, &shelf.root).await.expect("scan");
    assert_eq!((report.books, report.files, report.missing), (4, 5, 0));

    let page = books::list(&db, READER, &Filter::default(), 100, 0)
        .await
        .expect("list");
    assert_eq!(page.total, 4);
    let solo = page
        .books
        .iter()
        .find(|b| b.title == "Solo" && b.series_index == Some(1))
        .expect("solo 1");
    assert_eq!(solo.formats, ["epub", "pdf"]);
    assert_eq!(solo.authors[0].name, "Mahanenko, Vasily");
    assert_eq!(solo.series.as_ref().unwrap().name, "Solo");
    assert_eq!(solo.collection.name, "ebooks");
    assert_eq!(solo.status, "unread");
}

#[quench_test::test]
async fn scanning_twice_changes_nothing_and_a_removed_book_is_marked_missing() {
    let Some((db, _guard)) = database().await else {
        return skipped("scanning_twice_changes_nothing_and_a_removed_book_is_marked_missing");
    };
    let shelf = shelf();
    scan::run_in(&db, &shelf.root).await.expect("scan");
    let before = books::list(&db, READER, &Filter::default(), 100, 0)
        .await
        .unwrap();
    scan::run_in(&db, &shelf.root).await.expect("scan again");
    let after = books::list(&db, READER, &Filter::default(), 100, 0)
        .await
        .unwrap();
    assert_eq!(
        before.books.iter().map(|b| &b.id).collect::<Vec<_>>(),
        after.books.iter().map(|b| &b.id).collect::<Vec<_>>()
    );

    shelf.remove(&format!("{KITE}.epub"));
    let report = scan::run_in(&db, &shelf.root)
        .await
        .expect("scan after removal");
    assert_eq!(report.missing, 1);
    assert!(
        !all(&db, &Filter::default())
            .await
            .contains(&"The Kite Runner".to_string())
    );

    shelf.put(&format!("{KITE}.epub"));
    scan::run_in(&db, &shelf.root)
        .await
        .expect("scan after it came back");
    assert!(
        all(&db, &Filter::default())
            .await
            .contains(&"The Kite Runner".to_string())
    );
}

#[quench_test::test]
async fn books_are_browsed_by_author_series_collection_tag_and_text() {
    let Some((db, _guard)) = database().await else {
        return skipped("books_are_browsed_by_author_series_collection_tag_and_text");
    };
    let shelf = shelf();
    scan::run_in(&db, &shelf.root).await.expect("scan");

    let authors = facets::authors(&db, "").await.unwrap();
    assert_eq!(
        authors
            .iter()
            .map(|a| (a.name.as_str(), a.count))
            .collect::<Vec<_>>(),
        [
            ("Aronson, E.", 1),
            ("Hosseini, Khaled", 1),
            ("Mahanenko, Vasily", 2),
        ]
    );
    let mahanenko = authors
        .iter()
        .find(|a| a.name == "Mahanenko, Vasily")
        .unwrap();
    let by_author = Filter {
        author: Some(mahanenko.id.clone()),
        ..Filter::default()
    };
    assert_eq!(all(&db, &by_author).await, ["Solo", "Solo"]);

    let series = facets::series(&db, "").await.unwrap();
    assert_eq!(series.len(), 1);
    let by_series = Filter {
        series: Some(series[0].id.clone()),
        ..Filter::default()
    };
    assert_eq!(all(&db, &by_series).await.len(), 2);

    let collections = facets::collections(&db).await.unwrap();
    assert_eq!(
        collections
            .iter()
            .map(|c| (c.name.as_str(), c.count))
            .collect::<Vec<_>>(),
        [("ebooks", 3), ("psychology", 1)]
    );
    let by_collection = Filter {
        collection: Some("psychology".into()),
        ..Filter::default()
    };
    assert_eq!(
        all(&db, &by_collection).await,
        ["Człowiek istota społeczna"]
    );

    let kite = books::list(
        &db,
        READER,
        &Filter {
            text: Some("kite".into()),
            ..Filter::default()
        },
        10,
        0,
    )
    .await
    .unwrap();
    assert_eq!(kite.books.len(), 1);
    assert!(
        books::set_tags(
            &db,
            &kite.books[0].id,
            &["classic".into(), " favourite ".into(), String::new()]
        )
        .await
        .unwrap()
    );
    let tags = facets::tags(&db, "").await.unwrap();
    assert_eq!(
        tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        ["classic", "favourite"]
    );
    let by_tag = Filter {
        tag: Some("classic".into()),
        ..Filter::default()
    };
    assert_eq!(all(&db, &by_tag).await, ["The Kite Runner"]);

    // A library (a collection) narrows the lists of authors, series and tags to its books.
    let names = |list: Vec<scriptorium_core::Author>| -> Vec<String> {
        list.into_iter().map(|a| a.name).collect()
    };
    assert_eq!(
        names(facets::authors(&db, "psychology").await.unwrap()),
        ["Aronson, E."]
    );
    assert_eq!(
        names(facets::authors(&db, "ebooks").await.unwrap()),
        ["Hosseini, Khaled", "Mahanenko, Vasily"]
    );
    assert!(facets::series(&db, "psychology").await.unwrap().is_empty());
    assert_eq!(facets::series(&db, "ebooks").await.unwrap().len(), 1);
    assert!(facets::tags(&db, "psychology").await.unwrap().is_empty());
    assert_eq!(facets::tags(&db, "ebooks").await.unwrap().len(), 2);
    assert!(facets::authors(&db, "nowhere").await.unwrap().is_empty());
    let by_name = Filter {
        text: Some("Mahanenko".into()),
        ..Filter::default()
    };
    assert_eq!(all(&db, &by_name).await.len(), 2);
    assert!(!books::set_tags(&db, "no-such-book", &[]).await.unwrap());
}

#[quench_test::test]
async fn reading_state_is_kept_per_person_and_narrows_the_list() {
    let Some((db, _guard)) = database().await else {
        return skipped("reading_state_is_kept_per_person_and_narrows_the_list");
    };
    let shelf = shelf();
    scan::run_in(&db, &shelf.root).await.expect("scan");
    let page = books::list(&db, READER, &Filter::default(), 100, 0)
        .await
        .unwrap();
    let solo = page
        .books
        .iter()
        .find(|b| b.series_index == Some(1))
        .unwrap();

    let started = SetProgress {
        percent: Some(40),
        locator: Some("epubcfi(/6/8)".into()),
        ..SetProgress::default()
    };
    let state = progress::set(&db, READER, &solo.id, &started)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            state.status.as_str(),
            state.percent,
            state.locator.as_deref()
        ),
        ("reading", 40, Some("epubcfi(/6/8)"))
    );
    let reading = Filter {
        status: Some("reading".into()),
        ..Filter::default()
    };
    assert_eq!(all(&db, &reading).await, ["Solo"]);
    assert_eq!(
        books::read(&db, READER, &solo.id)
            .await
            .unwrap()
            .unwrap()
            .percent,
        40
    );

    let done = SetProgress {
        status: Some("read".into()),
        ..SetProgress::default()
    };
    progress::set(&db, READER, &solo.id, &done)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let read = Filter {
        status: Some("read".into()),
        ..Filter::default()
    };
    assert_eq!(all(&db, &read).await, ["Solo"]);
    let unread = Filter {
        status: Some("unread".into()),
        ..Filter::default()
    };
    assert_eq!(all(&db, &unread).await.len(), 3);

    assert!(
        progress::set(&db, READER, "no-such-book", &done)
            .await
            .unwrap()
            .is_none()
    );
    let nonsense = SetProgress {
        percent: Some(500),
        ..SetProgress::default()
    };
    assert!(
        progress::set(&db, READER, &solo.id, &nonsense)
            .await
            .unwrap()
            .unwrap()
            .is_err()
    );
}

#[quench_test::test]
async fn a_book_edited_by_hand_keeps_its_edits_through_a_rescan() {
    let Some((db, _guard)) = database().await else {
        return skipped("a_book_edited_by_hand_keeps_its_edits_through_a_rescan");
    };
    let shelf = shelf();
    scan::run_in(&db, &shelf.root).await.expect("scan");
    db.execute("UPDATE scriptorium.books SET title = 'My title', locked = TRUE WHERE title = 'The Kite Runner'")
        .await
        .expect("edit");
    scan::run_in(&db, &shelf.root).await.expect("rescan");
    assert!(
        all(&db, &Filter::default())
            .await
            .contains(&"My title".to_string())
    );
}

#[quench_test::test]
async fn an_author_is_renamed_by_hand_and_a_rescan_keeps_it() {
    let Some((db, _guard)) = database().await else {
        return skipped("an_author_is_renamed_by_hand_and_a_rescan_keeps_it");
    };
    let shelf = Shelf::new(&[
        "ebooks/Le Guin, Ursula K/Dispossessed (1974)/Le Guin, Ursula K - Dispossessed (1974).epub",
    ]);
    scan::run_in(&db, &shelf.root).await.expect("scan");
    let author = facets::authors(&db, "").await.unwrap().remove(0);
    // The heuristic takes the last word of "Ursula K Le Guin" ... whatever it did, a person can put it right.
    let fixed = facets::rename_author(&db, &author.id, " Ursula K. ", "Le  Guin")
        .await
        .unwrap()
        .expect("found");
    assert_eq!(
        (
            fixed.name.as_str(),
            fixed.given.as_str(),
            fixed.surname.as_str()
        ),
        ("Le Guin, Ursula K.", "Ursula K.", "Le Guin")
    );
    assert_eq!(fixed.count, 1);
    // The books show the name the same way.
    let page = books::list(&db, READER, &Filter::default(), 10, 0)
        .await
        .unwrap();
    assert_eq!(page.books[0].authors[0].name, "Le Guin, Ursula K.");
    // A rescan finds the same author and leaves the name alone.
    scan::run_in(&db, &shelf.root).await.expect("rescan");
    let again = facets::authors(&db, "").await.unwrap();
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].name, "Le Guin, Ursula K.");
    assert!(
        facets::rename_author(&db, "nobody", "A", "B")
            .await
            .unwrap()
            .is_none()
    );
}
