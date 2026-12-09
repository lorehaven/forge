use forge_docs::llm::*;
use quench_serde::json;

#[quench_test::test]
fn a_model_that_thinks_aloud_is_cut_to_its_conclusion() {
    assert_eq!(strip_thinking("<think>hmm</think>\n{\"a\":1}"), "{\"a\":1}");
    assert_eq!(strip_thinking("  plain "), "plain");
}

#[quench_test::test]
fn pictures_become_data_uris() {
    assert_eq!(data_uri("image/png", b"Man"), "data:image/png;base64,TWFu");
    assert_eq!(data_uri("image/png", b"Ma"), "data:image/png;base64,TWE=");
    assert_eq!(data_uri("image/png", b"M"), "data:image/png;base64,TQ==");
    assert_eq!(data_uri("image/png", b""), "data:image/png;base64,");
}

#[quench_test::test]
fn only_running_chat_instances_answer_chat() {
    let make = |status: &str, task: Option<&str>| -> Instance {
        quench_serde::json::from_str(
            &json!({ "id": "a", "model": "m", "host": "h", "port": 1, "status": status, "task": task }).to_string(),
        )
        .unwrap()
    };
    assert!(make("running", None).is_chat());
    assert!(!make("starting", None).is_chat());
    assert!(!make("running", Some("embed")).is_chat());
}
