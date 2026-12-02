//! The eval set: greenfield tasks, each with an acceptance check the agent never sees.
//!
//! A task passes when the loop
//! finished AND the hidden check passes, so the score does not depend on the agent's own tests.
//!
//! Task directory layout: `<tasks>/<id>/task.toml` (prompt, kind, optional `[[cli]]` cases for binaries) and, for
//! libraries, `acceptance.rs` (copied to `tests/acceptance.rs` of the finished project and run).

use crate::config::{Config, Gate};
use crate::{gate, project, run};
use quench_core::error::{Context, Result};
use quench_serde::Value;
use quench_serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, Deserialize)]
pub struct Task {
    pub id: String,
    pub kind: String,
    pub prompt: String,
    /// The task starts from the files in `<task>/seed/` (an existing project to extend or fix) instead of an empty crate.
    #[serde(default)]
    pub seed: bool,
    #[serde(default)]
    pub cli: Vec<crate::cli::Case>,
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

pub fn load_tasks(dir: &Path, only: &[String]) -> Result<Vec<(Task, PathBuf)>> {
    let mut tasks = Vec::new();
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        let file = path.join("task.toml");
        if !file.exists() {
            continue;
        }
        let task: Task = quench_serde::toml::from_str(&std::fs::read_to_string(&file)?)
            .with_context(|| format!("parsing {}", file.display()))?;
        if only.is_empty() || only.contains(&task.id) {
            tasks.push((task, path));
        }
    }
    tasks.sort_by(|a, b| a.0.id.cmp(&b.0.id));
    Ok(tasks)
}

#[derive(Debug, Serialize)]
pub struct Outcome {
    pub id: String,
    /// The loop reported every step done.
    pub loop_ok: bool,
    /// The hidden acceptance check passed.
    pub accepted: bool,
    pub timed_out: bool,
    pub seconds: u64,
    pub steps_ok: usize,
    pub steps_failed: usize,
    pub replans: usize,
    pub worker_attempts: usize,
    pub planner_attempts: usize,
    pub worker_tokens: u64,
    pub planner_tokens: u64,
    pub reviews_overruled: usize,
    /// What the run itself said (`done`, `done, check these`, ...); empty when it ended without a report.
    pub verdict: String,
    /// Things the run asked a person to check.
    pub warnings: usize,
    /// Times the coder changed a test file, and the judge's rulings on changed expectations.
    pub tests_edited: usize,
    pub changes_accepted: usize,
    pub changes_refused: usize,
    /// Expectations a second working-out changed before the coder saw the tests.
    pub rederived: usize,
    /// For existing code: tests of its earlier behaviour that were kept, and dropped.
    pub recorded: usize,
    pub recorded_dropped: usize,
    pub detail: String,
    pub log: String,
}

/// Counts from a run's JSONL log.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct LogStats {
    pub replans: usize,
    pub worker_attempts: usize,
    pub planner_attempts: usize,
    pub worker_tokens: u64,
    pub planner_tokens: u64,
    pub reviews_overruled: usize,
    pub tests_edited: usize,
    pub changes_accepted: usize,
    pub changes_refused: usize,
    pub rederived: usize,
    pub recorded: usize,
    pub recorded_dropped: usize,
}

#[allow(clippy::cast_possible_truncation)]
pub fn log_stats(text: &str) -> LogStats {
    let mut stats = LogStats::default();
    for line in text.lines() {
        let Ok(event) = quench_serde::json::from_str::<Value>(line) else {
            continue;
        };
        let data = &event["data"];
        match event["kind"].as_str() {
            Some("worker") => {
                let tokens = data["tokens"].as_u64().unwrap_or(0);
                if data["model"].as_str() == Some("planner") {
                    stats.planner_attempts += 1;
                    stats.planner_tokens += tokens;
                } else {
                    stats.worker_attempts += 1;
                    stats.worker_tokens += tokens;
                }
            }
            Some("replan") => stats.replans += 1,
            Some("review-overruled") => stats.reviews_overruled += 1,
            Some("tests-edited") => stats.tests_edited += 1,
            Some("characterized") => {
                stats.recorded = data["tests"].as_u64().unwrap_or(0) as usize;
                stats.recorded_dropped = data["dropped"].as_u64().unwrap_or(0) as usize;
            }
            Some("tests-rederived") if data["kept"] == true => {
                stats.rederived += data["changed"].as_array().map_or(0, Vec::len);
            }
            Some("test-change") if data["accepted"] == true => stats.changes_accepted += 1,
            Some("test-change") => stats.changes_refused += 1,
            _ => {}
        }
    }
    stats
}

fn tail(text: &str, max: usize) -> String {
    let t = text.trim();
    if t.len() <= max {
        return t.to_string();
    }
    let mut start = t.len() - max;
    while !t.is_char_boundary(start) {
        start += 1;
    }
    format!("...{}", &t[start..])
}

/// The detail of a rejected task. Why the run itself ended (an error or the time limit) is kept in front: without it a
/// run that built nothing only says that the check does not compile.
#[must_use]
pub fn with_run_error(run: &str, acceptance: String) -> String {
    if run.starts_with("loop error:") || run == "task timed out" {
        format!("{run}; {acceptance}")
    } else {
        acceptance
    }
}

/// Run the hidden check against the finished project. `Ok(None)` = passed, `Ok(Some(why))` = failed.
async fn accept(
    cfg: &Config,
    task: &Task,
    task_dir: &Path,
    project_dir: &Path,
    name: &str,
) -> Result<Option<String>> {
    let gate_cfg = |commands: Vec<Vec<String>>| Gate {
        commands,
        timeout_secs: 300,
        ..cfg.gate.clone()
    };
    let strings = |v: &[&str]| {
        v.iter()
            .map(std::string::ToString::to_string)
            .collect::<Vec<_>>()
    };
    if task.kind == "lib" {
        std::fs::create_dir_all(project_dir.join("tests"))?;
        std::fs::copy(
            task_dir.join("acceptance.rs"),
            project_dir.join("tests/acceptance.rs"),
        )?;
        // a seed project with `autotests = false` would otherwise have no such test target
        let manifest = project_dir.join("Cargo.toml");
        if let Some(updated) =
            crate::tdd::register_target(&std::fs::read_to_string(&manifest)?, "tests/acceptance.rs")
        {
            std::fs::write(&manifest, updated)?;
        }
        let result = gate::run(
            &gate_cfg(vec![strings(&[
                "cargo",
                "test",
                "--test",
                "acceptance",
                "--quiet",
            ])]),
            project_dir,
        )
        .await?;
        return Ok((!result.ok).then(|| tail(&result.output, 1500)));
    }
    let built = gate::run(
        &gate_cfg(vec![strings(&["cargo", "build", "--quiet"])]),
        project_dir,
    )
    .await?;
    if !built.ok {
        return Ok(Some(format!(
            "does not build: {}",
            tail(&built.output, 800)
        )));
    }
    let target = cfg
        .gate
        .target_dir
        .clone()
        .map_or_else(|| project_dir.join("target"), PathBuf::from);
    let binary = target.join("debug").join(name);
    let cwd = project_dir.join(".acceptance-cwd");
    crate::cli::run_cases(&binary, &cwd, &task.cli, &cfg.gate).await
}

/// The most recently modified `runs/*/log.jsonl` under `base`.
fn newest_log(base: &Path) -> Option<String> {
    std::fs::read_dir(base.join("runs"))
        .ok()?
        .flatten()
        .map(|e| e.path().join("log.jsonl"))
        .filter_map(|p| p.metadata().and_then(|m| m.modified()).ok().map(|t| (t, p)))
        .max()
        .map(|(_, p)| p.display().to_string())
}

#[derive(Debug)]
pub struct Options {
    pub tasks: PathBuf,
    pub out: PathBuf,
    pub label: String,
    pub only: Vec<String>,
    pub task_timeout: Duration,
    /// Turn memory on for the run (lessons persist between its tasks and across runs that share the directory).
    pub memory_dir: Option<PathBuf>,
}

#[allow(clippy::too_many_lines)]
pub async fn run_eval(cfg: &Config, opts: Options) -> Result<Vec<Outcome>> {
    let tasks = load_tasks(&opts.tasks, &opts.only)?;
    quench_core::ensure!(
        !tasks.is_empty(),
        "no tasks found in {}",
        opts.tasks.display()
    );
    let base = opts.out.join(&opts.label);
    std::fs::create_dir_all(&base)?;
    // What this run was measured with: the exact configuration (models, pipeline stages, limits), so that results from
    // different days can be compared honestly.
    std::fs::write(
        base.join("config.json"),
        quench_serde::json::to_string_pretty(cfg),
    )?;
    let mut outcomes = Vec::new();
    for (task, task_dir) in tasks {
        eprintln!("== {} ==", task.id);
        let started = Instant::now();
        let dir = base.join(&task.id);
        let name = if task.seed {
            copy_tree(&task_dir.join("seed"), &dir)?;
            task.id.clone()
        } else {
            project::scaffold(&dir, &task.kind)?
        };
        let (mut verdict, mut warnings) = (String::new(), 0);
        let run_opts = run::Options {
            source: run::Source::Plain(dir.clone()),
            task: task.prompt.clone(),
            run_dir: base.clone(),
            events: None,
            cancel: None,
            approve: None,
            memory_dir: opts.memory_dir.clone(),
        };
        let (loop_ok, timed_out, steps_ok, steps_failed, log, mut detail) = match Box::pin(
            tokio::time::timeout(opts.task_timeout, run::run(cfg, run_opts)),
        )
        .await
        {
            Ok(Ok(report)) => (
                {
                    verdict = report.verdict();
                    warnings = report.warnings.len();
                    report.ok
                },
                false,
                report.steps.iter().filter(|s| s.ok).count(),
                report.steps.iter().filter(|s| !s.ok).count(),
                report.log.display().to_string(),
                report
                    .steps
                    .iter()
                    .find(|s| !s.ok)
                    .map(|s| tail(&s.note, 300))
                    .unwrap_or_default(),
            ),
            Ok(Err(e)) => (
                false,
                false,
                0,
                0,
                String::new(),
                format!("loop error: {e:#}"),
            ),
            Err(_) => (
                false,
                true,
                0,
                0,
                String::new(),
                "task timed out".to_string(),
            ),
        };
        // A run that timed out or failed has no report; its log is the newest one under this eval's runs directory.
        let log = if log.is_empty() {
            newest_log(&base).unwrap_or_default()
        } else {
            log
        };
        let stats = std::fs::read_to_string(&log)
            .map(|t| log_stats(&t))
            .unwrap_or_default();
        let accepted = match accept(cfg, &task, &task_dir, &dir, &name).await {
            Ok(None) => true,
            Ok(Some(why)) => {
                detail = with_run_error(&detail, format!("acceptance: {why}"));
                false
            }
            Err(e) => {
                detail = with_run_error(&detail, format!("acceptance error: {e:#}"));
                false
            }
        };
        let outcome = Outcome {
            id: task.id.clone(),
            loop_ok,
            accepted,
            timed_out,
            seconds: started.elapsed().as_secs(),
            steps_ok,
            steps_failed,
            replans: stats.replans,
            worker_attempts: stats.worker_attempts,
            planner_attempts: stats.planner_attempts,
            worker_tokens: stats.worker_tokens,
            planner_tokens: stats.planner_tokens,
            reviews_overruled: stats.reviews_overruled,
            verdict,
            warnings,
            tests_edited: stats.tests_edited,
            changes_accepted: stats.changes_accepted,
            changes_refused: stats.changes_refused,
            rederived: stats.rederived,
            recorded: stats.recorded,
            recorded_dropped: stats.recorded_dropped,
            detail,
            log,
        };
        eprintln!(
            "   {} in {}s (loop {}, {} worker + {} planner attempts)",
            if outcome.accepted {
                "ACCEPTED"
            } else {
                "REJECTED"
            },
            outcome.seconds,
            if outcome.loop_ok { "ok" } else { "failed" },
            outcome.worker_attempts,
            outcome.planner_attempts
        );
        outcomes.push(outcome);
        std::fs::write(
            base.join("results.json"),
            quench_serde::json::to_string_pretty(&outcomes),
        )?;
    }
    Ok(outcomes)
}

#[must_use]
pub fn table(outcomes: &[Outcome]) -> String {
    let mut out = format!(
        "{:<10} {:<9} {:<5} {:>5} {:>7} {:>8} {:>8} {:>7}\n",
        "task", "accepted", "loop", "steps", "replans", "worker#", "planner#", "secs"
    );
    for o in outcomes {
        let _ = writeln!(
            out,
            "{:<10} {:<9} {:<5} {:>5} {:>7} {:>8} {:>8} {:>7}",
            o.id,
            if o.accepted { "yes" } else { "NO" },
            if o.loop_ok { "ok" } else { "fail" },
            format!("{}/{}", o.steps_ok, o.steps_ok + o.steps_failed),
            o.replans,
            o.worker_attempts,
            o.planner_attempts,
            o.seconds
        );
    }
    let passed = outcomes.iter().filter(|o| o.accepted).count();
    let _ = write!(out, "\naccepted {passed}/{}\n", outcomes.len());
    out
}
