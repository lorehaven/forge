use gatehouse_service::icons::{GENERIC, base_url, fetch, is_icon};
use std::io::{Read, Write};
use std::net::TcpListener;

/// A server that answers every request with `status` and `body`, for as long as the test runs. Its address.
fn serve(status: u16, body: &'static [u8]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut request = [0_u8; 2048];
            let _ = stream.read(&mut request);
            let head = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: image/png\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body);
        }
    });
    format!("http://{address}/thing")
}

#[quench_test::test]
fn the_generic_icon_is_a_png() {
    assert!(is_icon(GENERIC));
}

#[quench_test::test]
fn only_a_small_png_is_an_icon() {
    assert!(!is_icon(b"<html>not found</html>"));
    assert!(!is_icon(b""));
    let mut big = b"\x89PNG\r\n\x1a\n".to_vec();
    big.resize(600 * 1024, 0);
    assert!(!is_icon(&big));
}

#[quench_test::test]
fn a_service_is_reached_by_its_internal_address_else_its_public_one() {
    quench_core::env::set("ICONBASE_UI_URL", "https://example.org/iconbase/ui/home");
    assert_eq!(
        base_url("iconbase").as_deref(),
        Some("https://example.org/iconbase")
    );
    quench_core::env::set("ICONBASE_API_URL", "http://iconbase.forge.svc/iconbase/");
    assert_eq!(
        base_url("iconbase").as_deref(),
        Some("http://iconbase.forge.svc/iconbase")
    );
    quench_core::env::remove("ICONBASE_API_URL");
    quench_core::env::remove("ICONBASE_UI_URL");
    assert_eq!(base_url("iconbase"), None);
}

#[quench_test::test]
fn a_service_with_no_address_has_no_base() {
    assert_eq!(base_url("iconnowhere"), None);
}

#[quench_test::test]
async fn the_icon_a_service_serves_is_the_one_fetched() {
    quench_core::env::set(
        "ICONGOOD_API_URL",
        serve(200, GENERIC).trim_end_matches("/thing"),
    );
    assert_eq!(fetch("icongood").await.as_deref(), Some(GENERIC));
}

#[quench_test::test]
async fn an_answer_that_is_not_a_png_is_not_taken() {
    quench_core::env::set(
        "ICONHTML_API_URL",
        serve(200, b"<html>hello</html>").trim_end_matches("/thing"),
    );
    assert_eq!(fetch("iconhtml").await, None);
}

#[quench_test::test]
async fn a_service_that_refuses_gives_nothing() {
    quench_core::env::set(
        "ICONGONE_API_URL",
        serve(404, b"no").trim_end_matches("/thing"),
    );
    assert_eq!(fetch("icongone").await, None);
}

#[quench_test::test]
async fn a_service_that_is_not_running_gives_nothing_and_is_not_asked_again_at_once() {
    quench_core::env::set("ICONDOWN_API_URL", "http://127.0.0.1:1");
    assert_eq!(fetch("icondown").await, None);
    // The failure is kept: pointing the service somewhere that answers changes nothing until it expires.
    quench_core::env::set(
        "ICONDOWN_API_URL",
        serve(200, GENERIC).trim_end_matches("/thing"),
    );
    assert_eq!(fetch("icondown").await, None);
}

#[quench_test::test]
async fn an_unconfigured_service_gives_nothing() {
    assert_eq!(fetch("iconnowhere").await, None);
}
