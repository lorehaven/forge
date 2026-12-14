#![allow(clippy::assert_is_empty)]

use welder::config::Workflow;
use welder::validate::check;

fn workflow(text: &str) -> Workflow {
    quench_serde::toml::from_str(text).unwrap()
}

fn agent(name: &str, extra: &str) -> String {
    format!("[[agent]]\nname = \"{name}\"\nmodel = \"m\"\ninstruction = \"x\"\n{extra}\n")
}

#[quench_test::test]
fn a_sound_workflow_passes_on_ollama() {
    let text = format!(
        "[root]\nname = \"lead\"\n{}{}",
        agent("lead", "children = [\"dev\"]"),
        agent("dev", "tools = [\"read_file\"]")
    );
    let report = check(&workflow(&text), "ollama");
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert!(report.warnings.is_empty());
}

#[quench_test::test]
fn graph_mistakes_are_all_reported() {
    let text = format!(
        "[root]\nname = \"lead\"\n{}{}{}",
        agent("lead", "children = [\"dev\", \"ghost\"]"),
        agent("dev", "children = [\"lead\"]\ntools = [\"teleport\"]"),
        agent("idle", "")
    );
    let report = check(&workflow(&text), "ollama");
    let errors = report.errors.join("\n");
    for expected in [
        "'ghost', which is not an agent",
        "lead -> dev -> lead",
        "unknown tool 'teleport'",
    ] {
        assert!(errors.contains(expected), "{expected} not in:\n{errors}");
    }
    assert_eq!(
        report.warnings,
        ["agent 'idle' is never reached from 'lead'"]
    );
}

#[quench_test::test]
fn a_missing_root_is_an_error() {
    let text = format!("[root]\nname = \"nobody\"\n{}", agent("lead", ""));
    let errors = check(&workflow(&text), "ollama").errors;
    assert_eq!(errors, ["[root] names 'nobody', which is not an agent"]);
}

#[quench_test::test]
fn model_configuration_depends_on_the_backend() {
    let bare = format!("[root]\nname = \"lead\"\n{}", agent("lead", ""));
    assert!(check(&workflow(&bare), "switchboard").errors[0].contains("no model configuration"));

    let without_url = format!(
        "[root]\nname = \"lead\"\n{}[models.m]\nquantization = \"q\"\n",
        agent("lead", "vllm_model = \"m\"")
    );
    assert!(
        check(&workflow(&without_url), "switchboard")
            .errors
            .is_empty()
    );
    assert!(check(&workflow(&without_url), "vllm").errors[0].contains("without 'url'"));

    let dangling = format!(
        "[root]\nname = \"lead\"\n{}",
        agent("lead", "vllm_model = \"gone\"")
    );
    assert!(check(&workflow(&dangling), "ollama").errors[0].contains("'gone'"));
}
