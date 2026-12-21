// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::unwrap_used)]

use scriptorium_host::{Settings, Store};

#[quench_test::test]
fn the_settings_round_trip() {
    let settings = Settings {
        server: "https://books.example".into(),
        user: "reader".into(),
        device: "d1".into(),
        size: 21,
    };
    assert_eq!(Settings::from_text(&settings.to_text()), settings);
    assert_eq!(Settings::from_text("nonsense"), Settings::default());
}

#[quench_test::test]
fn a_book_id_cannot_leave_the_data_directory() {
    let store = Store::new("/data");
    assert_eq!(
        store.book("../../etc/passwd").to_str(),
        Some("/data/book-etcpasswd.epub")
    );
    assert_eq!(store.cover("ab-12").to_str(), Some("/data/cover-ab-12"));
}

#[quench_test::test]
fn a_big_cover_is_kept_small() {
    let big = quench_image::encode_png(672, 960, &vec![200; 672 * 960 * 4]);
    let small = quench_image::decode(&scriptorium_host::thumbnail(big)).unwrap();
    assert_eq!((small.width, small.height), (168, 240));
    assert!(small.rgba.iter().all(|&v| v == 200));
    assert_eq!(
        scriptorium_host::thumbnail(b"not a picture".to_vec()),
        b"not a picture"
    );
}

quench_test::main!();
