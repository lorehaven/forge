//! The pipeline, from prompt to a finished project:
//!
//! 1. **plan**: the planner splits the task into small steps with concrete behaviours and exact public APIs;
//! 2. per step: **tests** (the planner writes them from the plan) -> **work** (the worker edits until the build and tests
//!    pass; the planner model takes over after repeated failures) -> **checks** (deterministic review of the diff) ->
//!    **commit**; a failing planner-written test can be disputed once, and a step that cannot be made to pass triggers a
//!    **replan** of what remains;
//! 3. **final review**: the planner compares the finished product with the task and may add steps;
//! 4. **readme** and a **report**.

use crate::arbiter;
use crate::checks;
use crate::config::{Config, Reviewer};
use crate::edits;
use crate::finalize;
use crate::fixup;
use crate::gate;
use crate::llm::{Client, Message};
use crate::log::{EventSender, Log};
use crate::memory::{self, Memory};
use crate::mixed;
use crate::oracle;
use crate::plan::{self, Plan, Step};
use crate::probe;
use crate::rederive;
use crate::repo::{self, Foreign, Kept, Others, Worktree};
use crate::risk;
use crate::tdd::{self, ProjectInfo};
use quench_core::error::{Context, Result};
use quench_serde::Deserialize;
use quench_serde::{Value, json};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn worker_system(example: &str, tests_provided: bool, owns_tests: bool) -> String {
    let no_tests = if tests_provided && owns_tests {
        "- Do NOT add tests of your own in the source files. The acceptance tests (a file under tests/, among your editable files) \
are derived from the task and are the specification, and fixing them is part of your job: if an expected value there \
contradicts the specified behaviours, correct THAT VALUE in the test file; never bend the code to a wrong test and never \
special-case an input. The project's older tests record behaviour that must stay unless the task changes it: when a new \
expected value cannot hold together with an older test, the new value is the wrong one. You may add assertions, but never delete a test or an assertion, never loosen one to make it pass, \
never add #[ignore].\n"
    } else if tests_provided {
        "- Do NOT write tests or test modules: the acceptance tests are provided and are the specification.\n\
- NEVER special-case a test (no `if n == 100`, no hard-coded inputs). If a test's expected value contradicts the \
specified behaviours, do not write edit blocks: reply with one line `TEST-BUG: <test name>: <why, with the value the \
specification gives>` and nothing else.\n"
    } else {
        ""
    };
    format!(
        "You are a careful software engineer making one small change to a Rust project. \
You are shown the files you may edit, and the acceptance tests your change must make pass. \
Answer with edit blocks and nothing else, in exactly this format:\n\n\
{example}\n<<<<<<< SEARCH\nexact existing lines to replace\n=======\nthe new lines\n>>>>>>> REPLACE\n\n\
Rules:\n\
- Copy the SEARCH lines exactly from the file, with enough surrounding lines that they match only once.\n\
- Several blocks are allowed; they are applied in order.\n\
- To create a file, or to rewrite a whole small file, leave the SEARCH section empty and put the complete file in the REPLACE section. When fixing an earlier failure, prefer rewriting the whole file.\n\
- To delete lines, leave the REPLACE section empty.\n\
- The first line of each block is a file path exactly as listed under 'Editable files' (relative to the repository root).\n\
- Implement the real behaviour; make the tests pass by being correct, never by special-casing them.\n\
Rust pitfalls to avoid:\n\
- Derive `Debug, Clone, PartialEq` (and `Copy` for small enums) instead of implementing them by hand.\n\
- A parser or scanner struct should return owned or copied values from `peek()`/`next()` (for example `Option<Token>` via `.cloned()`), never references into `self`, so `&mut self` methods can still be called while the value is held.\n\
- Do not take two `&mut` into one Vec or slice; use `v.swap(i, j)`. Do not move out of borrowed content: match on `&value`, or `.clone()`.\n\
- Arithmetic on a number that comes from input can overflow and panic (`start - 1` when start is 0, `-x` or `x.abs()` on the smallest signed integer): use `checked_`, `saturating_` or `unsigned_abs` there.\n\
- Use `Result<T, String>` with `format!` messages and the `?` operator; no `unsafe`, no external crates.\n\
{no_tests}\
- Never write placeholders such as `todo!()`, `...` or `// rest unchanged`. Do not explain."
    )
}

const REVIEWER_SYSTEM: &str = "You review one change made by a junior engineer. The project's build and tests already pass, \
so do NOT look for bugs or edge cases and do not judge style; the tests do that. The instructions describe intent: a different \
but equivalent way of getting the behaviour is fine. Generated files (Cargo.lock) are not shown. Reject the change only for one \
of these concrete reasons: (1) something the step instructions explicitly asked for is missing; (2) it changes behaviour the \
step did not ask to change. For every problem, quote one exact line from the diff that shows it and name the reason. If neither \
applies, answer ok.";

#[derive(Debug, Clone, Deserialize)]
pub struct Issue {
    pub quote: String,
    pub problem: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Review {
    ok: bool,
    issues: Vec<Issue>,
}

fn review_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "ok": { "type": "boolean" },
            "issues": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": { "quote": { "type": "string" }, "problem": { "type": "string" } },
                    "required": ["quote", "problem"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["ok", "issues"],
        "additionalProperties": false
    })
}

/// Keep only complaints whose quoted line really occurs in the diff; a reviewer that cannot point at the code is guessing.
#[must_use]
pub fn grounded_issues(issues: Vec<Issue>, diff: &str) -> Vec<Issue> {
    issues
        .into_iter()
        .filter(|i| {
            i.quote
                .lines()
                .map(|l| l.trim().trim_start_matches(['+', '-']).trim())
                .find(|l| !l.is_empty())
                .is_some_and(|first| diff.contains(first))
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct StepReport {
    pub title: String,
    pub attempts: u32,
    pub ok: bool,
    pub note: String,
}

#[derive(Debug)]
pub struct Report {
    pub id: String,
    pub branch: String,
    pub worktree: PathBuf,
    pub log: PathBuf,
    pub ok: bool,
    pub steps: Vec<StepReport>,
    pub tests_passed: usize,
    /// Requirements the final review still found missing.
    pub gaps: Vec<String>,
    /// Things that weaken a result a person should look at: refused test changes, steps built without tests, thin
    /// protection of existing behaviour, crashes at the edges.
    pub warnings: Vec<String>,
    /// Test expectations the coder changed with the judge's approval, in steps that are part of the result. Listed for
    /// whoever wants to look them over; the verdict ignores them (they were no sign of a wrong result in the eval runs).
    pub approved: Vec<String>,
    /// Checks that should have run and did not, and why. They say nothing about the result, so the verdict ignores them.
    pub unchecked: Vec<String>,
    /// Crashes the edge probe found in lines that were there before the run. Listed; the verdict ignores them.
    pub older_crashes: Vec<String>,
    /// Failed tests that mix the library's features (`mixed_tests`) and held up to a second look. Listed, and the
    /// verdict asks to check them.
    pub mixed: Vec<String>,
    pub readme: bool,
    pub report_file: PathBuf,
    /// Wall-clock time of the run.
    pub seconds: u64,
    /// Attempts, tokens and replans, counted from the run's log.
    pub stats: crate::eval::LogStats,
}

/// A question the pipeline asks before it runs a plan that [`risk::assess`] flags; `reply` carries the answer.
#[derive(Debug)]
pub struct Approval {
    pub reasons: Vec<String>,
    pub reply: tokio::sync::oneshot::Sender<bool>,
}

#[derive(Debug)]
pub enum Source {
    /// A git repository: work happens in a new worktree and branch.
    Git(PathBuf),
    /// A plain directory (created if missing), worked in directly.
    Plain(PathBuf),
}

#[derive(Debug)]
pub struct Options {
    pub source: Source,
    pub task: String,
    pub run_dir: PathBuf,
    /// Receives every log event as it happens (the TUI watches a run this way).
    pub events: Option<EventSender>,
    /// Where the memory store lives (`None` turns memory off for this run).
    pub memory_dir: Option<PathBuf>,
    /// Stops the run the way Ctrl-C does (the step in progress is reverted, the report is written) when it fires.
    pub cancel: Option<tokio::sync::oneshot::Receiver<()>>,
    /// Where to ask before running a risky plan (`None`: never ask, as the plain commands do).
    pub approve: Option<tokio::sync::mpsc::UnboundedSender<Approval>>,
}

fn new_id() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format!("r{secs}")
}

/// A directory of its own under `parent`, named like a run: two started in the same second must not share one.
fn new_dir(parent: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(parent)?;
    let id = new_id();
    for n in 1.. {
        let dir = parent.join(if n == 1 {
            id.clone()
        } else {
            format!("{id}-{n}")
        });
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e).with_context(|| format!("creating {}", dir.display())),
        }
    }
    unreachable!("the numbers do not run out")
}

/// The worker sometimes decorates the path (`path/to/src/main.rs`, `./src/main.rs`); map it onto the one editable file it
/// obviously means.
#[must_use]
pub fn canonical_path(path: &str, allowed: &[String]) -> Option<String> {
    if allowed.iter().any(|a| a == path) {
        return None;
    }
    let trimmed = path.trim_start_matches("./");
    let hits: Vec<&String> = allowed
        .iter()
        .filter(|a| *a == trimmed || trimmed.ends_with(&format!("/{a}")))
        .collect();
    (hits.len() == 1).then(|| hits[0].clone())
}

/// Does this gate output blame the planner's test files and nothing else?
///
/// An assertion that panicked inside `tests/`, or
/// compile errors whose locations are all in `tests/` (some only appear once the code exists: `assert_eq!(f().unwrap(),
/// vec![])` cannot infer its type until `f` has a return type). Either may be the test's fault, not the coder's.
#[must_use]
pub fn failure_is_in_the_tests(output: &str) -> bool {
    // the path is the project's (`tests/x.rs`) or, in a workspace, prefixed with the crate's place (`cli/tool/tests/x.rs`)
    let in_tests = |path: &str| {
        let path = path.trim();
        !path.contains("src/") && (path.starts_with("tests/") || path.contains("/tests/"))
    };
    if output
        .lines()
        .filter_map(|l| l.split("panicked at ").nth(1))
        .any(|rest| in_tests(rest.split(':').next().unwrap_or("")))
    {
        return true;
    }
    let locations: Vec<&str> = output
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix("--> "))
        .collect();
    !locations.is_empty() && locations.iter().all(|l| in_tests(l))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Stop {
    Finished,
    Interrupted,
    TimeBudget,
    /// Someone else changed files the run was working on.
    Changed(Vec<String>),
}

/// Put aside what files held before the run wrote to them, for the person whose own changes made the run leave them.
fn keep(run_root: &std::path::Path, kept: &[Kept]) -> Result<()> {
    for file in kept {
        if let Some(before) = &file.before {
            let path = run_root.join("kept").join(&file.path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(path, before)?;
        }
    }
    Ok(())
}

/// The error codes a compiler output mentions.
fn error_codes(output: &str) -> std::collections::BTreeSet<String> {
    output
        .lines()
        .filter_map(|l| l.strip_prefix("error[")?.split(']').next())
        .map(str::to_string)
        .collect()
}

/// Sources as a model that calls them is shown them, in at most `budget` bytes.
///
/// The changed files come first, then the
/// ones read, then the rest. A file that does not fit whole is shown by its declarations, for which room is kept, so no
/// type has to be guessed: a test writer that had not seen the struct of the changed file invented a field, and the code
/// gained it. One whose declarations do not fit either is named as left out.
#[must_use]
pub fn shown_code(
    sources: &[(String, String)],
    changed: &[String],
    read: &[String],
    budget: usize,
) -> String {
    let rank_of = |path: &String| {
        if changed.contains(path) {
            0
        } else if read.contains(path) {
            1
        } else {
            2
        }
    };
    let mut sources: Vec<&(String, String)> = sources.iter().collect();
    sources.sort_by_key(|(path, _)| rank_of(path));
    let paths: Vec<&String> = sources.iter().map(|(path, _)| path).collect();
    let blocks: Vec<(u8, String, String)> = sources
        .into_iter()
        .map(|(path, text)| {
            let whole = format!("=== {path} ===\n{}\n", text.trim_end());
            let short = format!(
                "=== {path} (too long to show whole: its declarations only) ===\n{}\n",
                checks::declarations(text).join("\n")
            );
            let short = if short.len() < whole.len() {
                short
            } else {
                whole.clone()
            };
            (rank_of(path), whole, short)
        })
        .collect();
    // what the declarations of the files still to come need: those of the changed ones, and those of the others, to
    // which a changed file does not give way
    let size = |changed: bool| -> usize {
        blocks
            .iter()
            .filter(|(rank, ..)| (*rank == 0) == changed)
            .map(|(_, _, short)| short.len())
            .sum()
    };
    let (mut changed_later, mut others_later) = (size(true), size(false));
    let mut out = String::new();
    let mut left_out = String::new();
    for ((rank, whole, short), path) in blocks.into_iter().zip(paths) {
        let reserve = if rank == 0 {
            changed_later -= short.len();
            changed_later
        } else {
            others_later -= short.len();
            others_later
        };
        if out.len() + whole.len() + reserve <= budget {
            out.push_str(&whole);
        } else if out.len() + short.len() <= budget {
            out.push_str(&short);
        } else {
            let _ = writeln!(left_out, "=== {path} === (left out: too long)");
        }
    }
    out + &left_out
}

/// The paths whose text differs between `before` and `now`, or that only one of them has. Nothing when there is no
/// `before` to compare with.
#[must_use]
pub fn differing(before: &[(String, String)], now: &[(String, String)]) -> Vec<String> {
    if before.is_empty() {
        return Vec::new();
    }
    let missing = |from: &[(String, String)], file: &(String, String)| !from.contains(file);
    let mut paths: Vec<String> = now
        .iter()
        .filter(|file| missing(before, file))
        .chain(before.iter().filter(|file| missing(now, file)))
        .map(|(path, _)| path.clone())
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

/// The project's other Rust sources, to be shown as context, when all of `src/` fits into `budget` bytes together;
/// nothing otherwise.
#[must_use]
pub fn whole_if_small(
    dir: &std::path::Path,
    files: &[String],
    editable: &[String],
    context: &[String],
    budget: usize,
) -> Vec<String> {
    let sources: Vec<&String> = files
        .iter()
        .filter(|f| {
            f.starts_with("src/")
                && std::path::Path::new(f)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
        })
        .collect();
    let size: u64 = sources
        .iter()
        .filter_map(|f| std::fs::metadata(dir.join(f)).ok())
        .map(|m| m.len())
        .sum();
    if size > budget as u64 {
        return Vec::new();
    }
    sources
        .into_iter()
        .filter(|f| !editable.contains(f) && !context.contains(f))
        .cloned()
        .collect()
}

/// How long the compiled probe of a library may take.
const PROBE_SECS: u64 = 120;
/// The longest the added variants of a probe may run: calls that return at all take no time.
const VARIANT_SECS: u64 = 30;
/// How often the probe is run again after a stack overflow.
const OVERFLOW_RERUNS: usize = 8;

/// What the probe of a library has to say.
#[derive(Debug, Default)]
pub struct Probe {
    /// Where the library's own code crashes, in what the run wrote (or anywhere, for what has no place).
    pub found: Vec<String>,
    /// Crashes raised in lines that were there before the run.
    pub older: Vec<String>,
    /// What was left unprobed although it should have been, and why.
    pub unchecked: Option<String>,
}

/// Whether the edge probe has anything to call: a library, and no binary (a program is probed through its command line).
fn probeable(dir: &Path) -> bool {
    let info = ProjectInfo::detect(dir);
    info.has_lib && !info.has_bin
}

/// The `src/` files among `files`, with their text.
fn read_sources(dir: &Path, files: &[String]) -> Vec<(String, String)> {
    files
        .iter()
        .filter(|f| {
            f.starts_with("src/")
                && std::path::Path::new(f)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
        })
        .filter_map(|f| {
            std::fs::read_to_string(dir.join(f))
                .ok()
                .map(|text| (f.clone(), text))
        })
        .collect()
}

/// How often a probe that does not build is cut down and compiled again: the compiler reports errors in stages.
const REPAIRS: usize = 6;

/// A probe that builds, as much of it as does.
struct Usable {
    file: String,
    /// The tests that were written, and those of them that are still there.
    written: usize,
    kept: usize,
    cut_off: bool,
}

impl Usable {
    /// Whether this is worth running without asking for another one. Of a reply that was cut off nobody knows how much
    /// is missing, so it also takes a fair number of tests.
    const fn enough(&self) -> bool {
        self.kept * 2 >= self.written && (!self.cut_off || self.kept >= 10)
    }
}

/// The test target a file under `tests/` is built as.
fn test_name(path: &str) -> &str {
    path.trim_start_matches("tests/").trim_end_matches(".rs")
}

/// Make a probe file build, leaving out the tests the compiler points at: one wrong call would otherwise take every
/// other one with it. Returns the file that built, if any, and what the compiler said about the file as it came.
async fn build_probe(
    cfg: &Config,
    wt: &Worktree,
    path: &str,
    mut file: String,
) -> Result<(Option<String>, Option<String>)> {
    let name = test_name(path);
    let mut errors = None;
    for _ in 0..=REPAIRS {
        wt.write(path, &file)?;
        // compile first: a probe that does not build says nothing, and its errors can be sent back
        let (built, output) = gate::capture(
            &cfg.gate,
            &wt.dir,
            &["cargo", "test", "--quiet", "--test", name, "--no-run"],
        )
        .await?;
        if built {
            return Ok((Some(file), errors));
        }
        errors.get_or_insert_with(|| gate::trim_output(&gate::drop_warnings(&output), 2500, 500));
        match probe::without(&file, &probe::error_lines_in(&output, path)) {
            Some(rest) => file = rest,
            None => break,
        }
    }
    Ok((None, errors))
}

/// Call a finished library at its edges and say where its own code crashes, apart from crashes in lines that stood in
/// the sources `before` the run. Failing to probe is no reason to doubt the result (`Probe::unchecked` only says what
/// was not done), and nothing of the probe stays in the project.
#[allow(clippy::too_many_lines)]
async fn call_at_edges(
    cfg: &Config,
    planner: &Client,
    task: &str,
    wt: &Worktree,
    log: &Log,
    before: &[(String, String)],
) -> Result<Probe> {
    let info = ProjectInfo::detect(&wt.dir);
    let files = repo::project_files(&wt.dir).await;
    let now = read_sources(&wt.dir, &files);
    let code = shown_code(
        &now,
        &differing(before, &now),
        &[],
        cfg.limits.context_bytes / 2,
    );
    let touched = [probe::PATH.to_string(), "Cargo.toml".to_string()];
    wt.look(&touched)?;
    let manifest = std::fs::read_to_string(wt.dir.join("Cargo.toml")).unwrap_or_default();
    let name = test_name(probe::PATH);
    let quick = crate::config::Gate {
        timeout_secs: cfg.gate.timeout_secs.min(PROBE_SECS),
        ..cfg.gate.clone()
    };
    let mut previous: Option<probe::Rejected> = None;
    let mut rejected_attempts = Vec::new();
    let mut skipped = None;
    let mut best: Option<Usable> = None;
    for _ in 0..2 {
        let written = probe::write(planner, task, &info, &code, previous.as_ref()).await;
        let (file, cut_off) = match written {
            Ok(Ok(file)) => (file, false),
            Ok(Err(probe::Rejected::CutOff { file: Some(file) })) => (file, true),
            Ok(Err(rejected)) => {
                rejected_attempts.push(rejected.record());
                previous = Some(rejected);
                continue;
            }
            Err(e) => {
                skipped = Some(format!("the model could not be asked: {e:#}"));
                break;
            }
        };
        if let Some(updated) = tdd::register_target(&manifest, probe::PATH) {
            wt.write("Cargo.toml", &updated)?;
        }
        let complete = if cut_off {
            probe::without(&file, &std::collections::BTreeSet::default())
                .unwrap_or_else(|| file.clone())
        } else {
            file.clone()
        };
        let (built, errors) = build_probe(cfg, wt, probe::PATH, complete).await?;
        let written = probe::tests(&file);
        if cut_off {
            let rejected = probe::Rejected::CutOff {
                file: Some(file.clone()),
            };
            rejected_attempts.push(rejected.record());
            previous = Some(rejected);
        } else if let Some(errors) = errors {
            let rejected = probe::Rejected::DidNotCompile { file, errors };
            rejected_attempts.push(rejected.record());
            previous = Some(rejected);
        }
        let Some(file) = built else {
            continue;
        };
        let usable = Usable {
            kept: probe::tests(&file),
            written,
            cut_off,
            file,
        };
        let enough = usable.enough();
        if enough || best.as_ref().is_none_or(|b| usable.kept > b.kept) {
            best = Some(usable);
        }
        if enough {
            break;
        }
    }
    let (mut found, mut older) = (Vec::new(), Vec::new());
    let unchecked = if let Some(best) = best {
        // the same tests with the other large numbers, run apart: what they cost nobody has weighed
        let (added, mut variants) = probe::variants(&best.file);
        let mut code = format!("{}{added}", best.file);
        wt.write(probe::PATH, &code)?;
        let build = ["cargo", "test", "--quiet", "--test", name, "--no-run"];
        if variants > 0 && !gate::capture(&cfg.gate, &wt.dir, &build).await?.0 {
            (code, variants) = (best.file.clone(), 0);
            wt.write(probe::PATH, &code)?;
        }
        // a crash that takes the whole run down must not take the earlier messages with it (`--nocapture`)
        let command = [
            "cargo",
            "test",
            "--quiet",
            "--test",
            name,
            "--",
            "--nocapture",
        ];
        let own = [&command[..], &["--skip", probe::SWAPPED]].concat();
        let mut crashes = Vec::new();
        // a stack overflow ends the whole run: it is run again without the test that overflowed, so that the others
        // get their turn (`--skip` matches parts of names; the numbers in them keep one test's name out of another's)
        let mut overflowed: Vec<String> = Vec::new();
        let (cut_short, tests_lost) = loop {
            let skips: Vec<&str> = overflowed
                .iter()
                .flat_map(|test| ["--skip", test.as_str()])
                .collect();
            // one call that never returns must not take what the other tests found with it
            let ran = Box::pin(gate::capture_partial(
                &quick,
                &wt.dir,
                &[&own[..], &skips].concat(),
            ))
            .await?;
            probe::add_findings(&mut crashes, &ran.output);
            if let Some(secs) = ran.stopped {
                crashes.push(probe::stopped(&ran.output, secs));
            }
            match probe::overflowed(&ran.output) {
                Some(test) if overflowed.len() < OVERFLOW_RERUNS && !overflowed.contains(&test) => {
                    overflowed.push(test);
                }
                other => break (probe::ran_out_of_memory(&ran.output), other.is_some()),
            }
        };
        probe::name_overflows(&mut crashes, &overflowed);
        let mut unfinished = None;
        if variants > 0 {
            let brief = crate::config::Gate {
                timeout_secs: quick.timeout_secs.min(VARIANT_SECS),
                ..quick.clone()
            };
            let swapped = [&command[..], &[probe::SWAPPED]].concat();
            // being stopped is no finding here: these are calls nobody wrote with their cost in mind
            let ran = Box::pin(gate::capture_partial(&brief, &wt.dir, &swapped)).await?;
            probe::add_findings(&mut crashes, &ran.output);
            if ran.stopped.is_some() {
                unfinished = Some("did not finish in time");
            } else if probe::ran_out_of_memory(&ran.output) {
                unfinished = Some("ran out of memory");
            } else if probe::overflowed(&ran.output).is_some() {
                unfinished = Some("ended on a stack overflow");
            }
        }
        (found, older) = probe::by_age(crashes, &wt.dir, before);
        log.event(
            "library-probe",
            json!({
                "found": found,
                "older": older,
                "cut_short": cut_short,
                "tests": best.kept,
                "left_out": best.written - best.kept,
                "cut_off": best.cut_off,
                "variants": variants,
                "variants_unfinished": unfinished,
                "overflowed": overflowed,
                "tests_lost": tests_lost,
                "code": code,
                "attempts": rejected_attempts,
            }),
        );
        let mut partly = Vec::new();
        if cut_short {
            partly.push("a call ran out of memory, which ends the probe".to_string());
        }
        if tests_lost {
            partly.push(
                "a stack overflow ended the probe, so tests of it may not have run".to_string(),
            );
        }
        if let Some(how) = unfinished {
            partly.push(format!(
                "the {variants} added test(s) with other large numbers {how}"
            ));
        }
        if best.cut_off {
            partly.push(format!(
                "the reply was cut off at its length limit, and {} test(s) of what there was of it ran",
                best.kept
            ));
        } else if best.written > best.kept {
            partly.push(format!(
                "{} of the probe's {} tests did not compile and were left out",
                best.written - best.kept,
                best.written
            ));
        }
        (!partly.is_empty()).then(|| {
            format!(
                "the library was only partly called at its edges: {}",
                partly.join("; ")
            )
        })
    } else {
        let reason = skipped.unwrap_or_else(|| {
            previous
                .as_ref()
                .map_or("no probe was made", probe::Rejected::reason)
                .to_string()
        });
        log.event(
            "library-probe-skipped",
            json!({ "reason": reason, "attempts": rejected_attempts }),
        );
        Some(format!("the library was not called at its edges: {reason}"))
    };
    if wt.dir.join(probe::PATH).exists() {
        wt.remove(probe::PATH)?;
    }
    if tdd::register_target(&manifest, probe::PATH).is_some() {
        wt.write("Cargo.toml", &manifest)?;
    }
    Ok(Probe {
        found,
        older,
        unchecked,
    })
}

/// How many failed mixed tests are given a second look.
const MOST_JUDGED: usize = 6;

/// What the tests that mix features have to say.
#[derive(Debug, Default)]
pub struct Mixed {
    /// Tests that failed and that the second look agrees with, one line each.
    pub failed: Vec<String>,
    /// What was left undone although it should have been, and why.
    pub unchecked: Option<String>,
}

/// Run tests in which a finished library's features meet and say which fail for a reason that holds up to a second
/// look. Like the probe, this is no reason to doubt a result by itself when it cannot be done, and nothing of it stays
/// in the project.
#[allow(clippy::too_many_lines)]
async fn check_mixed(
    cfg: &Config,
    planner: &Client,
    task: &str,
    wt: &Worktree,
    log: &Log,
    before: &[(String, String)],
) -> Result<Mixed> {
    let info = ProjectInfo::detect(&wt.dir);
    let files = repo::project_files(&wt.dir).await;
    let now = read_sources(&wt.dir, &files);
    let earlier = shown_code(
        before,
        &differing(before, &now),
        &[],
        cfg.limits.context_bytes / 2,
    );
    let view = mixed::view(task, &info, &earlier, &now);
    let not_done = |why: String| {
        log.event("mixed-tests-skipped", json!({ "reason": why }));
        Ok(Mixed {
            failed: Vec::new(),
            unchecked: Some(format!("no tests mixing features were run: {why}")),
        })
    };
    let (file, cut_off) = match mixed::write(planner, &view).await {
        Ok(Some(written)) => written,
        Ok(None) => return not_done("the reply held no tests".to_string()),
        Err(e) => return not_done(format!("the model could not be asked: {e:#}")),
    };
    let file = if cut_off {
        probe::without(&file, &std::collections::BTreeSet::default()).unwrap_or(file)
    } else {
        file
    };
    let touched = [mixed::PATH.to_string(), "Cargo.toml".to_string()];
    wt.look(&touched)?;
    let manifest = std::fs::read_to_string(wt.dir.join("Cargo.toml")).unwrap_or_default();
    if let Some(updated) = tdd::register_target(&manifest, mixed::PATH) {
        wt.write("Cargo.toml", &updated)?;
    }
    let result = match build_probe(cfg, wt, mixed::PATH, file).await? {
        (None, errors) => {
            log.event(
                "mixed-tests-skipped",
                json!({ "reason": "did not compile", "errors": errors }),
            );
            Mixed {
                failed: Vec::new(),
                unchecked: Some(
                    "no tests mixing features were run: they did not compile".to_string(),
                ),
            }
        }
        (Some(file), _) => {
            let quick = crate::config::Gate {
                timeout_secs: cfg.gate.timeout_secs.min(PROBE_SECS),
                ..cfg.gate.clone()
            };
            let command = ["cargo", "test", "--quiet", "--test", test_name(mixed::PATH)];
            let ran = Box::pin(gate::capture_partial(&quick, &wt.dir, &command)).await?;
            let mut failed = Vec::new();
            let mut records = Vec::new();
            let mut judged = 0;
            let mut unjudged = 0;
            for failure in mixed::failures(&ran.output) {
                let mut verdict = None;
                if !failure.own_fault() {
                    if judged < MOST_JUDGED {
                        judged += 1;
                        verdict = mixed::judge(planner, &view, &file, &failure)
                            .await
                            .unwrap_or_default();
                    }
                    match &verdict {
                        Some((true, _)) => failed.push(failure.line()),
                        Some((false, _)) => {}
                        None => unjudged += 1,
                    }
                }
                records.push(json!({
                    "test": failure.test,
                    "said": gate::trim_output(&failure.said, 1000, 300),
                    "own_fault": failure.own_fault(),
                    "judged_right": verdict.as_ref().map(|v| v.0),
                    "why": verdict.map(|v| v.1),
                }));
            }
            let finished = ran.output.contains("test result:");
            log.event(
                "mixed-tests",
                json!({
                    "tests": probe::tests(&file),
                    "failed": records,
                    "finished": finished,
                    "code": file,
                }),
            );
            let mut partly = Vec::new();
            if !finished {
                partly.push("the run of the tests did not finish".to_string());
            }
            if unjudged > 0 {
                partly.push(format!("{unjudged} failed test(s) got no second look"));
            }
            Mixed {
                failed,
                unchecked: (!partly.is_empty()).then(|| {
                    format!(
                        "the tests mixing features were only partly checked: {}",
                        partly.join("; ")
                    )
                }),
            }
        }
    };
    if wt.dir.join(mixed::PATH).exists() {
        wt.remove(mixed::PATH)?;
    }
    if tdd::register_target(&manifest, mixed::PATH).is_some() {
        wt.write("Cargo.toml", &manifest)?;
    }
    Ok(result)
}

/// The edge probe alone, on a copy of a finished project, which is left as it is.
///
/// `before` is the project as it was
/// before the work whose result is probed (without it every line counts as new). Returns what was found and the log,
/// which holds the probe.
pub async fn probe_only(
    cfg: &Config,
    dir: &Path,
    task: &str,
    before: Option<&Path>,
    run_dir: &Path,
) -> Result<(Probe, PathBuf)> {
    quench_core::ensure!(
        probeable(dir),
        "{} is not a library without a binary: only those are probed",
        dir.display()
    );
    let (wt, log, before, log_path) = copy_to_check(dir, before, run_dir, "probe")?;
    let planner = Client::new(cfg.models.planner.clone())?;
    let probe = Box::pin(call_at_edges(cfg, &planner, task, &wt, &log, &before)).await?;
    Ok((probe, log_path))
}

/// The tests that mix features alone, on a copy of a finished library, as [`probe_only`].
pub async fn mixed_only(
    cfg: &Config,
    dir: &Path,
    task: &str,
    before: Option<&Path>,
    run_dir: &Path,
) -> Result<(Mixed, PathBuf)> {
    quench_core::ensure!(
        probeable(dir),
        "{} is not a library without a binary: only those are checked this way",
        dir.display()
    );
    let (wt, log, before, log_path) = copy_to_check(dir, before, run_dir, "mixed")?;
    let planner = Client::new(cfg.models.planner.clone())?;
    let mixed = Box::pin(check_mixed(cfg, &planner, task, &wt, &log, &before)).await?;
    Ok((mixed, log_path))
}

/// A copy of a finished project under `run_dir` for a check of its own, with its log and the sources of the project as
/// it was `before` the work.
#[allow(clippy::type_complexity)]
fn copy_to_check(
    dir: &Path,
    before: Option<&Path>,
    run_dir: &Path,
    kind: &str,
) -> Result<(Worktree, Log, Vec<(String, String)>, PathBuf)> {
    if let Some(before) = before {
        quench_core::ensure!(
            before.join("src").is_dir(),
            "{} has no src directory",
            before.display()
        );
    }
    let run_root = new_dir(&run_dir.join(kind))?;
    let copy = run_root.join("project");
    std::fs::create_dir_all(&copy)?;
    // so that a run directory inside the project is not copied into itself
    std::fs::write(run_dir.join(repo::RUN_DIR_MARKER), "")?;
    let mut files = repo::walk_files(dir);
    if dir.join("Cargo.lock").exists() {
        files.push("Cargo.lock".to_string());
    }
    for file in &files {
        let to = copy.join(file);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(dir.join(file), &to).with_context(|| format!("copying {file}"))?;
    }
    let before = before.map_or_else(Vec::new, |b| read_sources(b, &repo::walk_files(b)));
    let log_path = run_root.join("log.jsonl");
    let log = Log::new(log_path.clone(), None);
    let wt = Worktree::plain(&copy)?;
    Ok((wt, log, before, log_path))
}

fn declined() -> StepReport {
    StepReport {
        title: "(declined)".into(),
        attempts: 0,
        ok: false,
        note: "a plan was declined at the confirmation; nothing of it was run".into(),
    }
}

/// `TEST-BUG: ...` on a line of its own: the coder's claim that an acceptance test contradicts the specification.
fn test_bug_claim(reply: &str) -> Option<String> {
    reply
        .lines()
        .find_map(|l| l.trim().strip_prefix("TEST-BUG:"))
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
}

/// What a step gathers while it runs: how often the judge refused, and what to tell if its code ends up in the result.
#[derive(Debug, Default)]
pub struct StepNotes {
    refused: u32,
    notes: Vec<String>,
    /// Refused changes whose original expectations still stand.
    pub stood: Vec<Refusal>,
    /// See [`Report::approved`].
    approved: Vec<String>,
}

/// A change of expected values the judge refused.
#[derive(Debug)]
pub struct Refusal {
    pub path: String,
    pub removed: Vec<String>,
    pub added: Vec<String>,
}

impl StepNotes {
    /// A later change of `path` went through: what it took out no longer stands, so no refusal can say it does.
    pub fn replaced(&mut self, path: &str, removed: &[String]) {
        for line in removed {
            for refusal in self.stood.iter_mut().filter(|r| r.path == path) {
                if let Some(at) = refusal.removed.iter().position(|l| l == line) {
                    refusal.removed.remove(at);
                }
            }
        }
        self.stood.retain(|r| !r.removed.is_empty());
    }

    /// What to tell about the step `title` once its code is in the result.
    pub fn warnings(&mut self, title: &str) -> Vec<String> {
        let mut told = std::mem::take(&mut self.notes);
        told.extend(self.stood.drain(..).map(|r| {
            format!(
                "a change of expected values in {} (step \"{title}\") was refused, so the code had to meet the original: {} (wanted {})",
                r.path,
                first_of(&r.removed),
                first_of(&r.added)
            )
        }));
        told
    }
}

/// One line of an assertion list, for a report.
fn first_of(lines: &[String]) -> String {
    let first: String = lines
        .first()
        .map_or("", String::as_str)
        .chars()
        .take(100)
        .collect();
    match lines.len() {
        0 => "(removed)".to_string(),
        1 => format!("`{first}`"),
        n => format!("`{first}` and {} more", n - 1),
    }
}

struct StepResult {
    attempts: u32,
    outcome: std::result::Result<(), String>,
    /// The compiler output of every failed build of the step's attempts (what a merge for compiling reads).
    build_errors: String,
}

struct Pipeline<'a> {
    cfg: &'a Config,
    planner: Client,
    worker: Client,
    /// Who rules on changed test expectations.
    judge: Client,
    wt: &'a Worktree,
    log: &'a Log,
    /// Where this run's log and report go.
    run_root: &'a std::path::Path,
    task: &'a str,
    /// The real command the task wants an equivalent of (see `oracle`).
    reference: Option<PathBuf>,
    /// The project's files when the run began.
    initial_files: Vec<String>,
    /// The `src/` files of an existing project as they were when the run began: `(path, text)`. The test writer reads
    /// them, so that what it expects of old behaviour is what the code really does.
    originals: Vec<(String, String)>,
    /// Every `src/` file as it was when the run began, however short: what the edge probe tells old lines by.
    before_src: Vec<(String, String)>,
    info: ProjectInfo,
    memory: Option<Memory>,
    /// The task's requirements as a checklist: given to every planning call and checked one by one at the end.
    requirements: Vec<String>,
    approve: Option<tokio::sync::mpsc::UnboundedSender<Approval>>,
}

#[derive(Default)]
struct State {
    plan: Option<Plan>,
    done: Vec<String>,
    api: Vec<String>,
    reports: Vec<StepReport>,
    step_no: usize,
    replans_left: u32,
    /// Replans made in this run, against `limits.max_replans`.
    replans_total: u32,
    ok: bool,
    /// Bumped whenever the plan is replaced, so a prefetched test file for the old plan is recognised as stale.
    plan_id: usize,
    /// The planner writing the next step's tests while the worker codes the current one: (plan id, step index, task).
    prefetch: Option<(usize, usize, tokio::task::JoinHandle<Result<String>>)>,
    /// Changes of expected values that went through without the check agreeing.
    unverified: Vec<String>,
    /// See [`Report::warnings`]; only what concerns code that is part of the result.
    warnings: Vec<String>,
    /// See [`Report::unchecked`].
    unchecked: Vec<String>,
    /// See [`Report::approved`].
    approved: Vec<String>,
    /// See [`Report::older_crashes`].
    older_crashes: Vec<String>,
    /// See [`Report::mixed`].
    mixed: Vec<String>,
}

impl Pipeline<'_> {
    /// Ask whether to run `plan` when it is risky (see `risk.rs`); `true` when nothing needs asking or the answer is yes.
    async fn approve(&self, plan: &Plan) -> bool {
        let Some(tx) = &self.approve else { return true };
        // "Breaking" means breaking code that was there before this run; the run's own earlier steps are not the person's code.
        let reasons = risk::assess(plan, &self.initial_files);
        if reasons.is_empty() {
            return true;
        }
        let (reply, answer) = tokio::sync::oneshot::channel();
        self.log
            .event("approval-asked", json!({ "reasons": reasons }));
        if tx.send(Approval { reasons, reply }).is_err() {
            return false;
        }
        let yes = answer.await.unwrap_or(false);
        self.log.event("approval", json!({ "approved": yes }));
        yes
    }

    /// Take back what the unfinished step wrote. A file someone else has changed since cannot be taken back, and then
    /// the code is not what the run thinks it is: that stops it.
    async fn revert(&self) -> Result<()> {
        let kept = self.wt.reset().await?;
        if kept.is_empty() {
            return Ok(());
        }
        keep(self.run_root, &kept)?;
        Err(Foreign(kept.into_iter().map(|k| k.path).collect()).into())
    }

    fn stage(&self, name: &str, detail: &str) {
        self.log
            .event("stage", json!({ "stage": name, "detail": detail }));
        crate::log::progress(&format!("[{name}] {detail}"));
    }

    /// Before an existing project is changed, record what it does today: tests the planner writes from the code, of which
    /// those that pass on the unchanged code stay. They are held to like any earlier test, so a step cannot silently
    /// break behaviour that the project's own tests never mentioned. Failing to write them is no reason to stop.
    #[allow(clippy::too_many_lines)]
    async fn characterize(&self, state: &mut State, plan: &Plan) -> Result<()> {
        if !(self.cfg.pipeline.tdd && self.cfg.pipeline.characterize) || self.originals.is_empty() {
            return Ok(());
        }
        self.stage("tests", "recording what the project does today");
        let changed: Vec<String> = plan.steps.iter().flat_map(|s| s.files.clone()).collect();
        let read: Vec<String> = plan
            .steps
            .iter()
            .flat_map(|s| s.context_files.clone())
            .collect();
        let existing = self.existing_code(&changed, &read);
        let path = tdd::test_path(state.step_no + 1, "existing behaviour");
        let name = path.trim_start_matches("tests/").trim_end_matches(".rs");
        let command = ["cargo", "test", "--quiet", "--test", name];
        let touched = [path.clone(), "Cargo.toml".to_string()];
        self.wt.look(&touched)?;
        let manifest = std::fs::read_to_string(self.wt.dir.join("Cargo.toml")).unwrap_or_default();
        // Two rounds: the second shows the planner what failed, because the inputs of a test that guessed wrong are
        // often the interesting ones. The round that leaves the most passing tests wins.
        let mut previous: Option<(String, String)> = None;
        let mut best: Option<(usize, usize, String)> = None;
        for _ in 0..2 {
            let written = tdd::write_characterization(
                &self.planner,
                self.task,
                &self.info,
                &existing,
                previous.as_ref().map(|(c, o)| (c.as_str(), o.as_str())),
            )
            .await;
            let code = match written {
                Ok(code) => code,
                Err(e) => {
                    self.log
                        .event("characterize-failed", json!({ "why": format!("{e:#}") }));
                    break;
                }
            };
            self.wt.write(&path, &code)?;
            if let Some(updated) = tdd::register_target(&manifest, &path) {
                self.wt.write("Cargo.toml", &updated)?;
            }
            let (ok, output) = gate::capture(&self.cfg.gate, &self.wt.dir, &command).await?;
            let kept = if ok {
                Some((code.clone(), output.clone()))
            } else {
                self.passing_part(&path, &code, &output).await?
            };
            match kept {
                Some((kept, run)) => {
                    let passing = gate::count_passed(&run);
                    if passing > best.as_ref().map_or(0, |b| b.0) {
                        let count = |file: &str| file.matches("#[test]").count();
                        let dropped = count(&code).saturating_sub(count(&kept));
                        best = Some((passing, dropped, kept));
                    }
                }
                None => self
                    .log
                    .event("characterize-failed", json!({ "why": output })),
            }
            if ok {
                break;
            }
            let shown: String = output.chars().take(6000).collect();
            previous = Some((code, shown));
        }
        // what the task is meant to change must not be pinned down
        let mut changed = 0;
        if let Some((tests, dropped, code)) = best.take() {
            let changing = tdd::changed_by_task(&self.planner, self.task, &code)
                .await
                .unwrap_or_default();
            let rest = checks::without_tests(&code, &changing);
            let left = rest.matches("#[test]").count();
            if left > 0 {
                let removed = tests.saturating_sub(left);
                changed = removed;
                best = Some((left, dropped + removed, rest));
            }
        }
        let Some((tests, dropped, code)) = best else {
            state.warnings.push(
                "no test of what the project did before this run could be recorded: nothing but its own tests guards the old behaviour".to_string(),
            );
            self.wt.remove(&path)?;
            self.wt.write("Cargo.toml", &manifest)?;
            return Ok(());
        };
        self.wt.write(&path, &code)?;
        // now: the formatting after a later step puts back files that step did not write
        if self.cfg.pipeline.format {
            let before = self.wt.before_tool();
            gate::format(&self.cfg.gate, &self.wt.dir).await;
            self.wt.after_tool(before, Others::Restore)?;
        }
        if tdd::register_target(&manifest, &path).is_some() {
            self.log.event("test-target", json!({ "path": path }));
        }
        self.log.event(
            "characterized",
            json!({ "path": path, "tests": tests, "dropped": dropped, "changed_by_task": changed, "code": code }),
        );
        crate::log::progress(&format!(
            "[tests] {tests} test(s) of today's behaviour recorded in {path}"
        ));
        if dropped >= tests {
            state.warnings.push(format!(
                "only {tests} test(s) of earlier behaviour were kept ({dropped} dropped as wrong or as changed by the task): old behaviour is thinly guarded"
            ));
        }
        state.step_no += 1;
        self.wt.commit("tests of existing behaviour").await
    }

    /// What passes of a test file at `path` that failed on the unchanged code, with the output of that run: tests the
    /// compiler points at are left out, and so are those that fail, which expect the wrong thing. `None` when nothing
    /// can be kept.
    async fn passing_part(
        &self,
        path: &str,
        code: &str,
        output: &str,
    ) -> Result<Option<(String, String)>> {
        let command = ["cargo", "test", "--quiet", "--test", test_name(path)];
        let mut code = code.to_string();
        let mut output = output.to_string();
        if tdd::failed_tests(&output).is_empty() {
            // nothing ran far enough to fail: a file that does not compile, if it is that
            let (Some(built), Some(errors)) = build_probe(self.cfg, self.wt, path, code).await?
            else {
                return Ok(None);
            };
            self.log.event(
                "characterize-trimmed",
                json!({ "left": probe::tests(&built), "errors": errors }),
            );
            code = built;
            let (ok, ran) = gate::capture(&self.cfg.gate, &self.wt.dir, &command).await?;
            if ok {
                return Ok(Some((code, ran)));
            }
            output = ran;
        }
        let wrong = tdd::failed_tests(&output);
        if wrong.is_empty() {
            return Ok(None);
        }
        let rest = checks::without_tests(&code, &wrong);
        self.wt.write(path, &rest)?;
        let (ok, ran) = gate::capture(&self.cfg.gate, &self.wt.dir, &command).await?;
        Ok(ok.then_some((rest, ran)))
    }

    /// The code the project had before this run, the files in `first` ahead, as far as the budget reaches.
    fn existing_code(&self, changed: &[String], read: &[String]) -> String {
        shown_code(
            &self.originals,
            changed,
            read,
            self.cfg.limits.context_bytes / 2,
        )
    }

    pub async fn context(&self) -> Result<String> {
        let info = ProjectInfo::detect(&self.wt.dir);
        let layout = match (info.has_lib, info.has_bin) {
            (true, true) => format!(
                "a library crate `{}` with a thin binary `src/main.rs` (put the logic in the library)",
                info.ident()
            ),
            (false, true) => format!("a binary crate `{}` only", info.name),
            _ => format!(
                "a library crate `{}` only: it has no binary, so do not plan a `src/main.rs` or any command-line entry point",
                info.ident()
            ),
        };
        Ok(format!(
            "Project layout: {layout}.\n{}",
            repo::repo_context(
                &self.wt.dir,
                (self.cfg.limits.context_bytes / 2).max(24_000)
            )
            .await?
        ))
    }

    /// Write the planner's tests for step `idx`; returns (path, text). Tests that are malformed (not merely ahead of the
    /// code) are sent back for repair; if they stay malformed the step proceeds without them.
    async fn make_tests(
        &self,
        plan: &Plan,
        idx: usize,
        step_no: usize,
        api: &[String],
        extra: Option<&str>,
        mut initial: Option<String>,
    ) -> Result<Option<(String, String)>> {
        let path = tdd::test_path(step_no, &plan.steps[idx].title);
        self.wt.look(&[path.clone(), "Cargo.toml".to_string()])?;
        let manifest = std::fs::read_to_string(self.wt.dir.join("Cargo.toml")).unwrap_or_default();
        let mut feedback = extra.map(str::to_string);
        for _ in 0..3 {
            let code = match initial.take() {
                Some(code) => code,
                None => {
                    tdd::write_tests(
                        &self.planner,
                        self.task,
                        plan,
                        idx,
                        tdd::Known {
                            info: &self.info,
                            earlier_api: api,
                            existing: &self.existing_code(
                                &plan.steps[idx].files,
                                &plan.steps[idx].context_files,
                            ),
                        },
                        feedback.as_deref(),
                    )
                    .await?
                }
            };
            self.wt.write(&path, &code)?;
            if let Some(updated) = tdd::register_target(&manifest, &path) {
                self.wt.write("Cargo.toml", &updated)?;
                self.log.event("test-target", json!({ "path": path }));
                crate::log::progress(&format!(
                    "[tests] added a [[test]] entry for {path} to Cargo.toml: automatic tests are off there"
                ));
            }
            let (_, output) = gate::capture(
                &self.cfg.gate,
                &self.wt.dir,
                &["cargo", "check", "--tests", "--quiet"],
            )
            .await?;
            let broken = tdd::syntax_errors(&output);
            if broken.is_empty() {
                let code = if self.cfg.pipeline.verify_tests {
                    self.second_opinion(&path, code, &output).await?
                } else {
                    code
                };
                self.log.event(
                    "tests",
                    json!({ "path": path, "lines": code.lines().count(), "code": code }),
                );
                return Ok(Some((path, code)));
            }
            self.log
                .event("tests-malformed", json!({ "path": path, "errors": broken }));
            feedback = Some(format!(
                "It does not parse/compile as a test file:\n{}",
                broken.join("\n")
            ));
        }
        self.wt.remove(&path)?;
        // an entry for a file that is gone would break every build
        if tdd::register_target(&manifest, &path).is_some() {
            self.wt.write("Cargo.toml", &manifest)?;
        }
        Ok(None)
    }

    /// Have the expectations of a new test file worked out again, blind (see [`rederive`]), and return the file to
    /// use. A changed file is kept only if it compiles no worse than before (`output`: what the compiler said then).
    async fn second_opinion(&self, path: &str, code: String, output: &str) -> Result<String> {
        self.stage("tests", "working out the expected values a second time");
        let outcome = match rederive::review(&self.planner, self.task, &code).await {
            Ok(outcome) => outcome,
            Err(e) => {
                self.log.event(
                    "tests-rederive-failed",
                    json!({ "path": path, "why": format!("{e:#}") }),
                );
                return Ok(code);
            }
        };
        let mut kept = false;
        let mut result = code.clone();
        if let Some(changed) = &outcome.file {
            self.wt.write(path, changed)?;
            let (_, now) = gate::capture(
                &self.cfg.gate,
                &self.wt.dir,
                &["cargo", "check", "--tests", "--quiet"],
            )
            .await?;
            if tdd::syntax_errors(&now).is_empty()
                && error_codes(&now).is_subset(&error_codes(output))
            {
                kept = true;
                result = changed.clone();
            } else {
                self.wt.write(path, &code)?;
            }
        }
        self.log.event(
            "tests-rederived",
            json!({ "path": path, "checked": outcome.checked, "differed": outcome.differed, "changed": outcome.changed, "kept": kept }),
        );
        Ok(result)
    }

    /// Ask the planner whether a failing planner-written test is itself wrong.
    async fn test_is_wrong(
        &self,
        step: &Step,
        test: &str,
        failure: &str,
    ) -> Result<Option<(String, Vec<String>)>> {
        let impl_files = repo::read_files(&self.wt.dir, &step.files, self.cfg.limits.context_bytes);
        let schema = json!({
            "type": "object",
            "properties": {
                "test_is_wrong": { "type": "boolean" },
                "reason": { "type": "string" },
                "corrected_behaviors": { "type": "array", "maxItems": 10, "items": { "type": "string", "maxLength": 260 } }
            },
            "required": ["test_is_wrong", "reason", "corrected_behaviors"],
            "additionalProperties": false
        });
        let user = format!(
            "Task statement (the highest authority):\n{}\n\nStep: {}\n{}\nBehaviours written for the step:\n- {}\n\nTest file:\n{test}\n\nImplementation:\n{impl_files}\n\nFailure:\n{failure}\n",
            self.task,
            step.title,
            step.instructions,
            step.behaviors.join("\n- ")
        );
        let system = "A test written from a plan fails against an implementation. Decide which is wrong. The task statement \
is the highest authority; the step's behaviours were derived from it and may contain mistakes, and the test was derived from \
the behaviours. A compile error located in the test file is the test's fault (say test_is_wrong = true) unless the \
implementation's public signature differs from the API the step specifies. Recompute the failing assertion's expected value by hand, applying the task statement's rules literally to the \
failing input. Say test_is_wrong = true if the test's expectation (or the behaviour it came from) contradicts the task \
statement or its arithmetic is wrong. Say false only if the implementation really breaks the task statement; if you are unsure, \
say false. Give the reason in one or two sentences with the correct expected value. When test_is_wrong is true, also return \
corrected_behaviors: the step's complete behaviour list with every wrong example fixed (an empty list if the behaviours \
need no change).";
        let reply = self
            .planner
            .chat(
                &[Message::system(system), Message::user(user)],
                Some(("dispute", &schema)),
            )
            .await?;
        let v: Value = quench_serde::json::from_str(&reply.text).unwrap_or(Value::Null);
        self.log.event("dispute", v.clone());
        if v["test_is_wrong"].as_bool() != Some(true) {
            return Ok(None);
        }
        let corrected = v["corrected_behaviors"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|b| b.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        Ok(Some((
            v["reason"].as_str().unwrap_or("").to_string(),
            corrected,
        )))
    }

    /// Ask the planner whether a failing planner-written test is wrong; if so, rewrite the tests. Returns whether they were
    /// replaced.
    async fn dispute(
        &self,
        plan: &mut Plan,
        idx: usize,
        step_no: usize,
        state: &State,
        tests: &mut Option<(String, String)>,
        failure: &str,
    ) -> Result<bool> {
        let step = plan.steps[idx].clone();
        let step = &step;
        self.stage("dispute", "asking the planner whether the test is wrong");
        let Some((_, code)) = tests.clone() else {
            return Ok(false);
        };
        let Some((reason, corrected)) = self.test_is_wrong(step, &code, failure).await? else {
            return Ok(false);
        };
        if !corrected.is_empty() {
            plan.steps[idx].behaviors = corrected;
        }
        let feedback = format!(
            "{reason}\nThe failing output was:\n{}",
            gate::trim_output(failure, 1500, 800)
        );
        self.make_tests(plan, idx, step_no, &state.api, Some(&feedback), None)
            .await?
            .map_or_else(
                || Ok(false),
                |fixed| {
                    *tests = Some(fixed);
                    Ok(true)
                },
            )
    }

    /// `src/lib.rs` and `src/main.rs` hold module declarations and re-exports, which almost every step needs to touch even
    /// when its plan forgot to list them (a new module is useless until the crate root declares and exports it). They are
    /// always editable.
    /// `Some(why)` when an edit changes what a test expects and the specification does not support the change. After two
    /// refusals in a step the change is let through and recorded as an open issue, so a mistaken judge cannot block a run.
    async fn refuse_test_change(
        &self,
        step: &Step,
        path: &str,
        old: &str,
        new: &str,
        seen: &mut StepNotes,
        state: &mut State,
    ) -> Option<String> {
        if !self.cfg.pipeline.verify_test_changes {
            return None;
        }
        let (removed, added) = checks::changed_expectations(old, new);
        if removed.is_empty() {
            return None;
        }
        self.stage("judge", "checking the changed expected values");
        let scratch = std::env::temp_dir().join(format!("artificer-judge-{}", std::process::id()));
        let existing = self
            .originals
            .iter()
            .fold(String::new(), |mut out, (path, text)| {
                let _ = writeln!(out, "{path}:\n```rust\n{text}\n```");
                out
            });
        let change = arbiter::Change {
            existing: &existing,
            task: self.task,
            behaviours: &step.behaviors,
            path,
            removed: &removed,
            added: &added,
            file: new,
        };
        let reference = self
            .reference
            .as_deref()
            .map(|command| (command, scratch.as_path()));
        let method = arbiter::Method {
            second_look: self.cfg.pipeline.think_on_refusal,
            votes: self.cfg.pipeline.judge_votes,
            excerpts: self.cfg.pipeline.judge_excerpts,
        };
        let judged = arbiter::judge(&self.judge, &change, reference, method).await;
        let _ = std::fs::remove_dir_all(&scratch);
        let verdict = match judged {
            Ok(v) => v,
            Err(e) => arbiter::Verdict {
                accept: false,
                verdict: "neither".into(),
                reason: format!("the judgement failed: {e:#}"),
            },
        };
        let overruled = !verdict.accept && seen.refused >= 2;
        self.log.event(
            "test-change",
            json!({ "step": step.title, "path": path, "verdict": verdict.verdict, "reason": verdict.reason, "removed": removed, "added": added, "accepted": verdict.accept || overruled }),
        );
        if verdict.accept || overruled {
            seen.replaced(path, &removed);
        }
        if verdict.accept {
            seen.approved.push(format!(
                "{path} (step \"{}\"): {} became {}",
                step.title,
                first_of(&removed),
                first_of(&added)
            ));
            return None;
        }
        if overruled {
            state.unverified.push(format!(
                "expected values in {path} were changed although the check disagreed: {}",
                verdict.reason
            ));
            return None;
        }
        seen.refused += 1;
        seen.stood.push(Refusal {
            path: path.to_string(),
            removed,
            added,
        });
        Some(if verdict.verdict == "old" {
            format!(
                "The specification supports the ORIGINAL expectation, so fix the code, not the test: {}",
                verdict.reason
            )
        } else {
            format!(
                "Neither the old nor your new expectation is supported by the specification: {}",
                verdict.reason
            )
        })
    }

    fn with_wiring(&self, mut step: Step) -> Step {
        for wiring in ["src/lib.rs", "src/main.rs"] {
            if self.wt.dir.join(wiring).exists() && !step.files.iter().any(|f| f == wiring) {
                step.files.push(wiring.to_string());
            }
        }
        step
    }

    fn step_prompt(
        &self,
        plan: &Plan,
        state: &State,
        step: &Step,
        files: &str,
        tests: Option<&(String, String)>,
    ) -> String {
        let done = if state.done.is_empty() {
            "nothing yet".to_string()
        } else {
            state.done.join("; ")
        };
        let mut out = format!(
            "Overall task: {}\nPlan summary: {}\nAlready done: {done}\n\nYour step: {}\n{}\n",
            self.task, plan.summary, step.title, step.instructions
        );
        if !step.behaviors.is_empty() {
            let _ = write!(
                out,
                "\nBehaviours to implement:\n- {}\n",
                step.behaviors.join("\n- ")
            );
        }
        if !step.public_api.is_empty() {
            let _ = write!(
                out,
                "\nPublic API (use exactly these signatures):\n- {}\n",
                step.public_api.join("\n- ")
            );
        }
        let _ = write!(
            out,
            "\nEditable files: {}\nContext (read-only): {}\n",
            step.files.join(", "),
            if step.context_files.is_empty() {
                "none".to_string()
            } else {
                step.context_files.join(", ")
            }
        );
        if let Some((path, code)) = tests {
            // When the coder owns the tests, the test file is one of the editable files and is shown with them (current text).
            if !step.files.iter().any(|f| f == path) {
                let _ = write!(
                    out,
                    "\nAcceptance tests (read-only; your code must make them pass):\n=== {path} ===\n{code}"
                );
            }
        }
        let _ = write!(out, "\nFiles:\n{files}");
        out
    }

    async fn review(&self, step: &Step, diff: &str) -> Result<Review> {
        let schema = review_schema();
        let shown = gate::trim_output(diff, 12_000, 4_000);
        let messages = vec![
            Message::system(REVIEWER_SYSTEM),
            Message::user(format!(
                "Step: {}\nInstructions: {}\n\nDiff:\n{shown}",
                step.title, step.instructions
            )),
        ];
        let reply = self
            .worker
            .chat(&messages, Some(("review", &schema)))
            .await?;
        let Ok(mut verdict) = quench_serde::json::from_str::<Review>(&reply.text) else {
            return Ok(Review {
                ok: true,
                issues: Vec::new(),
            });
        };
        if !verdict.ok {
            verdict.issues = grounded_issues(verdict.issues, diff);
            verdict.ok = verdict.issues.is_empty();
        }
        Ok(verdict)
    }

    /// Try one step to the end. A failed attempt is not reverted: the next one sees the files as they are plus what went
    /// wrong, in a fresh prompt. The step is reverted only when it gives up.
    #[allow(
        clippy::cast_precision_loss,
        clippy::similar_names,
        clippy::too_many_lines
    )]
    async fn step(&self, state: &mut State, idx: usize) -> Result<StepResult> {
        let mut plan = state.plan.clone().expect("a plan exists while steps run");
        let mut step = self.with_wiring(plan.steps[idx].clone());
        state.step_no += 1;
        let step_no = state.step_no;
        self.revert().await?;
        self.log.event(
            "step-start",
            json!({ "no": step_no, "index": idx, "of": plan.steps.len(), "title": step.title }),
        );
        self.stage(
            "step",
            &format!("{}/{}: {}", idx + 1, plan.steps.len(), step.title),
        );

        let mut tests = None;
        if self.cfg.pipeline.tdd {
            self.stage("tests", "the planner writes the acceptance tests");
            // If the planner already wrote this step's tests while the previous step was being coded, use them.
            let prefetched = match state.prefetch.take() {
                Some((plan_id, i, handle)) if plan_id == state.plan_id && i == idx => {
                    handle.await.ok().and_then(std::result::Result::ok)
                }
                Some((_, _, stale)) => {
                    stale.abort();
                    None
                }
                None => None,
            };
            if prefetched.is_some() {
                self.log
                    .event("tests-prefetched", json!({ "step": step.title }));
            }
            tests = self
                .make_tests(&plan, idx, step_no, &state.api, None, prefetched)
                .await?;
            if tests.is_none() {
                self.log.event("tdd-skipped", json!({ "step": step.title }));
            }
        }

        // The next step's tests depend on the plan, not on this step's code: let the planner write them while the worker
        // is busy. They are written into the project only when that step starts, so they cannot break this step's gate.
        if self.cfg.pipeline.tdd
            && self.cfg.pipeline.prefetch_tests
            && tests.is_some()
            && idx + 1 < plan.steps.len()
        {
            let (planner, task, plan_for_next, info) = (
                self.planner.clone(),
                self.task.to_string(),
                plan.clone(),
                self.info.clone(),
            );
            let mut api_so_far = state.api.clone();
            api_so_far.extend(step.public_api.iter().cloned());
            let next = &plan.steps[idx + 1];
            let existing = self.existing_code(&next.files, &next.context_files);
            state.prefetch = Some((
                state.plan_id,
                idx + 1,
                tokio::spawn(async move {
                    tdd::write_tests(
                        &planner,
                        &task,
                        &plan_for_next,
                        idx + 1,
                        tdd::Known {
                            info: &info,
                            earlier_api: &api_so_far,
                            existing: &existing,
                        },
                        None,
                    )
                    .await
                }),
            ));
        }

        // The coder owns the tests: the test file is one of its editable files (fixing a wrong test is part of coding, with
        // `check_test_edit` refusing any weakening) and no dispute with the planner is needed.
        let owned = self.cfg.pipeline.coder_owns_tests && tests.is_some();
        if let (true, Some((path, _))) = (owned, tests.as_ref()) {
            step.files.push(path.clone());
        }
        // A step may change an API that earlier steps' tests call (a real run lost four attempts to a rule that refused every
        // edit of those tests). They are editable too; `check_test_edit` still refuses weakening.
        let earlier_tests: Vec<String> = if owned {
            repo::project_files(&self.wt.dir)
                .await
                .into_iter()
                .filter(|f| tdd::step_number(f).is_some() && !step.files.contains(f))
                .collect()
        } else {
            Vec::new()
        };
        step.files.extend(earlier_tests.iter().cloned());
        // The coder cannot search the project: what the plan did not list it guesses at. A project small enough is
        // shown whole.
        let sources = repo::project_files(&self.wt.dir).await;
        step.context_files.extend(whole_if_small(
            &self.wt.dir,
            &sources,
            &step.files,
            &step.context_files,
            self.cfg.limits.context_bytes / 2,
        ));
        let mut max_attempts = 1 + self.cfg.limits.retries_per_step;
        let mut disputes_left = if tests.is_some() && !owned {
            self.cfg.pipeline.disputes
        } else {
            0
        };
        let mut problem: Option<String> = None;
        let mut why = String::new();
        let mut build_errors = String::new();
        let mut attempt = 0;
        let mut grace_left = 2u32;
        // after two refusals of changed expectations the judge is no longer trusted to block the step
        let mut seen = StepNotes::default();
        if self.cfg.pipeline.tdd && tests.is_none() {
            seen.notes.push(format!(
                "step \"{}\" was built without tests of its own (they stayed malformed)",
                step.title
            ));
        }
        loop {
            if attempt >= max_attempts {
                // A last failure that is only a compile error is cheap to fix (the compiler says how); allow a couple more.
                if grace_left > 0 && why.contains("error[E") && !why.contains("panicked") {
                    max_attempts += grace_left;
                    grace_left = 0;
                    self.log.event(
                        "grace",
                        json!({ "step": step.title, "attempts": max_attempts }),
                    );
                } else {
                    break;
                }
            }
            attempt += 1;
            // earlier tests are shown only when the last failure points into them
            let mut wanted = step.files.clone();
            wanted.retain(|f| !earlier_tests.contains(f) || why.contains(f.as_str()));
            wanted.extend(step.context_files.iter().cloned());
            let mut at_stake = step.files.clone();
            at_stake.extend(step.context_files.iter().cloned());
            // what the model is about to be shown is what its edits will be based on
            self.wt.look(&at_stake)?;
            let files = repo::read_files(&self.wt.dir, &wanted, self.cfg.limits.context_bytes);
            let earlier_before: Vec<(String, String)> = earlier_tests
                .iter()
                .map(|f| {
                    (
                        f.clone(),
                        std::fs::read_to_string(self.wt.dir.join(f)).unwrap_or_default(),
                    )
                })
                .collect();
            let mut prompt = self.step_prompt(&plan, state, &step, &files, tests.as_ref());
            if let Some(problem) = &problem {
                let lessons = self
                    .memory
                    .as_ref()
                    .map(|m| m.recall(problem, 3))
                    .unwrap_or_default();
                let lessons = if lessons.is_empty() {
                    String::new()
                } else {
                    format!(
                        "\nLessons from earlier runs that may apply:\n- {}\n",
                        lessons.join("\n- ")
                    )
                };
                prompt = format!(
                    "An earlier attempt at this step is already in the files shown below, but it is not acceptable yet. \
                     Fix this problem:\n{problem}\n{lessons}\nSend edit blocks that make the step correct; rewriting a whole file \
                     (empty SEARCH) is fine.\n\n{prompt}"
                );
            }
            let convo = vec![
                Message::system(worker_system(
                    step.files.first().map_or("src/lib.rs", String::as_str),
                    tests.is_some(),
                    owned,
                )),
                Message::user(prompt),
            ];
            // Retries sample warmer so they do not repeat a failure; after `escalate_after` the big model steps in.
            let escalated = attempt > self.cfg.limits.escalate_after;
            let model = if escalated {
                &self.planner
            } else {
                &self.worker
            };
            let model = model.with_temperature(0.2f32.mul_add((attempt - 1) as f32, 0.2).min(0.8));
            let model = if escalated && self.cfg.pipeline.think_on_escalation {
                // thinking needs room: at least 8192, more when the configured limit is higher
                let room = model.max_tokens().max(8192);
                model.with_thinking(true, Some(room))
            } else {
                model
            };
            self.stage(
                "work",
                &format!("attempt {attempt}/{max_attempts} by {}", model.name()),
            );
            let reply = model.chat(&convo, None).await?;
            self.log.event(
                "worker",
                json!({ "step": step.title, "attempt": attempt, "model": model.name(), "tokens": reply.completion_tokens, "reply": reply.text }),
            );
            if reply.finish_reason == "length" {
                // Cut off at the output limit: a partial answer must not be applied.
                why = format!(
                    "Your reply was cut off after {} tokens, so none of it was applied. Make the change smaller: edit only the lines that must change instead of rewriting whole files.",
                    reply.completion_tokens
                );
                self.log.event("cut-off", json!({ "step": step.title, "attempt": attempt, "tokens": reply.completion_tokens }));
                problem = Some(why.clone());
                continue;
            }
            // The coder may say a test contradicts the specification instead of bending the code to it.
            if let Some(claim) = test_bug_claim(&reply.text)
                && tests.is_some()
                && !owned
            {
                if disputes_left > 0 {
                    disputes_left -= 1;
                    let failure = format!("{claim}\n{why}");
                    if self
                        .dispute(&mut plan, idx, step_no, state, &mut tests, &failure)
                        .await?
                    {
                        step = self.with_wiring(plan.steps[idx].clone());
                        if let Some(p) = state.plan.as_mut() {
                            p.steps[idx].behaviors.clone_from(&step.behaviors);
                        }
                        max_attempts += 2;
                        problem = Some("The acceptance tests were corrected after the coder reported an error in them; they are shown below.".to_string());
                    } else {
                        problem = Some(format!(
                            "The planner re-checked the tests against the specification and they are correct (you said: {claim}). Fix the implementation, do not special-case."
                        ));
                    }
                } else {
                    problem = Some("The tests are the specification and cannot be disputed again. Fix the implementation.".to_string());
                }
                continue;
            }
            let mut blocks = edits::parse(&reply.text);
            for block in &mut blocks {
                if let Some(fixed) = canonical_path(&block.path, &step.files) {
                    block.path = fixed;
                }
            }
            if blocks.is_empty() {
                why = "Your reply contained no edit blocks. Answer only with edit blocks in the required format.".into();
                problem = Some(why.clone());
                continue;
            }
            let sources_before: Vec<(String, String)> = blocks
                .iter()
                .filter(|b| tests.is_some() && b.path.starts_with("src/"))
                .map(|b| {
                    let text = std::fs::read_to_string(self.wt.dir.join(&b.path));
                    (b.path.clone(), text.unwrap_or_default())
                })
                .collect();
            let targets: Vec<String> = blocks.iter().map(|b| b.path.clone()).collect();
            match self.wt.change(&targets, || {
                edits::apply(&self.wt.dir, &blocks, Some(&step.files))
            })? {
                Err(errors) => {
                    why = format!(
                        "None of your edits were applied:\n- {}",
                        errors.join("\n- ")
                    );
                    self.log.event("edit-error", json!({ "errors": errors }));
                    problem = Some(why.clone());
                    continue;
                }
                Ok(changed) => self.log.event("applied", json!({ "files": changed })),
            }
            for (path, old) in &sources_before {
                let file = self.wt.dir.join(path);
                let now = std::fs::read_to_string(&file).unwrap_or_default();
                if let Some(without) = checks::strip_added_test_modules(old, &now) {
                    self.wt.write(path, &without)?;
                    self.log.event(
                        "tests-stripped",
                        json!({ "step": step.title, "path": path }),
                    );
                }
            }
            // Edits of earlier steps' tests are held to the same rule: update a call, never drop or loosen a test.
            let mut weakened = Vec::new();
            for (path, old) in &earlier_before {
                let now = std::fs::read_to_string(self.wt.dir.join(path)).unwrap_or_default();
                if now != *old {
                    let problems = checks::check_test_edit(old, &now);
                    if !problems.is_empty() {
                        self.wt.write(path, old)?;
                        weakened.push(format!("{path}: {}", problems.join("; ")));
                    } else if let Some(no) = self
                        .refuse_test_change(&step, path, old, &now, &mut seen, state)
                        .await
                    {
                        self.wt.write(path, old)?;
                        weakened.push(format!("{path}: {no}"));
                    } else {
                        // not `tests-edited`, which counts changes of the step's own tests
                        self.log.event(
                            "earlier-tests-edited",
                            json!({ "step": step.title, "path": path }),
                        );
                    }
                }
            }
            if !weakened.is_empty() {
                why = format!(
                    "Your edit of an earlier test file was undone:\n- {}\nAdapt the calls to the new API; do not delete or loosen tests, and keep expected values that are right.",
                    weakened.join("\n- ")
                );
                self.log.event(
                    "tests-edit-refused",
                    json!({ "step": step.title, "problems": weakened }),
                );
                problem = Some(why.clone());
                continue;
            }
            // An edit of the tests may correct a wrong expectation but must not weaken them.
            if owned && let Some((path, old)) = tests.clone() {
                let now = std::fs::read_to_string(self.wt.dir.join(&path)).unwrap_or_default();
                if now != old {
                    let problems = checks::check_test_edit(&old, &now);
                    if problems.is_empty()
                        && let Some(no) = self
                            .refuse_test_change(&step, &path, &old, &now, &mut seen, state)
                            .await
                    {
                        self.wt.write(&path, &old)?;
                        why = format!(
                            "Your change of expected values in {path} was undone (your edits to the other files were kept). {no}"
                        );
                        problem = Some(why.clone());
                        continue;
                    }
                    if problems.is_empty() {
                        self.log
                            .event("tests-edited", json!({ "step": step.title, "path": path }));
                        tests = Some((path, now));
                    } else {
                        self.wt.write(&path, &old)?;
                        why = format!(
                            "Your edit of the test file {path} was undone because it weakens the tests:\n- {}\nCorrect a wrong expected value in place; do not delete or loosen tests. (Your edits to the other files were kept.)",
                            problems.join("\n- ")
                        );
                        self.log.event(
                            "tests-edit-refused",
                            json!({ "step": step.title, "problems": problems }),
                        );
                        problem = Some(why.clone());
                        continue;
                    }
                }
            }
            if self.cfg.pipeline.format {
                let before = self.wt.before_tool();
                gate::format(&self.cfg.gate, &self.wt.dir).await;
                self.wt.after_tool(before, Others::Restore)?;
            }
            self.stage("gate", "build and tests");
            let mut result = gate::run(&self.cfg.gate, &self.wt.dir).await?;
            // A missing `use` is the commonest slip of a model and rustc prints the fix itself: apply it and re-run the gate
            // without spending an attempt (each round can reveal the next, e.g. a trait import once the type resolves).
            for _ in 0..4 {
                if result.ok || !result.output.contains("error[E") {
                    break;
                }
                let before = self.wt.before_tool();
                let fixed = fixup::auto_fix(
                    &self.cfg.gate,
                    &self.wt.dir,
                    self.cfg.pipeline.compiler_suggestions,
                )
                .await?;
                self.wt.after_tool(before, Others::Adopt)?;
                let (kind, added) = match fixed {
                    fixup::Fixed::Nothing => break,
                    fixup::Fixed::Imports(added) => ("auto-imports", added),
                    fixup::Fixed::Suggestions(added) => ("auto-fixes", added),
                };
                self.log
                    .event(kind, json!({ "step": step.title, "added": added }));
                self.stage(
                    "gate",
                    &format!(
                        "applied {} compiler suggestion(s); build and tests again",
                        added.len()
                    ),
                );
                result = gate::run(&self.cfg.gate, &self.wt.dir).await?;
            }
            if owned && let Some((path, _)) = tests.clone() {
                // the fixer may also have touched the test file; keep the pipeline's copy of its text current
                if let Ok(now) = std::fs::read_to_string(self.wt.dir.join(&path)) {
                    tests = Some((path, now));
                }
            }
            self.log.event("gate", json!({ "ok": result.ok, "command": result.failed_command, "output": result.output }));
            if !result.ok {
                if result.output.contains("error") {
                    build_errors.push_str(&result.output);
                    build_errors.push('\n');
                }
                why = format!(
                    "`{}` fails:\n{}",
                    result.failed_command.unwrap_or_default(),
                    result.output
                );
                problem = Some(why.clone());
                // The planner's tests can themselves be wrong. Ask it once the worker is out of ideas (so before the
                // planner model is sent to satisfy a wrong test), and once more if the attempts run out.
                if (attempt == self.cfg.limits.escalate_after || attempt == max_attempts)
                    && disputes_left > 0
                    && tests.is_some()
                    && failure_is_in_the_tests(&result.output)
                {
                    disputes_left -= 1;
                    if self
                        .dispute(&mut plan, idx, step_no, state, &mut tests, &why)
                        .await?
                    {
                        step = self.with_wiring(plan.steps[idx].clone());
                        if let Some(p) = state.plan.as_mut() {
                            p.steps[idx].behaviors.clone_from(&step.behaviors);
                        }
                        max_attempts += 2;
                        problem = Some("The acceptance tests were corrected after a dispute; they are shown below.".to_string());
                    }
                }
                continue;
            }
            let diff = self.wt.diff().await?;
            let found = checks::check_diff(&diff, tests.is_some());
            self.log.event("checks", json!({ "problems": found }));
            if !found.is_empty() {
                why = format!(
                    "The build and tests pass, but the change has problems:\n- {}",
                    found.join("\n- ")
                );
                problem = Some(why.clone());
                continue;
            }
            if self.cfg.pipeline.reviewer == Reviewer::Model {
                let verdict = self.review(&step, &diff).await?;
                self.log.event("review", json!({ "ok": verdict.ok, "issues": verdict.issues.iter().map(|i| json!({"quote": i.quote, "problem": i.problem})).collect::<Vec<_>>() }));
                if !verdict.ok && attempt < max_attempts {
                    why = format!(
                        "The build and tests pass, but the reviewer found:\n- {}",
                        verdict
                            .issues
                            .iter()
                            .map(|i| format!("`{}`: {}", i.quote.trim(), i.problem))
                            .collect::<Vec<_>>()
                            .join("\n- ")
                    );
                    problem = Some(why.clone());
                    continue;
                }
            }
            self.wt.commit(&step.title).await?;
            state.warnings.append(&mut seen.warnings(&step.title));
            state.approved.append(&mut seen.approved);
            self.log.event(
                "step-done",
                json!({ "no": step_no, "title": step.title, "attempts": attempt }),
            );
            state.api.extend(step.public_api.iter().cloned());
            if attempt > 1
                && let Some(problem) = &problem
            {
                self.learn(problem, &diff).await;
            }
            return Ok(StepResult {
                attempts: attempt,
                outcome: Ok(()),
                build_errors: String::new(),
            });
        }
        self.revert().await?;
        self.log.event(
            "step-failed",
            json!({ "no": step_no, "title": step.title, "attempts": attempt, "why": why }),
        );
        Ok(StepResult {
            attempts: attempt,
            outcome: Err(why),
            build_errors,
        })
    }

    /// The edge probe of a finished library, when there is one to make.
    async fn probe_library(&self) -> Result<Probe> {
        if !self.cfg.pipeline.probe_library || !probeable(&self.wt.dir) {
            return Ok(Probe::default());
        }
        self.stage("probe", "calling the library at its edges");
        Box::pin(call_at_edges(
            self.cfg,
            &self.planner,
            self.task,
            self.wt,
            self.log,
            &self.before_src,
        ))
        .await
    }

    /// The tests that mix a finished library's features, when they are asked for and there is a library.
    async fn mixed_tests(&self) -> Result<Mixed> {
        if !self.cfg.pipeline.mixed_tests || !probeable(&self.wt.dir) {
            return Ok(Mixed::default());
        }
        self.stage("mixed", "testing features together");
        Box::pin(check_mixed(
            self.cfg,
            &self.planner,
            self.task,
            self.wt,
            self.log,
            &self.before_src,
        ))
        .await
    }

    /// Build the program and run example invocations derived from the task. `None` for a library or when the build or the
    /// example generation fails (the tests are the check then); `Ok` with a summary, or `Err` with the first mismatch.
    async fn smoke_run(
        &self,
        run_root: &std::path::Path,
        round: u32,
    ) -> Option<std::result::Result<String, String>> {
        let info = ProjectInfo::detect(&self.wt.dir);
        if !info.has_bin {
            return None;
        }
        self.stage("smoke", "building and running the program");
        let (built, _) =
            gate::capture(&self.cfg.gate, &self.wt.dir, &["cargo", "build", "--quiet"])
                .await
                .ok()?;
        if !built {
            return None;
        }
        let cases = finalize::smoke_cases(
            &self.planner,
            self.task,
            &info.name,
            self.reference.is_some(),
        )
        .await
        .ok()
        .filter(|c| !c.is_empty())?;
        let target = self
            .cfg
            .gate
            .target_dir
            .clone()
            .map_or_else(|| self.wt.dir.join("target"), PathBuf::from);
        let binary = target.join("debug").join(&info.name);
        let cwd = run_root.join(format!("smoke{round}"));
        // the whole examples are logged, so that a complaint can be checked afterwards
        self.log.event("smoke-cases", json!({ "cases": cases.len(), "args": cases.iter().map(|c| c.args.clone()).collect::<Vec<_>>(), "examples": cases }));
        let mut written = crate::cli::Written::default();
        let result = self
            .example_runs(&binary, &cwd, &cases, &mut written)
            .await?;
        if result.is_ok() {
            // the examples behave; the edges must at least not crash
            if let Ok(Some(crash)) =
                crate::cli::first_crash(&binary, &cwd, &cases, &self.cfg.gate, &mut written).await
            {
                self.log.event("crash-probe", json!({ "crash": crash }));
                return Some(Err(crash));
            }
        }
        Some(result)
    }

    /// Run the smoke cases and compare them with the real command when there is one, with the task's examples otherwise.
    async fn example_runs(
        &self,
        binary: &std::path::Path,
        cwd: &std::path::Path,
        cases: &[crate::cli::Case],
        written: &mut crate::cli::Written,
    ) -> Option<std::result::Result<String, String>> {
        if let Some(reference) = &self.reference {
            // The real command outranks the model's idea of the expected output.
            let name = reference
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            return Some(
                match oracle::differences(reference, binary, cwd, cases, &self.cfg.gate).await {
                    Ok(found) if found.is_empty() => Ok(format!(
                        "all {} example runs matched the real `{name}`",
                        oracle::safe_cases(cases).len()
                    )),
                    Ok(found) => {
                        self.log
                            .event("parity", json!({ "command": name, "differences": found }));
                        Err(format!(
                            "the output differs from the real `{name}` (the specification):\n- {}",
                            found.join("\n- ")
                        ))
                    }
                    Err(_) => return None,
                },
            );
        }
        Some(
            match crate::cli::run_cases_noting(binary, cwd, cases, &self.cfg.gate, written).await {
                Ok(None) => Ok(format!("all {} example runs matched the task", cases.len())),
                Ok(Some(why)) => Err(why),
                Err(e) => Err(format!("could not run the program: {e:#}")),
            },
        )
    }

    /// Run the steps of the current plan, replanning when one cannot be made to pass.
    async fn drain(&self, state: &mut State) -> Result<()> {
        let mut idx = 0;
        while idx < state.plan.as_ref().map_or(0, |p| p.steps.len()) {
            let step = state.plan.as_ref().expect("plan").steps[idx].clone();
            let result = self.step(state, idx).await?;
            match result.outcome {
                Ok(()) => {
                    state.reports.push(StepReport {
                        title: step.title.clone(),
                        attempts: result.attempts,
                        ok: true,
                        note: String::new(),
                    });
                    state.done.push(step.title);
                    idx += 1;
                    // Progress earns another chance: the replan budget is per stretch of failures, not per run.
                    state.replans_left = self.cfg.limits.replans;
                }
                Err(why) => {
                    if let Some((_, _, handle)) = state.prefetch.take() {
                        handle.abort();
                    }
                    state.reports.push(StepReport {
                        title: step.title.clone(),
                        attempts: result.attempts,
                        ok: false,
                        note: why.clone(),
                    });
                    // A merge costs no replan: it only ever adds files to the failed step (what its errors name and it did
                    // not have yet), so it ends by itself, and more than one may be needed (the errors of one file show
                    // only once the other compiles).
                    match self
                        .merge_failed_step(state, idx, &step.title, &result.build_errors)
                        .await
                    {
                        Some(true) => {
                            idx = 0;
                            continue;
                        }
                        Some(false) => {
                            state.ok = false;
                            state.reports.push(declined());
                            return Ok(());
                        }
                        None => {}
                    }
                    if state.replans_left == 0 || state.replans_total >= self.cfg.limits.max_replans
                    {
                        state.ok = false;
                        return Ok(());
                    }
                    state.replans_left -= 1;
                    state.replans_total += 1;
                    let progress = format!(
                        "Done: {}\nThe step \"{}\" ({}) could not be made to pass, so ALL of its changes were reverted: its code is NOT in the repository. \
                         Plan it again from scratch, in smaller steps or with clearer instructions; never plan a step that \"fixes\" code that is not there. \
                         What went wrong on the last attempt (to avoid):\n{why}",
                        if state.done.is_empty() {
                            "nothing".to_string()
                        } else {
                            state.done.join("; ")
                        },
                        step.title,
                        step.instructions
                    );
                    self.stage("replan", &format!("after: {}", step.title));
                    match self.replan(&progress).await {
                        Ok(revised) => {
                            self.log.event("replan", quench_serde::to_value(&revised));
                            if !self.approve(&revised).await {
                                state.ok = false;
                                state.reports.push(declined());
                                return Ok(());
                            }
                            state.plan = Some(revised);
                            state.plan_id += 1;
                            idx = 0;
                        }
                        Err(e) => {
                            self.log
                                .event("replan-failed", json!({ "error": format!("{e:#}") }));
                            state.ok = false;
                            return Ok(());
                        }
                    }
                }
            }
        }
        if let Some((_, _, handle)) = state.prefetch.take() {
            handle.abort();
        }
        state.ok = true;
        Ok(())
    }

    /// A step that failed on the build of a file it may not edit, a file that a later step owns, cannot pass however often
    /// it is tried, and the planner cuts the change the same way again: the steps are merged, without asking it
    /// ([`plan::merge_for_compile`]). `None`: nothing to merge; `Some(true)`: the merged plan is the plan now;
    /// `Some(false)`: it was declined.
    async fn merge_failed_step(
        &self,
        state: &mut State,
        idx: usize,
        title: &str,
        why: &str,
    ) -> Option<bool> {
        let output = plan::project_relative(why, &self.wt.dir);
        let merged = plan::merge_for_compile(state.plan.as_ref()?, idx, &output)?;
        self.stage(
            "replan",
            &format!("merging the steps that cannot compile apart: {title}"),
        );
        self.log.event("replan", quench_serde::to_value(&merged));
        self.log.event(
            "replan-merged",
            json!({ "after": title, "into": merged.steps[0].title }),
        );
        if !self.approve(&merged).await {
            return Some(false);
        }
        state.plan = Some(merged);
        state.plan_id += 1;
        Some(true)
    }

    async fn replan(&self, progress: &str) -> Result<Plan> {
        let context = self.context().await?;
        let notes = self
            .memory
            .as_ref()
            .map(|m| m.recall(&format!("{} {progress}", self.task), 5))
            .unwrap_or_default();
        Ok(plan::make_plan(
            &self.planner,
            plan::PlanInput {
                task: self.task,
                repo_context: &context,
                progress: Some(progress),
                notes: &notes,
                requirements: &self.requirements,
                revise: None,
            },
            &self.cfg.limits,
        )
        .await?
        .0)
    }

    /// A step needed retries: keep a one-sentence lesson from the failure and the change that fixed it.
    async fn learn(&self, failure: &str, fix: &str) {
        let Some(memory) = &self.memory else { return };
        let system = "Write ONE general lesson (at most 30 words) that a Rust programmer should remember, drawn from a \
compiler or test failure and the change that fixed it. Name the specific API, pattern or rule involved. Do not mention \
project-specific names. Answer with the sentence only.";
        let user = format!(
            "Failure:\n{}\n\nChange that fixed it:\n{}",
            gate::trim_output(failure, 700, 300),
            gate::trim_output(fix, 900, 300)
        );
        let Ok(reply) = self
            .worker
            .with_temperature(0.2)
            .chat(&[Message::system(system), Message::user(user)], None)
            .await
        else {
            return;
        };
        let lesson: String = reply
            .text
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim()
            .chars()
            .take(260)
            .collect();
        if lesson.len() >= 20
            && matches!(
                memory.learn(&lesson, memory::error_codes(failure)),
                Ok(true)
            )
        {
            self.log.event("lesson", json!({ "text": lesson }));
        }
    }
}

#[allow(clippy::too_many_lines)]
pub async fn run(cfg: &Config, mut opts: Options) -> Result<Report> {
    let cancel = opts.cancel.take();
    let started = std::time::Instant::now();
    let planner = Client::new(cfg.models.planner.clone())?;
    let worker = Client::new(cfg.models.worker.clone())?;
    let judge = Client::new(
        cfg.models
            .judge
            .clone()
            .unwrap_or_else(|| cfg.models.planner.clone()),
    )?;
    let run_root = new_dir(&opts.run_dir.join("runs"))?;
    let id = run_root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .context("the run directory has no name")?;
    let log_path = run_root.join("log.jsonl");
    let log = Log::new(log_path.clone(), opts.events.clone());
    // so that a run directory inside the project is never read or reverted as part of it
    let _ = std::fs::write(opts.run_dir.join(repo::RUN_DIR_MARKER), "");
    let wt = match &opts.source {
        Source::Git(repo) => Worktree::create(repo, &opts.run_dir.join("worktrees"), &id).await?,
        Source::Plain(dir) => Worktree::plain(dir)?,
    };
    log.event(
        "start",
        json!({ "task": opts.task, "dir": wt.dir, "branch": wt.branch }),
    );
    let info = ProjectInfo::detect(&wt.dir);
    // What an existing project already has stays as it was: a README someone else wrote is not replaced, a code base
    // that is not rustfmt-clean is not reformatted, and tests that fail before any change are said so up front.
    let readme_before = std::fs::read(wt.dir.join("README.md")).ok();
    let readme_ours = std::fs::read_to_string(wt.dir.join("README.md"))
        .map_or(true, |t| t.contains(finalize::README_MARKER));
    let mut own = cfg.clone();
    if own.pipeline.format {
        own.pipeline.format = gate::capture(&cfg.gate, &wt.dir, &["cargo", "fmt", "--check"])
            .await
            .is_ok_and(|(clean, _)| clean);
        if !own.pipeline.format {
            log.event("format-off", json!({}));
            crate::log::progress(
                "[start] the code is not formatted with `cargo fmt`, so nothing will be reformatted",
            );
        }
    }
    let cfg = &own;
    let mut failing_before = None;
    if let Ok((false, output)) =
        gate::capture(&cfg.gate, &wt.dir, &["cargo", "test", "--quiet"]).await
    {
        let confined = crate::sandbox::active(&cfg.gate).unwrap_or(false);
        failing_before = Some(format!(
            "the project's build or tests already failed before any change{}",
            if confined {
                " (they ran in the sandbox: no network, and no files outside the project; `[gate] sandbox_read` or `sandbox = \"off\"` if they need those)"
            } else {
                ""
            }
        ));
        log.event(
            "baseline-failing",
            json!({ "output": gate::trim_output(&output, 1200, 600) }),
        );
        crate::log::progress(&format!(
            "[start] {}",
            failing_before.as_deref().unwrap_or_default()
        ));
    }
    let memory = opts
        .memory_dir
        .as_ref()
        .filter(|_| cfg.pipeline.memory)
        .map(|dir| Memory::open(dir, &info.name));
    // A task that asks for an equivalent of a real command gets that command's own help text as its specification, and the
    // finished program is compared with the command at the end.
    let reference = if cfg.pipeline.reference {
        oracle::detect(&opts.task).and_then(|n| oracle::resolve(&n).map(|p| (n, p)))
    } else {
        None
    };
    let mut help_text = String::new();
    let task_text = match &reference {
        Some((name, path)) => {
            let help = oracle::help_text(path).await;
            help_text.clone_from(&help);
            log.event("reference", json!({ "command": name, "path": path }));
            format!(
                "{}\n\nThe real `{name}` on this machine is the specification. Its own `{name} --help` says:\n{help}\nAnything the task leaves open behaves exactly as the real `{name}` does. Do not add requirements, limits or error cases that neither the task nor this help text state.",
                opts.task
            )
        }
        None => opts.task.clone(),
    };
    let requirements = if cfg.pipeline.requirements {
        finalize::requirements(&planner, &task_text)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    // The model's own claims about a flag can be wrong; the real command's help text outranks them.
    let requirements = if reference.is_some() {
        let wrong = finalize::contradicting(&planner, &requirements, &help_text)
            .await
            .unwrap_or_default();
        if !wrong.is_empty() {
            log.event(
                "requirements-contradicting",
                json!({ "dropped": wrong.iter().map(|n| requirements[n - 1].clone()).collect::<Vec<_>>() }),
            );
        }
        requirements
            .iter()
            .enumerate()
            .filter(|(i, _)| !wrong.contains(&(i + 1)))
            .map(|(_, r)| r.clone())
            .collect()
    } else {
        requirements
    };
    log.event("requirements", json!({ "requirements": requirements }));
    // a scaffold's few stub lines are not "existing code"
    let mut initial_files = repo::project_files(&wt.dir).await;
    let before_src = read_sources(&wt.dir, &initial_files);
    initial_files
        .retain(|f| std::fs::read_to_string(wt.dir.join(f)).is_ok_and(|t| t.lines().count() > 6));
    let pipeline = Pipeline {
        cfg,
        planner,
        worker,
        judge,
        wt: &wt,
        log: &log,
        run_root: &run_root,
        task: &task_text,
        reference: reference.map(|(_, p)| p),
        originals: read_sources(&wt.dir, &initial_files),
        before_src,
        initial_files,
        info,
        memory,
        requirements,
        approve: opts.approve.clone(),
    };

    let mut state = State {
        replans_left: cfg.limits.replans,
        // a follow-up run continues the numbering, so it never overwrites an earlier run's tests
        step_no: repo::walk_files(&wt.dir)
            .iter()
            .filter_map(|f| tdd::step_number(f))
            .max()
            .unwrap_or(0),
        warnings: failing_before.into_iter().collect(),
        ..State::default()
    };
    let mut gaps: Vec<String> = Vec::new();
    let mut passed = 0;
    let mut readme = false;
    // Ctrl-C ends the run cleanly: the step in progress is reverted and the report is still written.
    let stopped = tokio::select! {
        outcome = async {
        pipeline.stage("plan", "the planner splits the task into steps");
        let context = pipeline.context().await?;
        let notes = pipeline
            .memory
            .as_ref()
            .map(|m| m.recall(&task_text, 5))
            .unwrap_or_default();
        if !notes.is_empty() {
            log.event("recalled", json!({ "notes": notes }));
        }
        let (mut first, _) = plan::make_plan(&pipeline.planner, plan::PlanInput { task: &task_text, repo_context: &context, progress: None, notes: &notes, requirements: &pipeline.requirements, revise: None }, &cfg.limits)
        .await?;
        // A plan that leaves requirements without a step builds a half-product, and the gap only shows at the end (one real
        // run spent its first seven minutes on 2 steps for 22 requirements). Check before any code is written.
        // One step for a task with many requirements is a step too big for the small model (a real run spent four planner
        // attempts on it, then replanned): ask for a split before any code is written.
        if cfg.pipeline.plan_coverage
            && first.steps.len() < 2
            && pipeline.requirements.len() >= 12
        {
            let problem = format!(
                "the plan has a single step for {} requirements; split it into 2-4 steps that each deliver one part (for example: parsing the input or arguments, the core logic, the output and error handling, the wiring in main), each small.",
                pipeline.requirements.len()
            );
            if let Ok((revised, _)) = plan::make_plan(&pipeline.planner, plan::PlanInput { task: &task_text, repo_context: &context, progress: None, notes: &notes, requirements: &pipeline.requirements, revise: Some((&first, &problem)) }, &cfg.limits).await
                && revised.steps.len() > 1
            {
                log.event("plan-revised", quench_serde::to_value(&revised));
                first = revised;
            }
        }
        if cfg.pipeline.plan_coverage && !pipeline.requirements.is_empty() {
            pipeline.stage("plan", "checking that the plan covers every requirement");
            let missing = plan::uncovered(&pipeline.planner, &pipeline.requirements, &first)
                .await
                .unwrap_or_default();
            log.event("plan-coverage", json!({ "uncovered": missing.iter().map(|n| pipeline.requirements[n - 1].clone()).collect::<Vec<_>>() }));
            if !missing.is_empty() {
                let list = missing.iter().map(|n| format!("- {}", pipeline.requirements[n - 1])).collect::<Vec<_>>().join("\n");
                let problem = format!("these requirements have no step that builds or tests them:\n{list}\nAdd the steps they need (input and output handling, wiring the program's main, error cases, formats) and keep every step small.");
                if let Ok((revised, _)) = plan::make_plan(&pipeline.planner, plan::PlanInput { task: &task_text, repo_context: &context, progress: None, notes: &notes, requirements: &pipeline.requirements, revise: Some((&first, &problem)) }, &cfg.limits)
                .await
                {
                    log.event("plan-revised", quench_serde::to_value(&revised));
                    first = revised;
                }
            }
        }
        // A change to existing code that the plan cuts by file cannot pass its first step (the other files stop compiling):
        // the planner names the steps that belong together and they become one, which is not cut again for its size.
        if cfg.pipeline.plan_coupling && !pipeline.originals.is_empty() && first.steps.len() >= 2 {
            pipeline.stage("plan", "checking that every step leaves the crate compiling");
            let groups = plan::coupled(&pipeline.planner, &first).await.unwrap_or_default();
            let merged = plan::merge_coupled(&first, &groups);
            log.event("plan-coupled", json!({ "groups": groups, "steps_before": first.steps.len(), "steps_after": merged.steps.len() }));
            first = merged;
        }
        log.event("plan", quench_serde::to_value(&first));

        if pipeline.approve(&first).await {
            pipeline.characterize(&mut state, &first).await?;
            state.plan = Some(first);
            pipeline.drain(&mut state).await?;
        } else {
            state.ok = false;
            state.reports.push(declined());
        }

        // Final review: does the finished product cover the task? It may add steps, a bounded number of times.
        let mut rounds = 0;
        while state.ok {
            let files = repo::project_files(&wt.dir).await;
            let manifest = std::fs::read_to_string(wt.dir.join("Cargo.toml")).unwrap_or_default();
            let outline = format!(
                "Cargo.toml:\n{}\n{}",
                manifest.trim(),
                repo::review_outline(&wt.dir, &files, 12_000)
            );
            let (_, test_output) =
                gate::capture(&cfg.gate, &wt.dir, &["cargo", "test", "--quiet"]).await?;
            passed = gate::count_passed(&test_output);
            if !cfg.pipeline.final_review {
                break;
            }
            pipeline.stage(
                "final-review",
                "the planner checks the product against the task",
            );
            let tests = repo::test_names(&wt.dir, &files);
            let smoke = pipeline.smoke_run(&run_root, rounds).await;
            let smoke_text = smoke
                .as_ref()
                .map(|r| r.as_ref().map_or_else(std::string::String::as_str, |ok| ok.as_str()));
            let mut verdict = if pipeline.requirements.is_empty() {
                finalize::review(&pipeline.planner, &task_text, &outline, &tests, passed, smoke_text)
                    .await?
            } else {
                finalize::review_checklist(
                    &pipeline.planner,
                    &task_text,
                    &pipeline.requirements,
                    &outline,
                    &tests,
                    &repo::review_tests(&wt.dir, &files, 24_000),
                    smoke_text,
                )
                .await?
            };
            if let Some(Err(failure)) = &smoke {
                // A real run that contradicts the task outranks the reviewer's opinion.
                verdict.complete = false;
                verdict.gaps.insert(
                    0,
                    format!("running the built program does not behave as the task says: {failure}"),
                );
            }
            log.event("final-review", json!({ "complete": verdict.complete, "gaps": verdict.gaps, "answers": verdict.answers, "smoke": smoke.as_ref().map(|r| match r { Ok(s) | Err(s) => s.clone() }) }));
            if verdict.complete || verdict.gaps.is_empty() {
                gaps.clear();
                break;
            }
            gaps.clone_from(&verdict.gaps);
            if rounds >= cfg.pipeline.finish_rounds {
                break;
            }
            rounds += 1;
            let progress = format!(
                "Done: {}\nThe project builds and its tests pass, but the final review found requirements of the task that are not met yet:\n- {}",
                state.done.join("; "),
                verdict.gaps.join("\n- ")
            );
            pipeline.stage("replan", "closing the gaps found by the final review");
            let extra = match pipeline.replan(&progress).await {
                Ok(extra) => extra,
                Err(e) => {
                    // The product so far stands, its gaps reported; the log keeps why there was no plan for them.
                    let error = format!("{e:#}");
                    crate::log::progress(&format!("[replan] no plan for the gaps: {error}"));
                    log.event(
                        "replan-failed",
                        json!({ "after": "final-review", "error": error }),
                    );
                    break;
                }
            };
            log.event("replan", quench_serde::to_value(&extra));
            if !pipeline.approve(&extra).await {
                // The product so far stands; the follow-up plan was declined.
                state.reports.push(declined());
                break;
            }
            state.plan = Some(extra);
        state.plan_id += 1;
            let before = state.reports.len();
            pipeline.drain(&mut state).await?;
            if !state.ok {
                // The extra steps failed; the earlier, passing product stands.
                state.ok = true;
                log.event(
                    "finish-failed",
                    json!({ "steps": state.reports.len() - before }),
                );
                break;
            }
        }

        if state.ok {
            let probe = Box::pin(pipeline.probe_library()).await?;
            for found in probe.found {
                state.warnings.push(format!("at the edges the library {found}"));
            }
            state.older_crashes = probe.older;
            state.unchecked.extend(probe.unchecked);
            let mixed = Box::pin(pipeline.mixed_tests()).await?;
            state.mixed = mixed.failed;
            state.unchecked.extend(mixed.unchecked);
        }

        if state.ok && cfg.pipeline.readme && !readme_ours {
            log.event("readme-kept", json!({}));
            crate::log::progress("[readme] README.md was not written by artificer: left as it is");
        }
        if state.ok && cfg.pipeline.readme && readme_ours {
            pipeline.stage("readme", "writing README.md");
            let files = repo::project_files(&wt.dir).await;
            let outline = repo::outline(&wt.dir, &files, 12_000);
            let info = ProjectInfo::detect(&wt.dir);
            if let Ok(Some(text)) = finalize::readme(
                &pipeline.worker,
                &opts.task,
                &info.name,
                info.has_bin,
                &outline,
            )
            .await
            {
                if std::fs::read(wt.dir.join("README.md")).ok() == readme_before {
                    wt.write("README.md", &text)?;
                    wt.commit("README").await?;
                    readme = true;
                } else {
                    // someone wrote one while the run was going
                    log.event("readme-kept", json!({}));
                }
            }
        }

        Ok::<(), quench_core::error::Error>(())
        } => match outcome {
            Ok(()) => Stop::Finished,
            Err(e) if e.downcast_ref::<Foreign>().is_some() => {
                Stop::Changed(e.downcast_ref::<Foreign>().map(|f| f.0.clone()).unwrap_or_default())
            }
            // an error ends the run without a report: the log is where the reason can still be read afterwards
            Err(e) => {
                log.event("error", json!({ "error": e.chain().join(": ") }));
                return Err(e);
            }
        },
        _ = tokio::signal::ctrl_c() => Stop::Interrupted,
        () = async {
            match cancel {
                Some(rx) => { let _ = rx.await; }
                None => std::future::pending::<()>().await,
            }
        } => Stop::Interrupted,
        () = async {
            // a time budget for the whole run (0 = none)
            match cfg.limits.max_run_secs {
                0 => std::future::pending::<()>().await,
                // a third on top is the reserve for closing the final review's gaps, so a slow build does not cost the last fix
                n => tokio::time::sleep(Duration::from_secs(n + n / 3)).await,
            }
        } => Stop::TimeBudget,
    };
    if stopped != Stop::Finished {
        let kept = wt.reset().await?;
        keep(&run_root, &kept)?;
        state.ok = false;
        let mut changed: Vec<String> = kept.iter().map(|k| k.path.clone()).collect();
        let (title, mut note, kind) = match stopped {
            Stop::TimeBudget => (
                "(time budget)",
                format!(
                    "the run reached its time budget of {} s; the step in progress was reverted, the finished steps stay",
                    cfg.limits.max_run_secs
                ),
                "time-budget",
            ),
            Stop::Changed(files) => {
                changed.extend(files);
                (
                    "(files changed)",
                    "the run stopped because files it was working on were changed by someone else; the rest of the step in progress was reverted, the finished steps stay"
                        .to_string(),
                    "files-changed",
                )
            }
            _ => (
                "(interrupted)",
                "the run was interrupted; the step in progress was reverted".to_string(),
                "interrupted",
            ),
        };
        changed.sort();
        changed.dedup();
        if !changed.is_empty() {
            let _ = write!(note, ". Left as they are: {}", changed.join(", "));
            if run_root.join("kept").exists() {
                let _ = write!(
                    note,
                    " (what they held before that step is under {})",
                    run_root.join("kept").display()
                );
            }
        }
        state.reports.push(StepReport {
            title: title.into(),
            attempts: 0,
            ok: false,
            note,
        });
        log.event(kind, json!({ "left": changed }));
        // the finished steps stay, and so do their tests: count them, or the report says nothing passes
        if state.reports.iter().any(|r| r.ok)
            && let Ok((true, output)) =
                gate::capture(&cfg.gate, &wt.dir, &["cargo", "test", "--quiet"]).await
        {
            passed = gate::count_passed(&output);
        }
    }

    let report_file = run_root.join("REPORT.md");
    gaps.append(&mut state.unverified);
    let mut warnings = std::mem::take(&mut state.warnings);
    warnings.extend(crate::sandbox::missing(&cfg.gate));
    let mut seen = std::collections::BTreeSet::new();
    warnings.retain(|w| seen.insert(w.clone()));
    let mut approved = std::mem::take(&mut state.approved);
    approved.retain(|change| seen.insert(change.clone()));
    let report = Report {
        id,
        branch: wt.branch.clone(),
        worktree: wt.dir.clone(),
        log: log_path,
        ok: state.ok,
        steps: state.reports,
        tests_passed: passed,
        gaps,
        warnings,
        approved,
        unchecked: std::mem::take(&mut state.unchecked),
        older_crashes: std::mem::take(&mut state.older_crashes),
        mixed: std::mem::take(&mut state.mixed),
        readme,
        report_file: report_file.clone(),
        seconds: started.elapsed().as_secs(),
        stats: crate::eval::LogStats::default(),
    };
    // The counts come from the log, which `end` completes below; write it first so the report is not one event short.
    log.event(
        "end",
        json!({ "ok": report.ok, "tests": passed, "gaps": report.gaps, "warnings": report.warnings, "approved": report.approved, "older_crashes": report.older_crashes, "mixed": report.mixed }),
    );
    let mut report = report;
    report.stats = std::fs::read_to_string(&report.log)
        .map(|t| crate::eval::log_stats(&t))
        .unwrap_or_default();
    std::fs::write(&report_file, markdown(&opts.task, &report))?;
    Ok(report)
}

impl Report {
    /// Whether something in the report asks for a person's look before the result is relied on.
    #[must_use]
    pub const fn has_to_check(&self) -> bool {
        !self.warnings.is_empty() || !self.mixed.is_empty()
    }

    /// The result in a few words. `done` is only said when nothing is open and nothing weakens it.
    #[must_use]
    pub fn verdict(&self) -> String {
        let open = self.gaps.len();
        match (self.ok, open, self.has_to_check()) {
            (false, ..) => "FAILED".to_string(),
            (true, 0, false) => "done".to_string(),
            (true, 0, true) => "done, check these".to_string(),
            (true, n, _) => format!(
                "finished with {n} open issue{}",
                if n == 1 { "" } else { "s" }
            ),
        }
    }
}

/// The run report: what was asked, what was built, what is still open.
#[must_use]
pub fn markdown(task: &str, report: &Report) -> String {
    let mut out = format!("# Run {}\n\n**Task:** {task}\n\n", report.id);
    let _ = write!(
        out,
        "**Result:** {} · {} tests passing · branch `{}` · {}\n\n",
        report.verdict(),
        report.tests_passed,
        report.branch,
        if report.readme {
            "README written"
        } else {
            "no README"
        }
    );
    let _ = write!(
        out,
        "**Effort:** {}m{:02}s · worker model: {} attempts, {} tokens · planner model as coder: {} attempts, {} tokens · replans: {}\n\n",
        report.seconds / 60,
        report.seconds % 60,
        report.stats.worker_attempts,
        report.stats.worker_tokens,
        report.stats.planner_attempts,
        report.stats.planner_tokens,
        report.stats.replans
    );
    out.push_str("| Step | Result | Attempts |\n|---|---|---|\n");
    for s in &report.steps {
        let _ = writeln!(
            out,
            "| {} | {} | {} |",
            s.title,
            if s.ok { "ok" } else { "failed" },
            s.attempts
        );
    }
    if !report.gaps.is_empty() {
        let _ = write!(
            out,
            "\n**Open gaps from the final review:**\n- {}\n",
            report.gaps.join("\n- ")
        );
    }
    if !report.warnings.is_empty() {
        let _ = write!(
            out,
            "\n**Check these before relying on the result:**\n- {}\n",
            report.warnings.join("\n- ")
        );
    }
    if !report.approved.is_empty() {
        let _ = write!(
            out,
            "\n**Test expectations changed during the run** (each approved by the judge):\n- {}\n",
            report.approved.join("\n- ")
        );
    }
    if !report.mixed.is_empty() {
        let _ = write!(
            out,
            "\n**Tests of features together that fail** (a second look agreed with each; check them):\n- {}\n",
            report.mixed.join("\n- ")
        );
    }
    if !report.older_crashes.is_empty() {
        let _ = write!(
            out,
            "\n**Crashes at the edges in code this run did not change:**\n- {}\n",
            report.older_crashes.join("\n- ")
        );
    }
    if !report.unchecked.is_empty() {
        let _ = write!(
            out,
            "\n**Not checked:**\n- {}\n",
            report.unchecked.join("\n- ")
        );
    }
    for s in report.steps.iter().filter(|s| !s.ok) {
        let _ = write!(
            out,
            "\n**Failure in “{}”:**\n```\n{}\n```\n",
            s.title,
            gate::trim_output(&s.note, 1200, 600)
        );
    }
    let _ = write!(
        out,
        "\nWorktree: `{}`\nLog: `{}`\n",
        report.worktree.display(),
        report.log.display()
    );
    out
}
