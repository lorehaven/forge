//! The one change the runner refuses outright: a different major version of Postgres.
//!
//! A newer major does not open an older one's data directory, so applying such an image to a running
//! database takes it down until the data has been dumped and loaded again - which is not something a
//! package update can do.

use crate::domain::commands::{Command, Context, package_file, package_workloads};
use crate::domain::runner::Exec;
use crate::domain::steps::Step;

/// Image names (the last path segment) that run a Postgres server.
const POSTGRES_IMAGES: [&str; 4] = ["postgres", "pgvector", "postgis", "timescaledb"];

/// The images named by `image:` lines that are a Postgres server, without their digests.
#[must_use]
pub fn postgres_images(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim().trim_start_matches("- ");
            let value = line.strip_prefix("image:")?.trim();
            let value = value.trim_matches(|c| c == '"' || c == '\'');
            let value = value.split('@').next().unwrap_or(value);
            is_postgres(value).then(|| value.to_string())
        })
        .collect()
}

fn split_tag(image: &str) -> (&str, &str) {
    match image.rsplit_once(':') {
        // A colon before the last `/` is a registry's port, not a tag.
        Some((name, tag)) if !tag.contains('/') => (name, tag),
        _ => (image, ""),
    }
}

fn is_postgres(image: &str) -> bool {
    let name = split_tag(image).0;
    let last = name.rsplit('/').next().unwrap_or(name);
    POSTGRES_IMAGES.contains(&last)
}

/// `17` from `postgres:17.2-alpine`, `18` from `pgvector/pgvector:0.8.0-pg18`; `None` when the tag does not say.
#[must_use]
pub fn major(image: &str) -> Option<u32> {
    let tag = split_tag(image).1;
    let from = tag
        .split(['-', '_'])
        .find_map(|part| part.strip_prefix("pg"))
        .unwrap_or(tag);
    let digits: String = from.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Why `wanted` may not replace `running`, if it may not. Nothing running, or nothing saying its version,
/// leaves nothing to protect.
#[must_use]
pub fn refusal(running: &[String], wanted: &[String]) -> Option<String> {
    let majors: Vec<u32> = running.iter().filter_map(|image| major(image)).collect();
    if majors.is_empty() {
        return None;
    }
    let other = wanted
        .iter()
        .find(|image| major(image).is_none_or(|m| !majors.contains(&m)))?;
    Some(format!(
        "refusing to replace {} with {other}: a different (or unstated) major version of Postgres cannot open the data",
        running.join(", ")
    ))
}

/// The Postgres images a listing of workloads is running, of those `named` accepts.
fn running_images(json: &str, named: &dyn Fn(&str) -> bool) -> Result<Vec<String>, String> {
    let document: quench_serde::Value = quench_serde::json::from_str(json)
        .map_err(|e| format!("could not read the workloads: {e}"))?;
    Ok(document["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| named(item["metadata"]["name"].as_str().unwrap_or_default()))
        .flat_map(|item| {
            item["spec"]["template"]["spec"]["containers"]
                .as_array()
                .into_iter()
                .flatten()
        })
        .filter_map(|container| container["image"].as_str())
        .map(|image| image.split('@').next().unwrap_or(image).to_string())
        .filter(|image| is_postgres(image))
        .collect())
}

fn list(
    listings: &[Command],
    named: &dyn Fn(&str) -> bool,
    exec: &mut dyn Exec,
) -> Result<Vec<String>, String> {
    let mut images = Vec::new();
    for listing in listings {
        let (code, stdout) = exec
            .capture(listing)
            .map_err(|e| format!("could not start `{}`: {e}", listing.program))?;
        if code != 0 {
            return Err(format!("`{}` exited with {code}", listing.display()));
        }
        images.extend(running_images(&stdout, named)?);
    }
    Ok(images)
}

/// What a downloaded package would run. A package that is not there has nothing to say: the step that
/// needs it will fail on its own.
fn packaged_images(ctx: &Context, package: &str, version: &str) -> Result<Vec<String>, String> {
    let path = package_file(&ctx.packages_dir, package, version);
    let Ok(file) = std::fs::File::open(&path) else {
        return Ok(Vec::new());
    };
    let read = rivet_package::Package::read(file, &rivet_package::Limits::default())
        .map_err(|e| format!("could not read {}: {e}", path.display()))?;
    Ok(read
        .files
        .values()
        .flat_map(|bytes| postgres_images(&String::from_utf8_lossy(bytes)))
        .collect())
}

/// Refuses a step that would change the major version of a running Postgres.
pub fn check(step: &Step, ctx: &Context, exec: &mut dyn Exec) -> Result<(), String> {
    let (running, wanted) = match step {
        Step::Check {
            package, version, ..
        }
        | Step::Install {
            package, version, ..
        } => {
            let wanted = packaged_images(ctx, package, version)?;
            if wanted.is_empty() {
                return Ok(());
            }
            let running = list(&package_workloads(ctx, package), &|_| true, exec)?;
            (running, wanted)
        }
        Step::ApplyYaml {
            namespace: Some(namespace),
            yaml,
        } => {
            let wanted = postgres_images(yaml);
            if wanted.is_empty() {
                return Ok(());
            }
            let target = crate::domain::steps::yaml_identity(yaml);
            let name = target.split('/').nth(1).unwrap_or_default().to_string();
            let listing = Command::new(
                "kubectl",
                [
                    "-n",
                    namespace,
                    "get",
                    "deployments,statefulsets",
                    "-o",
                    "json",
                ]
                .map(str::to_string)
                .to_vec(),
                false,
            );
            let running = list(&[listing], &|workload| workload == name, exec)?;
            (running, wanted)
        }
        _ => return Ok(()),
    };
    refusal(&running, &wanted).map_or(Ok(()), Err)
}
