//! Which files Folio takes, and as what.

use folio_service::upload::mime_of;

#[quench_test::test]
fn the_name_decides_before_what_the_browser_said() {
    assert_eq!(
        mime_of("notes.md", "application/octet-stream").as_deref(),
        Some("text/markdown")
    );
    assert_eq!(mime_of("book.pdf", "").as_deref(), Some("application/pdf"));
    assert_eq!(
        mime_of("page.HTML", "text/plain").as_deref(),
        Some("text/html")
    );
}

#[quench_test::test]
fn pictures_are_taken_to_be_read_by_the_vision_model() {
    for name in ["scan.png", "scan.jpg", "scan.jpeg", "scan.webp"] {
        assert!(
            mime_of(name, "").is_some_and(|m| m.starts_with("image/")),
            "{name}"
        );
    }
}

#[quench_test::test]
fn office_files_are_taken() {
    assert!(mime_of("slides.pptx", "").is_some());
    assert!(mime_of("essay.docx", "").is_some());
}

#[quench_test::test]
fn what_cannot_be_read_is_refused() {
    assert_eq!(mime_of("archive.zip", "application/zip"), None);
    assert_eq!(mime_of("program.exe", "application/octet-stream"), None);
    assert_eq!(mime_of("mystery", ""), None);
}

#[quench_test::test]
fn a_body_over_the_limit_is_413_in_words_and_other_problems_stay_400() {
    use folio_service::upload::too_big;
    use quench_http::prelude::http::StatusCode;
    let big = too_big("invalid multipart body: multipart body exceeds 52428800 bytes");
    assert_eq!(big.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert!(
        big.message.contains("MB") && !big.message.contains("multipart"),
        "{}",
        big.message
    );
    let other = too_big("invalid multipart body: no boundary");
    assert_eq!(other.status, StatusCode::BAD_REQUEST);
}
