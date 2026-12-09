use quench_core::time::Time;
use std::collections::HashMap;
use switchboard_service::routers::instances::Instance;
use switchboard_service::routers::instances::defaults::*;

fn instance(model: &str, status: &str) -> Instance {
    Instance {
        id: format!("id-{model}"),
        namespace: "inference".to_string(),
        model: model.to_string(),
        host: "0.0.0.0".to_string(),
        port: 8000,
        quantization: None,
        dtype: None,
        limit_mm_per_prompt: None,
        max_model_len: None,
        gpu_memory_utilization: None,
        enable_prefix_caching: false,
        enable_tool_calling: false,
        task: None,
        device: None,
        engine: None,
        started_at: Time::now(),
        status: status.to_string(),
        log_path: None,
        last_error: None,
    }
}

fn models(names: &[&str]) -> Vec<DefaultModel> {
    names.iter().map(|n| DefaultModel::named(n)).collect()
}

#[quench_test::test]
fn the_first_missing_model_is_launched() {
    let list = models(&["a", "b"]);
    let up = [instance("a", "running")];
    let next = next_to_launch(&list, &up, &HashMap::new());
    assert_eq!(next.map(|m| m.name.as_str()), Some("b"));
    assert_eq!(
        next_to_launch(&list, &[], &HashMap::new()).map(|m| m.name.as_str()),
        Some("a")
    );
}

#[quench_test::test]
fn nothing_is_launched_while_another_model_is_starting() {
    let list = models(&["a", "b"]);
    let loading = [instance("a", "starting")];
    assert!(next_to_launch(&list, &loading, &HashMap::new()).is_none());
}

#[quench_test::test]
fn a_stopped_pod_is_left_to_the_restorer_but_a_failed_one_is_replaced() {
    let list = models(&["a"]);
    assert!(next_to_launch(&list, &[instance("a", "completed")], &HashMap::new()).is_none());
    assert_eq!(
        next_to_launch(&list, &[instance("a", "failed")], &HashMap::new()).map(|m| m.name.as_str()),
        Some("a")
    );
}

#[quench_test::test]
fn a_model_that_used_up_its_attempts_is_skipped_for_the_next() {
    let list = models(&["a", "b"]);
    let mut attempts = HashMap::new();
    attempts.insert("a".to_string(), MAX_LAUNCH_ATTEMPTS);
    assert_eq!(
        next_to_launch(&list, &[], &attempts).map(|m| m.name.as_str()),
        Some("b")
    );
    attempts.insert("b".to_string(), MAX_LAUNCH_ATTEMPTS);
    assert!(next_to_launch(&list, &[], &attempts).is_none());
}

#[quench_test::test]
fn the_list_reads_as_json_an_object_or_a_name() {
    let many = DefaultModel::parse_list(
        r#"[{"name":"m","gpu_utilization":0.78,"context_len":32768,"max_num_seqs":32,"limit_mm":"{\"image\": 0}"},{"name":"e","task":"embed"}]"#,
    );
    assert_eq!(many.len(), 2);
    assert_eq!(many[0].gpu_memory_utilization, Some(0.78));
    assert_eq!(many[0].max_model_len, Some(32768));
    assert_eq!(many[0].max_num_seqs, Some(32));
    assert_eq!(
        many[0].limit_mm_per_prompt.as_deref(),
        Some("{\"image\": 0}")
    );
    assert_eq!(many[1].task.as_deref(), Some("embed"));
    assert_eq!(DefaultModel::parse_list(r#"{"name":"one"}"#)[0].name, "one");
    assert_eq!(DefaultModel::parse_list("plain/name")[0].name, "plain/name");
    assert_eq!(DefaultModel::parse_list("").len(), 0);
    assert_eq!(DefaultModel::parse_list("[]").len(), 0);
    assert_eq!(DefaultModel::parse_list("[{broken").len(), 0);
}

#[quench_test::test]
fn a_model_launches_with_what_its_entry_says() {
    let m = DefaultModel::parse_list(
        r#"{"name":"m","gpu_utilization":0.1,"task":"embed","context_len":8192}"#,
    )
    .remove(0);
    let req = m.request();
    assert_eq!(req.model, "m");
    assert_eq!(req.port, 8000);
    assert_eq!(req.gpu_memory_utilization, Some(0.1));
    assert_eq!(req.task.as_deref(), Some("embed"));
    assert_eq!(req.max_model_len, Some(8192));
    assert!(!req.enable_prefix_caching);
}
