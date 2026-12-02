//! Tests of `artificer::llm`: the client against stand-in servers, one that streams its answer and one that does not.

use artificer::llm::{Client, Message};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn client(port: u16, timeout_secs: u64) -> Client {
    let cfg: artificer::config::Config = quench_serde::toml::from_str(&format!(
        "[models.planner]\nurl = \"http://127.0.0.1:{port}/v1\"\nmodel = \"p\"\ntimeout_secs = {timeout_secs}\n[models.worker]\nurl = \"http://127.0.0.1:{port}/v1\"\nmodel = \"p\"\n[gate]\ncommands = [[\"cargo\", \"test\"]]\n"
    ))
    .unwrap();
    Client::new(cfg.models.planner).unwrap()
}

/// Read one request, answer with `head` at once and then `pieces`, each after `pause`.
async fn serve(
    head: &'static str,
    pieces: Vec<String>,
    pause: Duration,
) -> (u16, tokio::task::JoinHandle<String>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut got = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let n = sock.read(&mut buf).await.unwrap();
            got.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&got).to_string();
            if let Some(at) = text.find("\r\n\r\n") {
                let want: usize = text[..at]
                    .lines()
                    .find_map(|l| {
                        l.to_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse().unwrap())
                    })
                    .unwrap_or(0);
                if got.len() >= at + 4 + want {
                    break;
                }
            }
        }
        sock.write_all(head.as_bytes()).await.unwrap();
        for piece in pieces {
            tokio::time::sleep(pause).await;
            sock.write_all(piece.as_bytes()).await.unwrap();
        }
        String::from_utf8_lossy(&got).to_string()
    });
    (port, task)
}

fn event(json: &str) -> String {
    format!("data: {json}\n\n")
}

#[quench_test::test]
async fn a_streamed_answer_is_put_together_with_its_numbers() {
    let pieces = vec![
        event(
            r#"{"choices":[{"delta":{"reasoning_content":"thinking..."},"finish_reason":null}]}"#,
        ),
        event(r#"{"choices":[{"delta":{"content":"Hel"},"finish_reason":null}]}"#),
        // an event split across two writes, and one with the text and the end together
        "data: {\"choices\":[{\"delta\":{\"content\":\"lo, \"},".to_string(),
        "\"finish_reason\":null}]}\n\n".to_string(),
        event(r#"{"choices":[{"delta":{"content":"world"},"finish_reason":"stop"}]}"#),
        event(r#"{"choices":[],"usage":{"prompt_tokens":11,"completion_tokens":7}}"#),
        "data: [DONE]\n\n".to_string(),
    ];
    let (port, server) = serve(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n",
        pieces,
        Duration::from_millis(20),
    )
    .await;
    let reply = client(port, 30)
        .chat(&[Message::user("hi")], None)
        .await
        .unwrap();
    assert_eq!(
        reply.text, "Hello, world",
        "the thinking is not part of the answer"
    );
    assert_eq!((reply.prompt_tokens, reply.completion_tokens), (11, 7));
    assert_eq!(reply.finish_reason, "stop");
    let request = server.await.unwrap();
    assert!(
        request.contains("\"stream\":true") && request.contains("include_usage"),
        "{request}"
    );
}

#[quench_test::test]
async fn a_server_that_answers_in_one_piece_still_works() {
    let body = r#"{"choices":[{"message":{"content":"plain"},"finish_reason":"length"}],"usage":{"prompt_tokens":3,"completion_tokens":4}}"#;
    let head: &'static str = Box::leak(
        format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_boxed_str(),
    );
    let (port, _server) = serve(head, Vec::new(), Duration::ZERO).await;
    let reply = client(port, 30)
        .chat(&[Message::user("hi")], None)
        .await
        .unwrap();
    assert_eq!(
        (reply.text.as_str(), reply.finish_reason.as_str()),
        ("plain", "length")
    );
    assert_eq!((reply.prompt_tokens, reply.completion_tokens), (3, 4));
}

#[quench_test::test]
async fn an_error_event_and_an_error_status_are_errors() {
    let (port, _s) = serve(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n",
        vec![
            event(r#"{"error":{"message":"context overflow"}}"#),
            "data: [DONE]\n\n".to_string(),
        ],
        Duration::ZERO,
    )
    .await;
    let e = client(port, 30)
        .chat(&[Message::user("hi")], None)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("context overflow"), "{e}");
    let (port, _s) = serve(
        "HTTP/1.1 400 Bad Request\r\ncontent-type: application/json\r\ncontent-length: 23\r\nconnection: close\r\n\r\n{\"error\":\"bad request\"}",
        Vec::new(),
        Duration::ZERO,
    )
    .await;
    let e = client(port, 30)
        .chat(&[Message::user("hi")], None)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("400"), "{e}");
}

#[quench_test::test]
async fn an_answer_that_never_ends_is_given_up_after_the_configured_time() {
    let (port, _s) = serve(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n",
        vec![
            event(r#"{"choices":[{"delta":{"content":"a"},"finish_reason":null}]}"#),
            "x".repeat(0),
        ],
        Duration::from_secs(20),
    )
    .await;
    let started = std::time::Instant::now();
    let result = client(port, 1).chat(&[Message::user("hi")], None).await;
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "{:?}",
        started.elapsed()
    );
    assert!(result.is_err());
}

#[quench_test::test]
async fn the_benchmark_reads_a_streamed_answer_and_the_servers_timings() {
    let last = r#"{"choices":[],"timings":{"prompt_n":21,"prompt_per_second":1500.5,"predicted_n":400,"predicted_per_second":42.25}}"#;
    let (port, server) = serve(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n",
        vec![
            event(r#"{"choices":[{"delta":{"content":"fn merge_sorted"},"finish_reason":null}]}"#),
            event(last),
            "data: [DONE]\n\n".to_string(),
        ],
        Duration::from_millis(10),
    )
    .await;
    let bench = artificer::models::bench(&format!("http://127.0.0.1:{port}/v1"), "p")
        .await
        .unwrap();
    assert_eq!((bench.prompt_tokens, bench.generated_tokens), (21, 400));
    assert!((bench.generation_per_second - 42.25).abs() < 1e-9);
    assert!(server.await.unwrap().contains("\"stream\":true"));
}
