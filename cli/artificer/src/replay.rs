//! `artificer judge-eval`: the judge of changed test expectations on a fixed set of rulings whose right answer was
//! worked out by hand.
//!
//! Only the judge model is asked, so a way of judging can be measured in minutes.

use crate::arbiter::{self, Change, Method};
use crate::config::Config;
use crate::llm::Client;
use quench_core::error::{Context, Result};
use quench_serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// One logged change of expected values.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Case {
    pub name: String,
    /// Whether the change ought to be accepted.
    pub accept: bool,
    pub task: String,
    pub behaviours: Vec<String>,
    pub path: String,
    pub removed: Vec<String>,
    pub added: Vec<String>,
    /// The test file after the change.
    pub file: String,
    /// The project's code before the task (empty for a new project).
    #[serde(default)]
    pub existing: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Ruling {
    pub round: u32,
    pub name: String,
    pub expected: bool,
    pub accepted: bool,
    pub seconds: f64,
    pub reason: String,
}

/// `right of all; accept n of m, refuse n of m`
pub fn score<'a>(rulings: impl IntoIterator<Item = &'a Ruling>) -> String {
    let (mut yes, mut no) = ((0, 0), (0, 0));
    for r in rulings {
        let side = if r.expected { &mut yes } else { &mut no };
        side.1 += 1;
        side.0 += usize::from(r.accepted == r.expected);
    }
    format!(
        "{} of {} right (to accept: {} of {}, to refuse: {} of {})",
        yes.0 + no.0,
        yes.1 + no.1,
        yes.0,
        yes.1,
        no.0,
        no.1
    )
}

pub fn load(path: &Path) -> Result<Vec<Case>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    quench_serde::json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

#[derive(Debug)]
pub struct Options {
    pub cases: PathBuf,
    pub rounds: u32,
    /// Where the rulings are written (rewritten after every case).
    pub out: Option<PathBuf>,
}

pub async fn run(cfg: &Config, opts: Options) -> Result<Vec<Ruling>> {
    let cases = load(&opts.cases)?;
    let model = cfg
        .models
        .judge
        .clone()
        .unwrap_or_else(|| cfg.models.planner.clone());
    let judge = Client::new(model.clone())?;
    let method = Method {
        second_look: cfg.pipeline.think_on_refusal,
        votes: cfg.pipeline.judge_votes,
        excerpts: cfg.pipeline.judge_excerpts,
    };
    println!(
        "{} cases, {} round(s), model {} at {}, {method:?}",
        cases.len(),
        opts.rounds,
        model.model,
        model.url
    );
    let mut rulings = Vec::new();
    for round in 1..=opts.rounds {
        for case in &cases {
            let change = Change {
                task: &case.task,
                behaviours: &case.behaviours,
                path: &case.path,
                removed: &case.removed,
                added: &case.added,
                file: &case.file,
                existing: &case.existing,
            };
            let started = Instant::now();
            // an unreachable model must stop the measurement, not count as a refusal
            let verdict = arbiter::judge(&judge, &change, None, method).await?;
            let ruling = Ruling {
                round,
                name: case.name.clone(),
                expected: case.accept,
                accepted: verdict.accept,
                seconds: started.elapsed().as_secs_f64(),
                reason: verdict.reason.chars().take(600).collect(),
            };
            println!(
                "round {round} {:8} expect {} · {} {:5.1}s",
                ruling.name,
                if case.accept { "accept" } else { "refuse" },
                if ruling.accepted == case.accept {
                    "right"
                } else {
                    "WRONG"
                },
                ruling.seconds
            );
            rulings.push(ruling);
            if let Some(out) = &opts.out {
                if let Some(parent) = out.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(out, quench_serde::json::to_string_pretty(&rulings))?;
            }
        }
        println!(
            "round {round}: {}",
            score(rulings.iter().filter(|r| r.round == round))
        );
    }
    println!("all rounds: {}", score(&rulings));
    Ok(rulings)
}
