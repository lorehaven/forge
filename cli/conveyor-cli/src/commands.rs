//! What each command does.

use crate::cli::{
    CancelArgs, CredentialCommands, LogsArgs, ProjectCommands, RepoCommands, RunArgs, RunsArgs,
    SecretCommands, ShowArgs, ValidateArgs,
};
use crate::client::Client;
use forge_tui::console::{Tone, print_status};
use quench_core::stream::StreamExt;
use quench_core::{Context, Result, bail};
use quench_serde::{Value, json};
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::time::Duration;

/// How often `--wait` asks whether a run has finished.
const POLL: Duration = Duration::from_millis(750);

// ---------------------------------------------------------------------------
// Repositories
// ---------------------------------------------------------------------------

pub async fn repo(client: &Client, command: &RepoCommands) -> Result<()> {
    match command {
        RepoCommands::Add(args) => {
            let (owner, name) = split_slug(&args.slug)?;
            let created: Value = client
                .post(
                    "/repos",
                    &json!({
                        "provider": args.provider,
                        "owner": owner,
                        "name": name,
                        "clone_url": args.clone_url,
                        "default_branch": args.default_branch,
                        "project_id": resolve_project(&args.project),
                    }),
                )
                .await?;

            print_status(
                Tone::Success,
                "registered",
                &format!("{}/{} ({})", owner, name, string(&created, "id")),
            );
            Ok(())
        }

        RepoCommands::List => {
            let repos: Vec<Value> = client.get("/repos").await?;
            if repos.is_empty() {
                print_status(Tone::Info, "repos", "none registered");
                return Ok(());
            }
            for repo in &repos {
                let state = if repo["enabled"].as_bool().unwrap_or(false) {
                    "enabled"
                } else {
                    "disabled"
                };
                println!(
                    "{:<40}  {:<9}  {:<8}  {}",
                    format!("{}/{}", string(repo, "owner"), string(repo, "name")),
                    string(repo, "provider"),
                    state,
                    string(repo, "id")
                );
            }
            Ok(())
        }

        RepoCommands::Enable(args) => set_enabled(client, &args.repo, true).await,
        RepoCommands::Disable(args) => set_enabled(client, &args.repo, false).await,

        RepoCommands::Move(args) => {
            let id = resolve_repo(client, &args.repo).await?;
            let _: Value = client
                .patch(
                    &format!("/repos/{id}"),
                    &json!({ "project_id": resolve_project(&args.project) }),
                )
                .await?;
            print_status(Tone::Success, "moved", &args.repo);
            Ok(())
        }

        RepoCommands::SetBranch(args) => {
            let id = resolve_repo(client, &args.repo).await?;
            let _: Value = client
                .patch(
                    &format!("/repos/{id}"),
                    &json!({ "default_branch": args.branch }),
                )
                .await?;
            print_status(Tone::Success, "default branch", &args.branch);
            Ok(())
        }

        RepoCommands::Remove(args) => {
            let id = resolve_repo(client, &args.repo).await?;
            client
                .send_empty(
                    quench_client::transport::Method::DELETE,
                    &format!("/repos/{id}"),
                )
                .await?;
            print_status(Tone::Success, "removed", &args.repo);
            Ok(())
        }
    }
}

pub async fn set_enabled(client: &Client, repo: &str, enabled: bool) -> Result<()> {
    let id = resolve_repo(client, repo).await?;
    let _: Value = client
        .post(
            &format!("/repos/{id}/enabled"),
            &json!({ "enabled": enabled }),
        )
        .await?;

    print_status(
        Tone::Success,
        if enabled { "enabled" } else { "disabled" },
        repo,
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// Projects
// ---------------------------------------------------------------------------

pub async fn project(client: &Client, command: &ProjectCommands) -> Result<()> {
    match command {
        ProjectCommands::Add(args) => {
            let created: Value = client
                .post(
                    "/projects",
                    &json!({ "name": args.name, "parent_id": args.parent }),
                )
                .await?;
            print_status(
                Tone::Success,
                "created",
                &format!("{} ({})", args.name, string(&created, "id")),
            );
        }

        ProjectCommands::List(args) => {
            let mut path = "/projects".to_string();
            if let Some(parent) = &args.parent {
                let _ = write!(path, "?parent_id={parent}");
            }
            let projects: Vec<Value> = client.get(&path).await?;
            if projects.is_empty() {
                print_status(Tone::Info, "projects", "none");
                return Ok(());
            }
            for project in &projects {
                println!("{:<30}  {}", string(project, "name"), string(project, "id"));
            }
        }

        ProjectCommands::Show(args) => {
            let project: Value = client.get(&format!("/projects/{}", args.project)).await?;
            print_status(Tone::Info, "project", &string(&project, "path"));
            println!("id:      {}", string(&project, "id"));
            match project.get("parent_id").and_then(Value::as_str) {
                Some(parent_id) => println!("parent:  {parent_id}"),
                None => println!("parent:  (root)"),
            }
        }

        ProjectCommands::Rename(args) => {
            let _: Value = client
                .patch(
                    &format!("/projects/{}", args.project),
                    &json!({ "name": args.name }),
                )
                .await?;
            print_status(Tone::Success, "renamed", &args.name);
        }

        ProjectCommands::Move(args) => {
            if !args.to_root && args.parent.is_none() {
                bail!("pass --parent or --to-root");
            }
            let body = if args.to_root {
                json!({ "to_root": true })
            } else {
                json!({ "parent_id": args.parent })
            };
            let _: Value = client
                .patch(&format!("/projects/{}", args.project), &body)
                .await?;
            print_status(Tone::Success, "moved", &args.project);
        }

        ProjectCommands::Remove(args) => {
            client
                .send_empty(
                    quench_client::transport::Method::DELETE,
                    &format!("/projects/{}", args.project),
                )
                .await?;
            print_status(Tone::Success, "removed", &args.project);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Runs
// ---------------------------------------------------------------------------

pub async fn run(client: &Client, args: &RunArgs) -> Result<()> {
    let id = resolve_repo(client, &args.repo).await?;

    let mut body = json!({});
    if let Some(git_ref) = &args.git_ref {
        body["git_ref"] = json!(git_ref);
    }
    if let Some(sha) = &args.sha {
        body["sha"] = json!(sha);
    }
    let stages: Vec<&str> = args
        .stages
        .iter()
        .flat_map(|stage| stage.split(','))
        .map(str::trim)
        .filter(|stage| !stage.is_empty())
        .collect();
    if !stages.is_empty() {
        body["stages"] = json!(stages);
    }

    let started: Value = client.post(&format!("/repos/{id}/runs"), &body).await?;
    let run_id = string(&started, "id");

    print_status(
        Tone::Info,
        "queued",
        &format!("{} at {}", string(&started, "git_ref"), short(&started)),
    );
    println!("{run_id}");

    if args.wait {
        return wait_for(client, &run_id).await;
    }
    Ok(())
}

/// Polls until the run rests, then exits with its verdict.
///
/// A non-zero exit for a failed run is the point: it makes `conveyor run --wait`
/// usable as the last line of a script.
pub async fn wait_for(client: &Client, run_id: &str) -> Result<()> {
    let mut last = String::new();

    loop {
        let run: Value = client.get(&format!("/runs/{run_id}")).await?;
        let status = string(&run, "status");

        if status != last {
            print_status(tone_for(&status), "run", &status);
            last = status.clone();
        }

        match status.as_str() {
            "success" | "skipped" => return Ok(()),
            "failed" | "cancelled" => {
                let reason = run["error"].as_str().unwrap_or("").to_string();
                bail!(if reason.is_empty() {
                    format!("run {status}")
                } else {
                    format!("run {status}: {reason}")
                });
            }
            _ => tokio::time::sleep(POLL).await,
        }
    }
}

/// The most runs the server returns at once; what `--status` searches.
const MAX_RUNS: i64 = 500;

const STATUSES: [&str; 6] = [
    "queued",
    "running",
    "success",
    "failed",
    "cancelled",
    "skipped",
];

/// The newest `limit` runs in state `status`, or the newest `limit` of all.
#[must_use]
pub fn filter_runs(mut runs: Vec<Value>, status: Option<&str>, limit: i64) -> Vec<Value> {
    if let Some(status) = status {
        runs.retain(|run| run["status"].as_str() == Some(status));
    }
    runs.truncate(usize::try_from(limit).unwrap_or(0));
    runs
}

pub async fn runs(client: &Client, args: &RunsArgs) -> Result<()> {
    let status = args.status.as_deref();
    if let Some(status) = status
        && !STATUSES.contains(&status)
    {
        quench_core::bail!(
            "unknown status '{status}' (one of: {})",
            STATUSES.join(", ")
        );
    }
    let fetch = if status.is_some() {
        MAX_RUNS
    } else {
        args.limit
    };
    let mut path = format!("/runs?limit={fetch}");
    if let Some(repo) = &args.repo {
        let repo_id = resolve_repo(client, repo).await?;
        let _ = write!(path, "&repo_id={repo_id}");
    }

    let runs: Vec<Value> = client.get(&path).await?;
    let runs = filter_runs(runs, status, args.limit);
    if runs.is_empty() {
        let none = status.map_or_else(|| "none yet".to_string(), |s| format!("none {s}"));
        print_status(Tone::Info, "runs", &none);
        return Ok(());
    }

    for run in &runs {
        println!(
            "{:<10}  {:<28}  {:<10}  {}",
            string(run, "status"),
            string(run, "git_ref"),
            short(run),
            string(run, "id")
        );
    }
    Ok(())
}

pub async fn show(client: &Client, args: &ShowArgs) -> Result<()> {
    let run: Value = client.get(&format!("/runs/{}", args.run_id)).await?;
    if args.json {
        println!("{}", quench_serde::json::to_string_pretty(&run));
        return Ok(());
    }

    print_status(
        tone_for(&string(&run, "status")),
        &string(&run, "status"),
        &format!("{} at {}", string(&run, "git_ref"), short(&run)),
    );

    if let Some(error) = run["error"].as_str().filter(|e| !e.is_empty()) {
        println!("  {error}");
    }

    println!("\njobs:");
    for job in run["jobs"].as_array().unwrap_or(&vec![]) {
        println!(
            "  {:<10}  {}/{:<24}  {}",
            string(job, "status"),
            string(job, "stage"),
            string(job, "name"),
            job["error"].as_str().unwrap_or("")
        );
        println!("             {}", string(job, "id"));
    }

    let artifacts = run["artifacts"].as_array().cloned().unwrap_or_default();
    if !artifacts.is_empty() {
        println!("\nartifacts:");
        for artifact in &artifacts {
            println!(
                "  {:<28}  {}",
                string(artifact, "name"),
                string(artifact, "uri")
            );
        }
    }
    Ok(())
}

pub async fn cancel(client: &Client, args: &CancelArgs) -> Result<()> {
    client
        .send_empty(
            quench_client::transport::Method::POST,
            &format!("/runs/{}/cancel", args.run_id),
        )
        .await?;
    print_status(Tone::Info, "cancelling", &args.run_id);
    Ok(())
}

// ---------------------------------------------------------------------------
// Logs
// ---------------------------------------------------------------------------

pub async fn logs(client: &Client, args: &LogsArgs) -> Result<()> {
    // A run id is the useful thing to have to hand, so accept either and work
    // out which this is.
    let jobs = client
        .get::<Value>(&format!("/runs/{}", args.id))
        .await
        .map_or_else(
            // Not a run; treat it as a job id.
            |_| vec![(args.id.clone(), String::new())],
            |run| {
                run["jobs"]
                    .as_array()
                    .unwrap_or(&vec![])
                    .iter()
                    .map(|job| {
                        (
                            string(job, "id"),
                            format!("{}/{}", string(job, "stage"), string(job, "name")),
                        )
                    })
                    .collect()
            },
        );

    for (job_id, name) in jobs {
        if !name.is_empty() && !args.raw {
            print_status(Tone::Info, "job", &name);
        }
        if args.follow {
            follow(client, &job_id, args.raw).await?;
        } else {
            print_stored(client, &job_id, args.raw).await?;
        }
    }
    Ok(())
}

pub async fn print_stored(client: &Client, job_id: &str, raw: bool) -> Result<()> {
    let chunks: Vec<Value> = client.get(&format!("/jobs/{job_id}/logs")).await?;
    for chunk in &chunks {
        write_line(&string(chunk, "stream"), &string(chunk, "line"), raw);
    }
    Ok(())
}

/// Reads the server-sent event stream, printing lines as they arrive.
pub async fn follow(client: &Client, job_id: &str, raw: bool) -> Result<()> {
    let response = client.stream(&format!("/jobs/{job_id}/stream")).await?;
    let mut body = response.bytes_stream();

    // SSE frames are separated by a blank line and can arrive split across
    // chunks, so they are reassembled here rather than assumed whole.
    let mut buffer = String::new();
    let mut event = String::new();

    while let Some(chunk) = body.next().await {
        buffer.push_str(&String::from_utf8_lossy(
            &chunk.context("reading the stream")?,
        ));

        while let Some(end) = buffer.find("\n\n") {
            let frame = buffer[..end].to_string();
            buffer.drain(..end + 2);

            let mut data = String::new();
            for line in frame.lines() {
                if let Some(rest) = line.strip_prefix("event: ") {
                    event = rest.to_string();
                } else if let Some(rest) = line.strip_prefix("data: ") {
                    data = rest.to_string();
                }
            }

            if event == "done" {
                return Ok(());
            }
            if !data.is_empty() {
                write_line(&event, &data, raw);
            }
        }
    }
    Ok(())
}

pub fn write_line(stream: &str, line: &str, raw: bool) {
    // stderr to stderr, so `conveyor logs > build.txt` keeps the two apart the
    // way the build itself did. `--raw` is for `| grep`, which wants both.
    if raw {
        println!("{}", strip_ansi(line));
    } else if stream == "stderr" {
        let _ = writeln!(std::io::stderr(), "{line}");
    } else {
        println!("{line}");
    }
}

/// `line` without the colour and cursor codes a build writes.
#[must_use]
pub fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
        } else if chars.next() == Some('[') {
            // A control sequence ends at its first letter or symbol in `@`..`~`.
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Secrets
// ---------------------------------------------------------------------------

pub async fn secret(client: &Client, command: &SecretCommands) -> Result<()> {
    match command {
        SecretCommands::Set(args) => {
            let value = if let Some(value) = &args.value {
                value.clone()
            } else {
                // Reading from stdin keeps the value out of shell history and
                // out of the process list, where anyone on the machine can see
                // it with `ps`.
                let mut input = String::new();
                std::io::stdin()
                    .read_to_string(&mut input)
                    .context("reading the value from stdin")?;
                input.trim_end_matches('\n').to_string()
            };

            let path = secret_path(client, args.repo.as_deref(), Some(&args.name)).await?;
            let _: Value = client.put(&path, &json!({ "value": value })).await?;
            print_status(Tone::Success, "set", &args.name);
        }

        SecretCommands::List(args) => {
            let path = secret_path(client, args.repo.as_deref(), None).await?;
            let secrets: Vec<Value> = client.get(&path).await?;
            if secrets.is_empty() {
                print_status(Tone::Info, "secrets", "none set");
                return Ok(());
            }
            for secret in &secrets {
                println!(
                    "{:<30}  set by {}",
                    string(secret, "name"),
                    string(secret, "created_by")
                );
            }
        }

        SecretCommands::Remove(args) => {
            let path = secret_path(client, args.repo.as_deref(), Some(&args.name)).await?;
            client
                .send_empty(quench_client::transport::Method::DELETE, &path)
                .await?;
            print_status(Tone::Success, "removed", &args.name);
        }
    }
    Ok(())
}

pub async fn secret_path(
    client: &Client,
    repo: Option<&str>,
    name: Option<&str>,
) -> Result<String> {
    let base = match repo {
        Some(repo) => format!("/repos/{}/secrets", resolve_repo(client, repo).await?),
        None => "/secrets".to_string(),
    };
    Ok(match name {
        Some(name) => format!("{base}/{name}"),
        None => base,
    })
}

// ---------------------------------------------------------------------------
// Credentials
// ---------------------------------------------------------------------------

pub async fn credential(client: &Client, command: &CredentialCommands) -> Result<()> {
    match command {
        CredentialCommands::Set(args) => {
            let token = if let Some(token) = &args.token {
                token.clone()
            } else {
                // Same reasoning as `secret set`: keeps it out of shell
                // history and out of the process list.
                let mut input = String::new();
                std::io::stdin()
                    .read_to_string(&mut input)
                    .context("reading the token from stdin")?;
                input.trim_end_matches('\n').to_string()
            };

            let path =
                credential_path(client, args.repo.as_deref(), args.project.as_deref()).await?;
            let credential: Value = client
                .put(
                    &path,
                    &json!({ "name": args.name, "username": args.git_username, "token": token }),
                )
                .await?;
            print_status(
                Tone::Success,
                "set",
                &format!("{} ({})", args.name, string(&credential, "preview")),
            );
        }

        CredentialCommands::Show(args) => {
            let path =
                credential_path(client, args.repo.as_deref(), args.project.as_deref()).await?;
            let credential: Value = client.get(&path).await?;
            if credential.is_null() {
                print_status(Tone::Info, "credential", "none set");
                return Ok(());
            }
            println!(
                "{:<20}  {} as {}, set by {}",
                string(&credential, "name"),
                string(&credential, "preview"),
                string(&credential, "username"),
                string(&credential, "created_by"),
            );
        }

        CredentialCommands::Remove(args) => {
            let path =
                credential_path(client, args.repo.as_deref(), args.project.as_deref()).await?;
            client
                .send_empty(quench_client::transport::Method::DELETE, &path)
                .await?;
            print_status(Tone::Success, "removed", "the credential");
        }
    }
    Ok(())
}

pub async fn credential_path(
    client: &Client,
    repo: Option<&str>,
    project: Option<&str>,
) -> Result<String> {
    match (repo, project) {
        (Some(_), Some(_)) => bail!("pass --repo or --project, not both"),
        (Some(repo), None) => Ok(format!(
            "/repos/{}/credentials",
            resolve_repo(client, repo).await?
        )),
        (None, Some(project)) => Ok(format!(
            "/projects/{}/credentials",
            resolve_project(project)
        )),
        (None, None) => bail!("a credential needs a scope: pass --repo or --project"),
    }
}

/// A project reference as the API takes it: its id, as given.
///
/// Unlike `resolve_repo`, no name-style lookup: a project's name is only
/// unique among its own siblings (`conveyor project list` is how you find an
/// id from a name), not across the whole tree the way a repository's
/// `owner/name` is, so there is no single unambiguous string to resolve
/// against here. A project reference is its id, taken as given.
#[must_use]
pub fn resolve_project(reference: &str) -> String {
    reference.to_string()
}

// ---------------------------------------------------------------------------
// Validate
// ---------------------------------------------------------------------------

/// Checks a pipeline without a running conveyor.
///
/// The same parser the service uses, linked in - so what this accepts is
/// exactly what a run will accept, rather than a second implementation that
/// agrees with it most of the time.
pub fn validate(args: &ValidateArgs) -> Result<()> {
    let source = std::fs::read_to_string(&args.path)
        .with_context(|| format!("could not read {}", args.path))?;

    match conveyor_pipeline::parse(&source) {
        Ok(spec) => {
            print_status(
                Tone::Success,
                "valid",
                &format!(
                    "{} stage(s), {} job(s)",
                    spec.stages.len(),
                    spec.job_count()
                ),
            );
            for stage in spec.stages_in_order() {
                let needs = if stage.needs.is_empty() {
                    String::new()
                } else {
                    format!("  needs {}", stage.needs.join(", "))
                };
                println!("  {}{needs}", stage.name);
                for job in &stage.jobs {
                    println!("    {} ({} step(s))", job.name, job.steps.len());
                }
            }
            Ok(())
        }
        Err(error) => {
            print_status(Tone::Error, "invalid", &args.path);
            bail!("{error}");
        }
    }
}

// ---------------------------------------------------------------------------
// Shared
// ---------------------------------------------------------------------------

/// Accepts `owner/name` or an id, because both are things people have to hand.
pub async fn resolve_repo(client: &Client, reference: &str) -> Result<String> {
    if !reference.contains('/') {
        return Ok(reference.to_string());
    }

    let (owner, name) = split_slug(reference)?;
    let repos: Vec<Value> = client.get("/repos").await?;

    repos
        .iter()
        .find(|repo| string(repo, "owner") == owner && string(repo, "name") == name)
        .map(|repo| string(repo, "id"))
        .with_context(|| format!("{reference} is not registered with conveyor"))
}

pub fn split_slug(slug: &str) -> Result<(String, String)> {
    slug.split_once('/')
        .map(|(owner, name)| (owner.to_string(), name.to_string()))
        .with_context(|| format!("expected owner/name, got `{slug}`"))
}

#[must_use]
pub fn string(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_string()
}

#[must_use]
pub fn short(run: &Value) -> String {
    let sha = string(run, "sha");
    sha.chars().take(7).collect()
}

#[must_use]
pub const fn tone_for(status: &str) -> Tone {
    match status.as_bytes() {
        b"success" => Tone::Success,
        b"failed" | b"cancelled" => Tone::Error,
        _ => Tone::Info,
    }
}
