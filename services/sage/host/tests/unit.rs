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

quench_test::main!();
