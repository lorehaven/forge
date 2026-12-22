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

mod phone {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use scriptorium_host::{DeviceName, Host, Settings, Store};
    use scriptorium_mobile::{Msg, Request};

    /// A Gatehouse that starts a phone sign-in and approves it at the first look.
    fn gatehouse() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let mut length = 0usize;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    if header.trim().is_empty() {
                        break;
                    }
                    if let Some((name, value)) = header.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let (status, text) = if line.contains("/phone/start") {
                    (
                        201,
                        r#"{"id":"c1","poll_secret":"s","number":"42","expires_in":60,"link":"forge-phone://signin?c=c1"}"#,
                    )
                } else {
                    (
                        200,
                        r#"{"access_token":"a","refresh_token":"r","token_type":"Bearer","expires_in":900,"username":"alice"}"#,
                    )
                };
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                    text.len()
                );
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        base
    }

    #[quench_test::test]
    fn a_phone_sign_in_brings_the_link_and_keeps_who_signed_in() {
        let dir = std::env::temp_dir().join(format!("scriptorium-phone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::new(&dir);
        // an earlier person's registration, and another server's
        store.set_settings(&Settings {
            server: "http://elsewhere".into(),
            user: "bob".into(),
            device: "d-bob".into(),
            size: 0,
        });
        let (tx, rx) = channel();
        let tx = std::sync::Mutex::new(tx);
        let host = Host::new(
            store.clone(),
            DeviceName {
                kind: "phone".into(),
                name: "test".into(),
            },
            move |msg| {
                let _ = tx.lock().unwrap().send(msg);
            },
        );
        let base = gatehouse();
        host.request(Request::PhoneSignIn {
            server: base.clone(),
        });
        let wait = Duration::from_secs(15);
        match rx.recv_timeout(wait).unwrap() {
            Msg::PhoneNumber { number, link } => {
                assert_eq!(number, "42");
                assert_eq!(link, "forge-phone://signin?c=c1");
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(rx.recv_timeout(wait).unwrap(), Msg::SignedIn));
        let settings = store.settings();
        assert_eq!(settings.user, "alice", "the name the server gave");
        assert_eq!(settings.server, base);
        assert!(
            settings.device.is_empty(),
            "another person: registered again"
        );
        assert!(host.signed_in());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

quench_test::main!();
