#![allow(clippy::unwrap_used)]

use sage_core::StreamEvent;
use sage_host::sse::Frames;
use sage_host::{Settings, Store};

fn frame(event: &StreamEvent) -> Vec<u8> {
    event.frame().into_bytes()
}

#[quench_test::test]
fn frames_come_out_whole_whatever_the_chunks() {
    let one = StreamEvent::Delta("héllo, wörld".into());
    let two = StreamEvent::Replace("final".into());
    let mut wire = frame(&one);
    wire.extend(frame(&two));
    // cut at every byte, including inside a character and between the two line feeds
    for at in 0..wire.len() {
        let mut frames = Frames::default();
        let mut seen = frames.push(&wire[..at]);
        seen.extend(frames.push(&wire[at..]));
        assert_eq!(seen, vec![one.clone(), two.clone()], "cut at {at}");
    }
}

#[quench_test::test]
fn keep_alives_unknown_events_and_crlf() {
    let mut frames = Frames::default();
    let text = ": keep-alive\n\nevent: nonsense\ndata: {}\n\nevent: delta\r\ndata: {\"text\":\"a\"}\r\n\r\n";
    assert_eq!(
        frames.push(text.as_bytes()),
        vec![StreamEvent::Delta("a".into())]
    );
}

#[quench_test::test]
fn settings_and_token_survive_a_restart() {
    let dir = std::env::temp_dir().join(format!("sage-host-{}", std::process::id()));
    let store = Store::new(&dir);
    assert_eq!(store.token(), None);
    store.set_token("refresh-1");
    let settings = Settings {
        server: "https://example.org".into(),
        user: "me".into(),
        language: "pl-PL".into(),
    };
    store.set_settings(&settings);
    let again = Store::new(&dir);
    assert_eq!(again.token().as_deref(), Some("refresh-1"));
    assert_eq!(again.settings(), settings);
    again.clear_token();
    assert_eq!(Store::new(&dir).token(), None);
    let _ = std::fs::remove_dir_all(&dir);
}

mod phone {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use sage_app::live::{Msg, Request};
    use sage_host::{Host, Store};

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
        let dir = std::env::temp_dir().join(format!("sage-phone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::new(&dir);
        let (tx, rx) = channel();
        let tx = std::sync::Mutex::new(tx);
        let host = Host::new(store.clone(), move |msg| {
            let _ = tx.lock().unwrap().send(msg);
        });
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
        assert_eq!(store.token().as_deref(), Some("r"));
        assert!(host.signed_in());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

quench_test::main!();
