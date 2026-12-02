//! Tests of `artificer::config`.

use artificer::config::*;

const MINIMAL: &str = r#"
[models.planner]
url = "http://127.0.0.1:1/v1"
model = "p"
[models.worker]
url = "http://127.0.0.1:2/v1"
model = "w"
[gate]
commands = [["cargo", "check"]]
"#;

#[quench_test::test]
fn a_minimal_config_gets_the_defaults() {
    let c: Config = quench_serde::toml::from_str(MINIMAL).unwrap();
    assert_eq!(c.limits.retries_per_step, 2);
    assert_eq!(c.limits.escalate_after, 1);
    assert!(c.pipeline.tdd && c.pipeline.final_review && c.pipeline.memory);
    assert_eq!(c.pipeline.reviewer, Reviewer::None);
    assert!(c.servers.is_empty());
    assert_eq!(c.model_roots, vec!["/mnt/dev/quantized"]);
    // a stage left out of a [pipeline] section has the same default as without the section
    let named: Config =
        quench_serde::toml::from_str(&format!("{MINIMAL}\n[pipeline]\ntdd = true\n")).unwrap();
    for p in [&c.pipeline, &named.pipeline] {
        assert!(p.think_on_refusal && p.probe_library && p.mixed_tests && !p.verify_tests);
        assert_eq!(p.judge_votes, 1);
    }
}

#[quench_test::test]
fn unknown_keys_are_errors_so_typos_do_not_pass_silently() {
    let bad = format!("{MINIMAL}\n[pipeline]\ntdd_enabled = true\n");
    assert!(
        quench_serde::toml::from_str::<Config>(&bad)
            .unwrap_err()
            .to_string()
            .contains("tdd_enabled")
    );
    let bad = MINIMAL.replace("model = \"p\"", "model = \"p\"\ntemprature = 0.1");
    assert!(quench_serde::toml::from_str::<Config>(&bad).is_err());
}

#[quench_test::test]
fn the_shipped_configs_parse() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    // solo: one server fills both model roles, so nothing may point at a port nobody serves
    let solo = Config::load(&root.join("artificer.toml")).unwrap();
    assert!(solo.servers.contains_key("planner") && !solo.servers.contains_key("worker"));
    assert_eq!(solo.models.planner.url, solo.models.worker.url);
    let duo = Config::load(&root.join("artificer-duo.toml")).unwrap();
    assert!(duo.servers.contains_key("planner") && duo.servers.contains_key("worker"));
}
