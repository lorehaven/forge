//! The metadata sync against a stand-in for Open Library and Wikipedia, and a real Postgres.

use crate::support::{READER, Shelf, database, skipped};
use scriptorium_service::domain::books::{self, Cover, Filter};
use scriptorium_service::domain::jobs::Jobs;
use scriptorium_service::domain::metadata::{self, Sources};
use scriptorium_service::domain::{facets, scan};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

type Answer = Option<(u16, String, Vec<u8>)>;

/// A server that answers each request with what `route` says for its target (path and query), and counts them.
struct Stub {
    address: String,
    requests: Arc<AtomicUsize>,
}

impl Stub {
    fn start(route: impl Fn(&str) -> Answer + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&requests);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut buffer = [0_u8; 4096];
                let n = stream.read(&mut buffer).unwrap_or(0);
                let head = String::from_utf8_lossy(&buffer[..n]).to_string();
                let target = head
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .replace('+', " ")
                    .replace("%20", " ");
                seen.fetch_add(1, Ordering::SeqCst);
                let (status, kind, body) =
                    route(&target).unwrap_or_else(|| (404, "text/plain".into(), b"no".to_vec()));
                let head = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        Self { address, requests }
    }

    fn count(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

fn jpeg() -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0];
    bytes.resize(3000, 7);
    bytes
}

fn json(body: &str) -> Answer {
    Some((200, "application/json".into(), body.as_bytes().to_vec()))
}

fn picture() -> Answer {
    Some((200, "image/jpeg".into(), jpeg()))
}

/// What the catalogues know: Stephen King and his book "It" at Open Library, John Roe's portrait at Wikipedia (whose `Roe` page
/// at Open Library is someone else), nothing of Jane Doe, and a "Lone Wolf" where a book called "A Lone Book" was asked for.
fn catalogues(wikipedia: String) -> impl Fn(&str) -> Answer + Send + 'static {
    move |target: &str| {
        if target.starts_with("/search/authors.json") {
            return if target.contains("Stephen King") {
                json(r#"{"docs":[{"key":"OL1A","name":"Stephen King"}]}"#)
            } else if target.contains("John Roe") {
                json(r#"{"docs":[{"key":"OL2A","name":"Richard Roe"}]}"#)
            } else {
                json(r#"{"docs":[]}"#)
            };
        }
        if target.starts_with("/a/olid/OL1A-L.jpg") {
            return picture();
        }
        if target.starts_with("/search.json") {
            return if target.contains("title=It&") || target.ends_with("title=It") {
                json(r#"{"docs":[{"title":"It","author_name":["Stephen King"],"cover_i":7}]}"#)
            } else if target.contains("Lone") {
                json(r#"{"docs":[{"title":"Lone Wolf","author_name":["John Roe"],"cover_i":8}]}"#)
            } else {
                json(r#"{"docs":[]}"#)
            };
        }
        if target.starts_with("/b/id/7-L.jpg") {
            return picture();
        }
        if target.starts_with("/b/id/8-L.jpg") {
            return picture();
        }
        if target.starts_with("/api/rest_v1/page/summary/John_Roe") {
            return json(&format!(
                r#"{{"type":"standard","title":"John Roe","description":"American novelist","thumbnail":{{"source":"{wikipedia}/img/roe.jpg"}}}}"#
            ));
        }
        if target.starts_with("/api/rest_v1/page/summary/") {
            return Some((404, "text/plain".into(), b"none".to_vec()));
        }
        if target.starts_with("/img/roe.jpg") {
            return picture();
        }
        None
    }
}

fn point_at(stub: &Stub, covers: &std::path::Path) {
    quench_core::env::set("OPENLIBRARY_URL", &stub.address);
    quench_core::env::set("OPENLIBRARY_COVERS_URL", &stub.address);
    quench_core::env::set("WIKIPEDIA_URL", &stub.address);
    quench_core::env::set("METADATA_DELAY_MS", "0");
    quench_core::env::set("COVERS_DIR", covers.to_str().unwrap());
}

async fn sync(db: &quench_db::prelude::Db, retry: bool) -> scriptorium_core::Job {
    let jobs = Jobs::default();
    let db = db.clone();
    assert!(jobs.start("metadata", move |log| async move {
        metadata::run(&db, &Sources::from_env(), retry, &log).await
    }));
    for _ in 0..200 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if !jobs.running() {
            break;
        }
    }
    let job = jobs.read(0);
    assert!(!job.running, "the sync did not finish: {}", job.log);
    job
}

#[quench_test::test]
async fn the_sync_finds_what_the_catalogues_plainly_have_and_leaves_the_rest() {
    let Some((db, _guard)) = database().await else {
        return skipped("the_sync_finds_what_the_catalogues_plainly_have_and_leaves_the_rest");
    };
    let covers = std::env::temp_dir().join(format!("covers-{}", quench_core::uuid::Uuid::new_v4()));
    let shelf = Shelf::new(&[
        "ebooks/King, Stephen/It (1986)/King, Stephen - It (1986).epub",
        "ebooks/Roe, John/A Lone Book (2020)/Roe, John - A Lone Book (2020).epub",
        "ebooks/Doe, Jane/Nothing Here (2021)/Doe, Jane - Nothing Here (2021).epub",
    ]);
    scan::run_in(&db, &shelf.root).await.expect("scan");
    // The stand-in names its own address in the Wikipedia answer (the portrait's link), so the route learns it once it is up.
    let holder = Arc::new(std::sync::Mutex::new(String::new()));
    let seen = Arc::clone(&holder);
    let stub = Stub::start(move |target| {
        let base = seen.lock().unwrap().clone();
        catalogues(base)(target)
    });
    holder.lock().unwrap().clone_from(&stub.address);
    point_at(&stub, &covers);

    let authors = facets::authors(&db, "").await.unwrap();
    let king = authors.iter().find(|a| a.surname == "King").expect("king");
    assert_eq!(
        (king.given.as_str(), king.name.as_str()),
        ("Stephen", "King, Stephen")
    );
    assert!(authors.iter().all(|a| !a.has_photo));

    let job = sync(&db, false).await;
    assert_eq!(job.error, None, "{}", job.log);
    assert!(
        job.log.contains("Stephen King: photo from openlibrary"),
        "{}",
        job.log
    );
    assert!(
        job.log.contains("John Roe: photo from wikipedia"),
        "{}",
        job.log
    );
    assert!(job.log.contains("Jane Doe: none found"), "{}", job.log);

    let authors = facets::authors(&db, "").await.unwrap();
    let has = |surname: &str| {
        authors
            .iter()
            .find(|a| a.surname == surname)
            .unwrap()
            .has_photo
    };
    assert!(has("King") && has("Roe") && !has("Doe"));
    // Sorted by surname.
    let surnames: Vec<&str> = authors.iter().map(|a| a.surname.as_str()).collect();
    assert_eq!(surnames, ["Doe", "King", "Roe"]);
    let king_id = authors
        .iter()
        .find(|a| a.surname == "King")
        .unwrap()
        .id
        .clone();
    let name = facets::author_photo(&db, &king_id)
        .await
        .unwrap()
        .expect("a photo");
    assert!(covers.join(&name).is_file());

    // The book the catalogue knows gets its cover; "Lone Wolf" is not "A Lone Book", so that one stays without.
    let page = books::list(&db, READER, &Filter::default(), 100, 0)
        .await
        .unwrap();
    let book = |title: &str| {
        page.books
            .iter()
            .find(|b| b.title == title)
            .unwrap()
            .clone()
    };
    assert!(book("It").has_cover);
    assert!(!book("A Lone Book").has_cover);
    assert!(!book("Nothing Here").has_cover);
    match books::cover(&db, &book("It").id).await.unwrap() {
        Some(Cover::Cached(name)) => assert!(covers.join(name).is_file()),
        other => panic!("expected a fetched cover, got {other:?}"),
    }

    // A second run asks about nobody it already asked about: what has nothing is noted for a month.
    let before = stub.count();
    let again = sync(&db, false).await;
    assert!(
        again.log.contains("authors without a photo to look for: 0"),
        "{}",
        again.log
    );
    assert!(
        again.log.contains("books without a cover to look for: 0"),
        "{}",
        again.log
    );
    assert_eq!(stub.count(), before);
    // Unless it is asked to retry.
    let retried = sync(&db, true).await;
    assert!(
        retried
            .log
            .contains("authors without a photo to look for: 1"),
        "{}",
        retried.log
    );
    assert!(stub.count() > before);
    let _ = std::fs::remove_dir_all(covers);
}

#[quench_test::test]
async fn a_catalogue_that_does_not_answer_stops_the_run_and_leaves_the_authors_unmarked() {
    let Some((db, _guard)) = database().await else {
        return skipped(
            "a_catalogue_that_does_not_answer_stops_the_run_and_leaves_the_authors_unmarked",
        );
    };
    let covers = std::env::temp_dir().join(format!("covers-{}", quench_core::uuid::Uuid::new_v4()));
    let files: Vec<String> = (0..12)
        .map(|i| {
            format!(
                "ebooks/Writer{i:02}, Ann/Book {i} (2020)/Writer{i:02}, Ann - Book {i} (2020).epub"
            )
        })
        .collect();
    let shelf = Shelf::new(&files.iter().map(String::as_str).collect::<Vec<_>>());
    scan::run_in(&db, &shelf.root).await.expect("scan");
    quench_core::env::set("OPENLIBRARY_URL", "http://127.0.0.1:1");
    quench_core::env::set("OPENLIBRARY_COVERS_URL", "http://127.0.0.1:1");
    quench_core::env::set("WIKIPEDIA_URL", "http://127.0.0.1:1");
    quench_core::env::set("METADATA_DELAY_MS", "0");
    quench_core::env::set("COVERS_DIR", covers.to_str().unwrap());

    let job = sync(&db, false).await;
    assert!(
        job.error
            .as_deref()
            .is_some_and(|e| e.contains("do not answer")),
        "{job:?}"
    );
    // Nothing was noted as "looked for", so the next run (with the network back) tries them all.
    let again = sync(&db, false).await;
    assert!(
        again
            .log
            .contains("authors without a photo to look for: 12"),
        "{}",
        again.log
    );
}

/// A catalogue that knows a long title under somebody else's name, a short title under two covers, and a long title under two.
fn loose_catalogue() -> impl Fn(&str) -> Answer + Send + 'static {
    |target: &str| {
        if target.starts_with("/search.json") {
            // The strict search names an author; only the title-only one is answered.
            if target.contains("author=") {
                return json(r#"{"docs":[]}"#);
            }
            return if target.contains("Zebras") {
                json(
                    r#"{"docs":[{"title":"Why Zebras Never Get Ulcers Really","author_name":["Somebody Else"],"cover_i":9}]}"#,
                )
            } else if target.contains("Quiet") {
                json(
                    r#"{"docs":[{"title":"The Quiet Study of Many Minds","author_name":["A One"],"cover_i":10},{"title":"The Quiet Study of Many Minds","author_name":["B Two"],"cover_i":11}]}"#,
                )
            } else {
                json(
                    r#"{"docs":[{"title":"Clinical Psychology","author_name":["A One"],"cover_i":12}]}"#,
                )
            };
        }
        if target.starts_with("/b/id/") {
            return picture();
        }
        None
    }
}

#[quench_test::test]
async fn a_long_title_alone_may_find_a_cover_but_a_short_or_a_shared_one_may_not() {
    let Some((db, _guard)) = database().await else {
        return skipped("a_long_title_alone_may_find_a_cover_but_a_short_or_a_shared_one_may_not");
    };
    let covers = std::env::temp_dir().join(format!("covers-{}", quench_core::uuid::Uuid::new_v4()));
    let shelf = Shelf::new(&[
        "ebooks/Roe, John/Why Zebras Never Get Ulcers Really (2020)/Roe, John - Why Zebras Never Get Ulcers Really (2020).epub",
        "ebooks/Roe, John/Clinical Psychology (2020)/Roe, John - Clinical Psychology (2020).epub",
        "ebooks/Roe, John/The Quiet Study of Many Minds (2020)/Roe, John - The Quiet Study of Many Minds (2020).epub",
    ]);
    scan::run_in(&db, &shelf.root).await.expect("scan");
    let stub = Stub::start(loose_catalogue());
    point_at(&stub, &covers);
    let job = sync(&db, false).await;
    assert_eq!(job.error, None, "{}", job.log);
    assert!(
        job.log
            .contains("Why Zebras Never Get Ulcers Really: cover from openlibrary-title"),
        "{}",
        job.log
    );
    assert!(
        job.log.contains("Clinical Psychology: none found"),
        "{}",
        job.log
    );
    assert!(
        job.log
            .contains("The Quiet Study of Many Minds: none found"),
        "{}",
        job.log
    );
    let page = books::list(&db, READER, &Filter::default(), 100, 0)
        .await
        .unwrap();
    let has = |title: &str| {
        page.books
            .iter()
            .find(|b| b.title == title)
            .unwrap()
            .has_cover
    };
    assert!(has("Why Zebras Never Get Ulcers Really"));
    assert!(!has("Clinical Psychology") && !has("The Quiet Study of Many Minds"));
    let _ = std::fs::remove_dir_all(covers);
}

#[quench_test::test]
async fn a_cover_put_by_hand_wins_survives_a_rescan_and_can_be_taken_off() {
    use scriptorium_service::domain::metadata::CoverChange;
    let Some((db, _guard)) = database().await else {
        return skipped("a_cover_put_by_hand_wins_survives_a_rescan_and_can_be_taken_off");
    };
    let covers = std::env::temp_dir().join(format!("covers-{}", quench_core::uuid::Uuid::new_v4()));
    quench_core::env::set("COVERS_DIR", covers.to_str().unwrap());
    let shelf = Shelf::new(&["ebooks/Roe, John/Plain (2020)/Roe, John - Plain (2020).epub"]);
    scan::run_in(&db, &shelf.root).await.expect("scan");
    let page = books::list(&db, READER, &Filter::default(), 10, 0)
        .await
        .unwrap();
    let id = page.books[0].id.clone();
    assert!(!page.books[0].has_cover && page.books[0].cover_rev == 0);

    // Not a picture, or not a book: refused. A book with nothing to take off says so.
    assert_eq!(
        metadata::set_cover(
            &db,
            &id,
            b"<html>not a picture, but long enough to pass a size test, certainly".repeat(10)
        )
        .await
        .unwrap(),
        CoverChange::NotAPicture
    );
    assert_eq!(
        metadata::set_cover(&db, "nobody", jpeg()).await.unwrap(),
        CoverChange::NoSuchBook
    );
    assert_eq!(
        metadata::remove_cover(&db, &id).await.unwrap(),
        CoverChange::NotRemovable
    );

    assert_eq!(
        metadata::set_cover(&db, &id, jpeg()).await.unwrap(),
        CoverChange::Done
    );
    let book = books::read(&db, READER, &id).await.unwrap().unwrap();
    assert!(book.has_cover && book.cover_rev > 0);
    let name = match books::cover(&db, &id).await.unwrap() {
        Some(Cover::Cached(name)) => name,
        other => panic!("expected a chosen cover, got {other:?}"),
    };
    assert_eq!(name, format!("manual/{id}.jpg"));
    assert!(covers.join(&name).is_file());

    // A rescan leaves it, and the sync does not look for another.
    scan::run_in(&db, &shelf.root).await.expect("rescan");
    assert!(
        books::read(&db, READER, &id)
            .await
            .unwrap()
            .unwrap()
            .has_cover
    );
    let stub = Stub::start(|_| None);
    point_at(&stub, &covers);
    let job = sync(&db, true).await;
    assert!(
        job.log.contains("books without a cover to look for: 0"),
        "{}",
        job.log
    );

    // Put on again as a PNG: the old file goes.
    let mut png = vec![0x89, b'P', b'N', b'G'];
    png.resize(500, 3);
    assert_eq!(
        metadata::set_cover(&db, &id, png).await.unwrap(),
        CoverChange::Done
    );
    assert!(covers.join(format!("manual/{id}.png")).is_file());
    assert!(!covers.join(&name).exists());

    assert_eq!(
        metadata::remove_cover(&db, &id).await.unwrap(),
        CoverChange::Done
    );
    let book = books::read(&db, READER, &id).await.unwrap().unwrap();
    assert!(!book.has_cover && book.cover_rev == 0);
    assert!(!covers.join(format!("manual/{id}.png")).exists());
    let _ = std::fs::remove_dir_all(covers);
}

/// A one-page PDF with a dark box on it: enough for `pdftoppm` to draw something.
const PDF: &[u8] = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 300]/Contents 4 0 R>>endobj\n4 0 obj<</Length 36>>stream\n0.2 g 20 20 160 260 re f\nendstream\nendobj\ntrailer<</Root 1 0 R/Size 5>>\n%%EOF\n";

fn has_pdftoppm() -> bool {
    std::process::Command::new("pdftoppm")
        .arg("-v")
        .output()
        .is_ok()
}

#[quench_test::test]
async fn the_first_page_of_a_pdf_is_the_last_resort_cover_and_stays_off_once_taken_off() {
    use scriptorium_service::domain::metadata::CoverChange;
    let Some((db, _guard)) = database().await else {
        return skipped(
            "the_first_page_of_a_pdf_is_the_last_resort_cover_and_stays_off_once_taken_off",
        );
    };
    if !has_pdftoppm() {
        return skipped(
            "the_first_page_of_a_pdf_is_the_last_resort_cover_and_stays_off_once_taken_off (no pdftoppm)",
        );
    }
    let covers = std::env::temp_dir().join(format!("covers-{}", quench_core::uuid::Uuid::new_v4()));
    let shelf = Shelf::new(&["psychology/Roe, John - Only A Pdf Here.epub"]);
    shelf.put_bytes("psychology/Roe, John - Only A Pdf Here.pdf", PDF);
    shelf.put_bytes(
        "psychology/Roe, John - Broken File.pdf",
        b"not a pdf at all",
    );
    quench_core::env::set("BOOKS_DIR", shelf.root.to_str().unwrap());
    scan::run_in(&db, &shelf.root).await.expect("scan");
    let stub = Stub::start(|_| None);
    point_at(&stub, &covers);

    let job = sync(&db, false).await;
    assert_eq!(job.error, None, "{}", job.log);
    assert!(
        job.log.contains("books without a cover that have a PDF: 2"),
        "{}",
        job.log
    );
    assert!(
        job.log
            .contains("Only A Pdf Here: the first page of the PDF used"),
        "{}",
        job.log
    );
    assert!(
        job.log
            .contains("Broken File: the first page could not be read"),
        "{}",
        job.log
    );
    let page = books::list(&db, READER, &Filter::default(), 10, 0)
        .await
        .unwrap();
    let book = |t: &str| page.books.iter().find(|b| b.title == t).unwrap().clone();
    let good = book("Only A Pdf Here");
    assert!(good.has_cover && good.cover_rev > 0);
    assert!(!book("Broken File").has_cover);
    assert!(covers.join(format!("pdf/{}.jpg", good.id)).is_file());

    // Taken off, it is not made again by the next run.
    assert_eq!(
        metadata::remove_cover(&db, &good.id).await.unwrap(),
        CoverChange::Done
    );
    assert!(!covers.join(format!("pdf/{}.jpg", good.id)).exists());
    let again = sync(&db, true).await;
    assert!(
        again
            .log
            .contains("books without a cover that have a PDF: 1"),
        "{}",
        again.log
    );
    assert!(
        !books::read(&db, READER, &good.id)
            .await
            .unwrap()
            .unwrap()
            .has_cover
    );
    let _ = std::fs::remove_dir_all(covers);
}
