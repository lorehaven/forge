//! `task_launch_args`/`task_from_args` - the vLLM `--task` flag translation
//! and its inverse, used when reconstructing instance state from a live
//! process's CLI args.

use crate::env_support::env_lock;
use switchboard_service::routers::instances::types::{
    Engine, LaunchRequest, cpu_image, default_engine, device_from_args, device_launch_args,
    is_cpu_device, task_from_args, task_launch_args,
};

fn parts(args: &[&str]) -> Vec<String> {
    args.iter().map(std::string::ToString::to_string).collect()
}

#[quench_test::test]
fn task_launch_args_maps_embed_and_embedding_to_pooling_convert_embed() {
    assert_eq!(
        task_launch_args("embed"),
        vec!["--runner", "pooling", "--convert", "embed"]
    );
    assert_eq!(
        task_launch_args("embedding"),
        vec!["--runner", "pooling", "--convert", "embed"]
    );
}

#[quench_test::test]
fn task_launch_args_maps_classify_to_pooling_convert_classify() {
    assert_eq!(
        task_launch_args("classify"),
        vec!["--runner", "pooling", "--convert", "classify"]
    );
}

#[quench_test::test]
fn task_launch_args_maps_generate_to_runner_generate() {
    assert_eq!(task_launch_args("generate"), vec!["--runner", "generate"]);
}

#[quench_test::test]
fn task_launch_args_passes_unknown_values_through_as_runner() {
    assert_eq!(task_launch_args("auto"), vec!["--runner", "auto"]);
    assert_eq!(task_launch_args("draft"), vec!["--runner", "draft"]);
}

#[quench_test::test]
fn task_from_args_prefers_convert_embed_over_runner() {
    let args = parts(&["--runner", "generate", "--convert", "embed"]);
    assert_eq!(task_from_args(&args), Some("embed".to_string()));
}

#[quench_test::test]
fn task_from_args_prefers_convert_classify_over_runner() {
    let args = parts(&["--convert", "classify"]);
    assert_eq!(task_from_args(&args), Some("classify".to_string()));
}

#[quench_test::test]
fn task_from_args_falls_back_to_runner_pooling_as_embed() {
    let args = parts(&["--runner", "pooling"]);
    assert_eq!(task_from_args(&args), Some("embed".to_string()));
}

#[quench_test::test]
fn task_from_args_falls_back_to_runner_generate() {
    let args = parts(&["--runner", "generate"]);
    assert_eq!(task_from_args(&args), Some("generate".to_string()));
}

#[quench_test::test]
fn task_from_args_falls_back_to_the_legacy_task_flag() {
    let args = parts(&["--task", "embed"]);
    assert_eq!(task_from_args(&args), Some("embed".to_string()));
}

#[quench_test::test]
fn task_from_args_is_none_when_nothing_matches() {
    let args = parts(&["--dtype", "float16"]);
    assert_eq!(task_from_args(&args), None);
}

#[quench_test::test]
fn task_from_args_ignores_a_flag_with_no_following_value() {
    let args = parts(&["--runner"]);
    assert_eq!(task_from_args(&args), None);
}

#[quench_test::test]
fn is_cpu_device_matches_cpu_case_insensitively_and_nothing_else() {
    assert!(is_cpu_device(Some("cpu")));
    assert!(is_cpu_device(Some("CPU")));
    assert!(is_cpu_device(Some(" cpu ")));
    assert!(!is_cpu_device(Some("gpu")));
    assert!(!is_cpu_device(Some("cuda")));
    assert!(!is_cpu_device(None));
}

#[quench_test::test]
fn device_launch_args_is_empty_for_the_runtime_selected_devices() {
    // cpu included: CPU is chosen by the runtime/image, and current vLLM
    // rejects `--device cpu`.
    for value in ["", "gpu", "GPU", "auto", "default", "cpu", "CPU", " cpu "] {
        assert!(
            device_launch_args(value).is_empty(),
            "expected no flags for {value:?}"
        );
    }
}

#[quench_test::test]
fn device_launch_args_passes_explicit_non_cpu_accelerators_through() {
    assert_eq!(device_launch_args("cuda"), vec!["--device", "cuda"]);
    assert_eq!(device_launch_args("neuron"), vec!["--device", "neuron"]);
}

#[quench_test::test]
fn device_from_args_recovers_the_device_flag_value() {
    let args = parts(&["serve", "m", "--device", "cpu", "--port", "8000"]);
    assert_eq!(device_from_args(&args), Some("cpu".to_string()));
    assert_eq!(device_from_args(&parts(&["--port", "8000"])), None);
    assert_eq!(device_from_args(&parts(&["--device"])), None);
}

#[quench_test::test]
async fn cpu_image_defaults_to_upstream_and_honours_the_env_override() {
    let _guard = env_lock().lock().await;
    quench_core::env::remove("VLLM_CPU_IMAGE");
    assert_eq!(cpu_image(), "vllm/vllm-openai-cpu:latest-x86_64");
    quench_core::env::set(
        "VLLM_CPU_IMAGE",
        "reg.local/forge/vllm/vllm-openai-cpu:v0.25.1",
    );
    assert_eq!(cpu_image(), "reg.local/forge/vllm/vllm-openai-cpu:v0.25.1");
    quench_core::env::remove("VLLM_CPU_IMAGE");
}

fn launch(extra: &quench_serde::Value) -> LaunchRequest {
    let mut body = quench_serde::json!({
        "model": "org/Model", "host": "0.0.0.0", "port": 8000, "enable_prefix_caching": false
    });
    if let (Some(b), Some(e)) = (body.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            b.insert(k.clone(), v.clone());
        }
    }
    quench_serde::from_value(&body).expect("a launch request")
}

#[quench_test::test]
async fn the_engine_is_the_one_named_else_the_configured_default_else_bellows() {
    let _env = env_lock().lock().await;
    quench_core::env::remove("SWITCHBOARD_DEFAULT_ENGINE");
    assert_eq!(default_engine(), Engine::Bellows);
    assert_eq!(
        Engine::for_launch(&launch(&quench_serde::json!({}))),
        Ok(Engine::Bellows)
    );
    assert_eq!(
        Engine::for_launch(&launch(&quench_serde::json!({"engine": " VLLM "}))),
        Ok(Engine::Vllm)
    );
    assert_eq!(
        Engine::for_launch(&launch(&quench_serde::json!({"engine": ""}))),
        Ok(Engine::Bellows)
    );

    quench_core::env::set("SWITCHBOARD_DEFAULT_ENGINE", "vllm");
    assert_eq!(
        Engine::for_launch(&launch(&quench_serde::json!({}))),
        Ok(Engine::Vllm)
    );
    assert_eq!(
        Engine::for_launch(&launch(&quench_serde::json!({"engine": "bellows"}))),
        Ok(Engine::Bellows)
    );
    // An unreadable default is bellows, not an error at every launch.
    quench_core::env::set("SWITCHBOARD_DEFAULT_ENGINE", "llama.cpp");
    assert_eq!(default_engine(), Engine::Bellows);
    quench_core::env::remove("SWITCHBOARD_DEFAULT_ENGINE");
}

#[quench_test::test]
async fn launches_bellows_cannot_run_are_refused_with_the_reason() {
    let _env = env_lock().lock().await;
    quench_core::env::remove("SWITCHBOARD_DEFAULT_ENGINE");
    let refused = |extra: quench_serde::Value| Engine::for_launch(&launch(&extra)).unwrap_err();
    assert!(refused(quench_serde::json!({"engine": "tgi"})).contains("unknown engine"));
    assert!(refused(quench_serde::json!({"device": "cpu"})).contains("needs a GPU"));
    assert!(refused(quench_serde::json!({"quantization": "gptq"})).contains("--quantization gptq"));
    // vLLM still takes both.
    assert_eq!(
        Engine::for_launch(&launch(
            &quench_serde::json!({"engine": "vllm", "device": "cpu", "quantization": "gptq"})
        )),
        Ok(Engine::Vllm)
    );
    for q in ["fp8", "awq", "compressed-tensors", "awq_marlin", ""] {
        assert_eq!(
            Engine::for_launch(&launch(&quench_serde::json!({"quantization": q}))),
            Ok(Engine::Bellows),
            "{q}"
        );
    }
}
