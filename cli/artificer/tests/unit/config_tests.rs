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

#[quench_test::test]
fn the_assistant_has_limits_of_its_own_and_the_budget_follows_the_servers_context() {
    let c: Config = quench_serde::toml::from_str(MINIMAL).unwrap();
    let limits = c.assistant_limits();
    assert_eq!((limits.max_steps, limits.result_chars), (48, 24_000));
    assert_eq!(limits.explore_steps, 16);
    assert_eq!(
        limits.budget_chars, 100_000,
        "no server, no context to follow"
    );
    // two characters for every token of the smallest context
    let servers = format!(
        "{MINIMAL}\n[servers.a]\ngguf = \"a.gguf\"\nport = 1\ncontext = 131072\n[servers.b]\ngguf = \"b.gguf\"\nport = 2\ncontext = 32768\n"
    );
    let c: Config = quench_serde::toml::from_str(&servers).unwrap();
    assert_eq!(c.assistant_limits().budget_chars, 65_536);
    // what the file says wins, field by field
    let own = format!("{servers}\n[assistant]\nmax_steps = 10\nbudget_chars = 5000\n");
    let c: Config = quench_serde::toml::from_str(&own).unwrap();
    let limits = c.assistant_limits();
    assert_eq!(
        (limits.max_steps, limits.result_chars, limits.budget_chars),
        (10, 24_000, 5000)
    );
    // a typo in the section is an error
    let bad = format!("{MINIMAL}\n[assistant]\nmax_step = 3\n");
    assert!(quench_serde::toml::from_str::<Config>(&bad).is_err());
}

#[quench_test::test]
fn the_default_configuration_is_valid_and_is_written_once() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let home = dir.path().join("artificer-home");
    let written = create_default_in(&home).unwrap().expect("written");
    assert_eq!(written, home.join("artificer.toml"));
    let c = Config::load(&written).unwrap();
    assert_eq!(c.models.planner.url, "http://127.0.0.1:8101/v1");
    assert_eq!(c.gate.commands.len(), 2);
    assert_eq!(c.assistant_limits().max_steps, 48);
    // what a person edited is not written over
    std::fs::write(&written, "# mine\n").unwrap();
    assert!(create_default_in(&home).unwrap().is_none());
    assert_eq!(std::fs::read_to_string(&written).unwrap(), "# mine\n");
}
