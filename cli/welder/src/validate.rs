//! `welder validate`: the agent graph and model settings of a workflow, checked without a backend or a model call.

use std::collections::{HashMap, HashSet};

use crate::config::workflow::{AgentConfig, Workflow};
use crate::engine::tools::TOOL_NAMES;
use crate::run::{load_workflow, resolve_model_configs};

#[derive(Debug, Default)]
pub struct Report {
    /// What would make the workflow fail or loop.
    pub errors: Vec<String>,
    /// What runs, but is probably not what was meant.
    pub warnings: Vec<String>,
}

/// Checks `workflow` for the backend it would run on (`ollama`, `vllm` or `switchboard`).
#[must_use]
pub fn check(workflow: &Workflow, backend: &str) -> Report {
    let mut report = Report::default();
    let mut agents: HashMap<&str, &AgentConfig> = HashMap::new();
    for agent in &workflow.agent {
        if agents.insert(&agent.name, agent).is_some() {
            report
                .errors
                .push(format!("agent '{}' is defined more than once", agent.name));
        }
    }

    let root = workflow.root.name.as_str();
    if !agents.contains_key(root) {
        report
            .errors
            .push(format!("[root] names '{root}', which is not an agent"));
    }

    for agent in &workflow.agent {
        for child in agent.children.iter().flatten() {
            if !agents.contains_key(child.as_str()) {
                report.errors.push(format!(
                    "agent '{}' has a child '{child}', which is not an agent",
                    agent.name
                ));
            }
        }
        for tool in agent.tools.iter().flatten() {
            if !TOOL_NAMES.contains(&tool.as_str()) {
                report.errors.push(format!(
                    "agent '{}' lists an unknown tool '{tool}' (known: {})",
                    agent.name,
                    TOOL_NAMES.join(", ")
                ));
            }
        }
    }

    let mut finished = HashSet::new();
    let cycle = workflow
        .agent
        .iter()
        .find_map(|agent| cycle_from(&agent.name, &agents, &mut Vec::new(), &mut finished));
    if let Some(cycle) = cycle {
        report.errors.push(format!(
            "agents delegate to each other in a cycle: {}",
            cycle.join(" -> ")
        ));
    }

    models(workflow, backend, &mut report);

    if agents.contains_key(root) {
        let mut reached = HashSet::new();
        let mut pending = vec![root];
        while let Some(name) = pending.pop() {
            if let Some(agent) = agents.get(name)
                && reached.insert(name)
            {
                pending.extend(agent.children.iter().flatten().map(String::as_str));
            }
        }
        for agent in &workflow.agent {
            if !reached.contains(agent.name.as_str()) {
                report.warnings.push(format!(
                    "agent '{}' is never reached from '{root}'",
                    agent.name
                ));
            }
        }
    }

    report
}

fn cycle_from<'a>(
    name: &'a str,
    agents: &HashMap<&'a str, &'a AgentConfig>,
    path: &mut Vec<&'a str>,
    finished: &mut HashSet<&'a str>,
) -> Option<Vec<String>> {
    if let Some(start) = path.iter().position(|step| *step == name) {
        let mut cycle: Vec<String> = path[start..].iter().map(ToString::to_string).collect();
        cycle.push(name.to_string());
        return Some(cycle);
    }
    let agent = agents.get(name)?;
    if finished.contains(name) {
        return None;
    }
    path.push(name);
    for child in agent.children.iter().flatten() {
        if let Some(cycle) = cycle_from(child, agents, path, finished) {
            return Some(cycle);
        }
    }
    path.pop();
    finished.insert(name);
    None
}

/// The vllm and switchboard backends start each `model` from a `[models.NAME]` or `[agent.vllm]` entry;
/// ollama needs none.
fn models(workflow: &Workflow, backend: &str, report: &mut Report) {
    if !["ollama", "vllm", "switchboard"].contains(&backend) {
        report
            .errors
            .push(format!("unsupported backend: {backend}"));
        return;
    }

    // Said for every backend: a reference to nothing is a mistake even where it goes unused.
    let mut dangling = false;
    for agent in &workflow.agent {
        if let Some(name) = &agent.vllm_model
            && !workflow
                .models
                .as_ref()
                .is_some_and(|models| models.contains_key(name))
        {
            report.errors.push(format!(
                "agent '{}' references model '{name}', which is not defined in [models]",
                agent.name
            ));
            dangling = true;
        }
    }
    if backend == "ollama" || dangling {
        return;
    }
    let Ok(configured) = resolve_model_configs(workflow) else {
        return;
    };

    let covered: HashSet<&str> = configured
        .iter()
        .map(|(agent, _)| agent.model.as_str())
        .collect();
    for agent in &workflow.agent {
        if !covered.contains(agent.model.as_str()) {
            report.errors.push(format!(
                "agent '{}' uses model '{}', which has no model configuration (needed by the {backend} backend)",
                agent.name, agent.model
            ));
        }
    }
    if backend == "vllm" {
        for (agent, config) in configured {
            if config.url.is_none() {
                report.errors.push(format!(
                    "agent '{}' has a model configuration without 'url' (needed by the vllm backend)",
                    agent.name
                ));
            }
        }
    }
}

/// Prints what is wrong with the workflow at `path`. Fails when there is an error, so a script can tell.
pub fn run(path: &str, backend: &str) -> quench_core::Result<()> {
    let workflow = load_workflow(path)?;
    let report = check(&workflow, backend);
    for warning in &report.warnings {
        println!("[welder] warning: {warning}");
    }
    for error in &report.errors {
        println!("[welder] error: {error}");
    }
    if !report.errors.is_empty() {
        return Err(quench_core::err!(
            "{path}: {} error(s) for the {backend} backend",
            report.errors.len()
        ));
    }
    println!(
        "[welder] ✓ {path}: {} agent(s), valid for the {backend} backend",
        workflow.agent.len()
    );
    Ok(())
}
