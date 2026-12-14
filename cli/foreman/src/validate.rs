//! `foreman validate`: everything that can be found wrong with a config without starting, building or
//! writing anything.

use quench_core::{Context, Result};
use std::path::Path;

use crate::config::{Config, Container};
use crate::estate::Estate;
use crate::vars::Scope;

/// Every problem in the project `start` is in, each said once. The error cases are the ones that leave
/// nothing to check: no config file, one that does not parse, a variable that cannot be read.
pub fn check_project(start: &Path) -> Result<(Estate, Vec<String>)> {
    let (root, config_path) = Config::discover(start)?;
    let config = Config::read(&config_path)?;
    let estate = Estate::new(root, config_path, config)?;
    let problems = problems(&estate);
    Ok((estate, problems))
}

#[must_use]
pub fn problems(estate: &Estate) -> Vec<String> {
    let mut problems = estate.config.problems();
    for check in [services, containers, tasks, messages, ports] {
        check(estate, &mut problems);
    }
    let mut seen = Vec::new();
    problems.retain(|problem| {
        let new = !seen.contains(problem);
        seen.push(problem.clone());
        new
    });
    problems
}

fn expand<'a>(
    scope: &Scope,
    templates: impl IntoIterator<Item = &'a String>,
    place: &str,
    problems: &mut Vec<String>,
) {
    for template in templates {
        if let Err(error) = scope.expand(template) {
            problems.push(format!("{place}: {error}"));
        }
    }
}

/// The scope a service's own templates see, as [`Estate::resolve`] builds it.
fn services(estate: &Estate, problems: &mut Vec<String>) {
    for service in &estate.config.services {
        let place = format!("service '{}'", service.name);
        if let Err(error) = estate.resolve(&service.name).with_context(|| place.clone()) {
            problems.push(format!("{error:#}"));
        }

        let scope = estate
            .scope()
            .with("name", &service.name)
            .with("package", &service.package)
            .with("port", service.port.to_string())
            .with("base_path", &service.base_path)
            .with("service", &service.name);
        // Every conditional block, not only the ones this shell would switch on.
        for conditional in &service.env_when {
            let templates = conditional.env.values().chain(conditional.note.iter());
            expand(&scope, templates, &place, problems);
        }

        let hooks = estate
            .scope()
            .with("name", &service.name)
            .with("service", &service.name);
        for hook in &service.pre_stop {
            let templates = hook.description.iter().chain([&hook.shell]);
            expand(&hooks, templates, &place, problems);
        }
    }
}

fn containers(estate: &Estate, problems: &mut Vec<String>) {
    for Container {
        name,
        env,
        ports,
        args,
        ..
    } in &estate.config.containers
    {
        let templates = env.values().chain(ports).chain(args);
        expand(
            &estate.scope(),
            templates,
            &format!("container '{name}'"),
            problems,
        );
    }
}

fn tasks(estate: &Estate, problems: &mut Vec<String>) {
    for (name, task) in &estate.config.tasks {
        let place = format!("task '{name}'");
        let command = task
            .command
            .iter()
            .filter(|element| *element != crate::tasks::SELECTION_PLACEHOLDER);
        let templates = command
            .chain(&task.build)
            .chain(task.env.values())
            .chain(task.warn.iter())
            .chain(task.description.iter())
            .chain(task.done.iter())
            .chain(task.workdir.iter());
        expand(&estate.scope(), templates, &place, problems);

        for service in &estate.config.services {
            let scope = estate
                .scope()
                .with("service", &service.name)
                .with("name", &service.name);
            expand(&scope, &task.each_selected, &place, problems);
        }
    }
}

/// The notes, warnings and test suite.
fn messages(estate: &Estate, problems: &mut Vec<String>) {
    let scope = estate.scope();
    for note in &estate.config.notes {
        let place = format!("note '{}'", note.label);
        expand(&scope, [&note.message], &place, problems);
    }
    for warning in &estate.config.warnings {
        let place = format!("warning '{}'", warning.name);
        let scope = estate.scope().with("pids", "0");
        expand(&scope, [&warning.message], &place, problems);
    }
    if let Some(test) = &estate.config.test {
        expand(
            &scope,
            test.command.iter().chain(test.note.iter()),
            "[test]",
            problems,
        );
        for service in &estate.config.services {
            let scope = estate
                .scope()
                .with("service", &service.name)
                .with("name", &service.name);
            expand(&scope, &test.service_arg, "[test]", problems);
        }
    }
}

/// Two things that would listen on one port of this machine.
fn ports(estate: &Estate, problems: &mut Vec<String>) {
    let mut taken: Vec<(u16, String)> = Vec::new();
    let services = estate
        .config
        .services
        .iter()
        .map(|service| (service.port, format!("service '{}'", service.name)));
    let containers = estate.config.containers.iter().flat_map(|container| {
        container.ports.iter().filter_map(|mapping| {
            let port = host_port(&estate.scope().expand(mapping).ok()?)?;
            Some((port, format!("container '{}'", container.name)))
        })
    });

    for (port, owner) in services.chain(containers) {
        match taken.iter().find(|(other, _)| *other == port) {
            Some((_, first)) => problems.push(format!("{first} and {owner} both use port {port}")),
            None => taken.push((port, owner)),
        }
    }
}

/// The port of this machine that a `docker run -p` value takes: `5432:5432`, `127.0.0.1:5432:5432/tcp`.
/// A container port on its own gets a free one from docker, so it cannot collide.
#[must_use]
pub fn host_port(mapping: &str) -> Option<u16> {
    let mapping = mapping.split('/').next()?;
    mapping.rsplit(':').nth(1)?.parse().ok()
}
