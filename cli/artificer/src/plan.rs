//! The planner: turns a task into a short list of small, independently checkable steps.

use crate::config::Limits;
use crate::edits::safe_path;
use crate::llm::{Client, Message};
use quench_core::bail;
use quench_core::error::{Context, Result};
use quench_serde::{Deserialize, Serialize};
use quench_serde::{Value, json};
use std::fmt::Write as _;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Step {
    pub title: String,
    /// Files this step edits or creates. The worker may touch nothing else.
    pub files: Vec<String>,
    /// Files shown read-only for context.
    pub context_files: Vec<String>,
    pub instructions: String,
    /// Concrete behaviours with example inputs and outputs; the acceptance tests are written from these.
    #[serde(default)]
    pub behaviors: Vec<String>,
    /// Signatures of the public items this step adds (`pub fn word_freq(text: &str) -> Vec<(String, usize)>`).
    #[serde(default)]
    pub public_api: Vec<String>,
    /// Roughly how many lines of non-test code the step adds.
    #[serde(default)]
    pub size_estimate: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub summary: String,
    pub steps: Vec<Step>,
    /// Titles of steps about tests that were folded into a neighbour, when the planner would not drop them itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folded: Vec<String>,
}

fn string_list(max_items: u32, max_len: u32) -> Value {
    json!({ "type": "array", "maxItems": max_items, "items": { "type": "string", "maxLength": max_len } })
}

/// The JSON schema the planner's reply is constrained to.
///
/// The bounds keep a degenerate reply from running to the output
/// limit: steps, file lists, behaviours and API lines are all capped in count and length.
#[must_use]
pub fn schema(limits: &Limits) -> Value {
    json!({
        "type": "object",
        "properties": {
            "summary": { "type": "string", "maxLength": 600 },
            "steps": {
                "type": "array",
                "maxItems": limits.max_steps,
                "items": {
                    "type": "object",
                    "properties": {
                        "title": { "type": "string", "maxLength": 90 },
                        "files": string_list(6, 80),
                        "context_files": string_list(6, 80),
                        "instructions": { "type": "string", "maxLength": 900 },
                        "behaviors": string_list(10, 260),
                        "public_api": string_list(10, 200),
                        "size_estimate": { "type": "integer", "minimum": 1, "maximum": 100_000 }
                    },
                    "required": ["title", "files", "context_files", "instructions", "behaviors", "public_api", "size_estimate"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["summary", "steps"],
        "additionalProperties": false
    })
}

const SYSTEM: &str = "You are the planner of a coding agent that builds Rust projects. A small, fast model implements \
each step you write; it sees only the files you list for that step and cannot run commands. Acceptance tests for \
each step are written from your step description before the code exists, then the project's build and tests run \
automatically, so each step must leave the project compiling and its tests passing.\n\n\
Rules:\n\
- Use the fewest steps that are each small: at most about {max_lines} new lines of code per step. A step delivers real, \
working, testable behaviour. Never plan a step that only adds stubs, placeholders or empty modules, and never one \
whose only content is tests for another step's code.\n\
- Structure binaries as a library plus a thin `src/main.rs`: logic and types live in `src/lib.rs` and its modules \
(so tests can reach them); `main.rs` only reads arguments and calls the library. Put `mod x;` declarations and \
re-exports in `src/lib.rs`.\n\
- `files` must list EVERY non-test file the step edits or creates, including new module files and the file that \
declares them. The worker is not allowed to touch anything else (tests are managed separately; never list files \
under `tests/`). `context_files` are existing files it only reads.\n\
- `instructions` say WHAT the step must achieve and any design constraints. Do not dictate implementation details \
such as which standard-library calls to use, and do not write code.\n\
- `behaviors` are concrete, checkable facts with example inputs and the exact expected outputs (including error \
cases). Include only behaviour the task statement specifies or that follows from it directly; never invent behaviour for \
inputs the task does not mention. Check every example against the task's rules, applied literally, before you write it: \
the tests are derived from your examples, so a wrong example breaks the step.\n\
- `public_api` lists the exact Rust signatures of every public function, type and method the step adds, with their \
module path; later steps and the tests rely on them being exactly as written.\n\
- `size_estimate` is your estimate of the lines of non-test code the step adds.\n\
- Tests are written separately from your `behaviors`, and the worker is told not to write any: never mention writing \
tests in a step's title or `instructions`.\n\
- Order steps so that every step builds on finished ones. The step that completes the library's behaviour also edits \
`src/main.rs` to wire it in: never plan a separate step whose only change is a short `main.rs`.\n\
- A change to a type, a field or a signature goes in the SAME step as every file that uses it: a step may list several \
files, and a step that breaks the build of a file it does not list can never pass. Never plan one step for the new type \
and a later step for its callers.\n\
- Never plan steps that change files outside the repository or need network access.";

#[must_use]
pub fn system_prompt(limits: &Limits) -> String {
    SYSTEM.replace("{max_lines}", &limits.max_step_lines.to_string())
}

pub fn validate(plan: &Plan, limits: &Limits) -> Result<()> {
    if plan.steps.is_empty() {
        bail!("the plan has no steps");
    }
    if plan.steps.len() > limits.max_steps {
        bail!(
            "the plan has {} steps, more than the limit of {}",
            plan.steps.len(),
            limits.max_steps
        );
    }
    for (i, step) in plan.steps.iter().enumerate() {
        // A planner that loops writes the same step again and again (one real plan had it four times).
        if let Some(j) = plan.steps[..i]
            .iter()
            .position(|earlier| repeats(step, earlier))
        {
            bail!(
                "step {} ({}) repeats step {}; every step must add something new, so merge them or drop the repeat",
                i + 1,
                step.title,
                j + 1
            );
        }
        if step.files.is_empty() {
            bail!("step {} ({}) lists no files to edit", i + 1, step.title);
        }
        for path in step.files.iter().chain(&step.context_files) {
            safe_path(path).map_err(|e| quench_core::err!("step {}: {e}", i + 1))?;
        }
        if let Some(path) = step.files.iter().find(|p| p.starts_with("tests/")) {
            bail!(
                "step {} lists `{path}`; tests are written separately, so list only source files",
                i + 1
            );
        }
        if about_tests(&step.title) {
            bail!(
                "step {} ({}) is about tests; tests are written separately from each step's behaviors, so plan only the code",
                i + 1,
                step.title
            );
        }
    }
    Ok(())
}

/// Whether a step title names testing as its work: the word, not the letters ("latest", "attestation").
#[must_use]
pub fn about_tests(title: &str) -> bool {
    title
        .to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|word| matches!(word, "test" | "tests" | "testing"))
}

/// A plan whose only fault is a step about tests, with each such step folded into the one before it (a first step into
/// the one after): what it says the code must do is kept.
///
/// `None` when there is no such step or none to take it, or when
/// the plan is not acceptable even so.
#[must_use]
pub fn fold_test_steps(plan: &Plan, limits: &Limits) -> Option<Plan> {
    fn add(to: &mut Vec<String>, more: &[String]) {
        for item in more {
            if !to.contains(item) {
                to.push(item.clone());
            }
        }
    }
    fn join(into: &mut Step, other: &Step) {
        add(&mut into.files, &other.files);
        add(&mut into.context_files, &other.context_files);
        add(&mut into.behaviors, &other.behaviors);
        add(&mut into.public_api, &other.public_api);
        into.size_estimate = into.size_estimate.saturating_add(other.size_estimate);
    }
    let mut steps: Vec<Step> = Vec::new();
    let mut waiting: Vec<&Step> = Vec::new();
    let mut folded = Vec::new();
    for step in &plan.steps {
        if !about_tests(&step.title) {
            let mut step = step.clone();
            // the steps about tests that came first: their work goes in front of this one's
            if !waiting.is_empty() {
                let mut instructions = String::new();
                for earlier in std::mem::take(&mut waiting) {
                    join(&mut step, earlier);
                    let _ = writeln!(instructions, "{}", earlier.instructions);
                }
                step.instructions.insert_str(0, &instructions);
            }
            steps.push(step);
            continue;
        }
        folded.push(step.title.clone());
        match steps.last_mut() {
            Some(last) => {
                join(last, step);
                let _ = write!(last.instructions, "\n{}", step.instructions);
            }
            None => waiting.push(step),
        }
    }
    if folded.is_empty() || steps.is_empty() {
        return None;
    }
    let plan = Plan {
        summary: plan.summary.clone(),
        steps,
        folded,
    };
    validate(&plan, limits).is_ok().then_some(plan)
}

/// A step repeats an earlier one when it has the same title, or declares the same API without a single new behaviour.
/// The API alone says nothing: several steps may each extend one function (`to_html`: headings, then lists, then code).
fn repeats(later: &Step, earlier: &Step) -> bool {
    let norm = |s: &str| s.trim().to_lowercase();
    norm(&later.title) == norm(&earlier.title)
        || (!later.public_api.is_empty()
            && later.public_api == earlier.public_api
            && later
                .behaviors
                .iter()
                .all(|b| earlier.behaviors.iter().any(|e| norm(e) == norm(b))))
}

/// A plan that can be built but is cut badly: a step too large for one go, or one that only wires `main.rs`. The planner
/// is asked to cut it again, and the plan is still used when it does not manage to.
#[must_use]
pub fn badly_cut(plan: &Plan, limits: &Limits) -> Option<String> {
    plan.steps.iter().enumerate().find_map(|(i, step)| {
        if i > 0 && step.files.iter().all(|f| f == "src/main.rs") && step.size_estimate <= 25 {
            return Some(format!(
                "step {} ({}) only edits src/main.rs and is small; fold the wiring into the previous step",
                i + 1,
                step.title
            ));
        }
        (step.size_estimate > limits.max_step_lines).then(|| {
            format!(
                "step {} ({}) is estimated at {} lines, more than {}; split it into smaller steps",
                i + 1,
                step.title,
                step.size_estimate,
                limits.max_step_lines
            )
        })
    })
}

/// The source files that rustc names in `output` (`--> path:line:col`), without repeats, in the order they appear.
#[must_use]
pub fn error_files(output: &str) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for line in output.lines() {
        let Some(rest) = line.trim_start().strip_prefix("--> ") else {
            continue;
        };
        let path = rest.split(':').next().unwrap_or("").trim();
        if std::path::Path::new(path)
            .extension()
            .is_some_and(|e| e == "rs")
            && !path.starts_with('/')
            && !files.iter().any(|f| f == path)
        {
            files.push(path.to_string());
        }
    }
    files
}

/// `output` with the paths after `--> ` made relative to `dir`, the project.
///
/// Cargo prints a path relative to the workspace it runs in (`cli/tool/src/main.rs`), a plan names the files of the project (`src/main.rs`); a path that is none of the
/// project's files (a file of another crate, one that is gone) is dropped from the output. A failed test target
/// (cargo says "to rerun pass --test name") is added as the line `--> tests/name.rs:1:1`.
#[must_use]
pub fn project_relative(output: &str, dir: &std::path::Path) -> String {
    let fix = |line: &str| -> Option<String> {
        let indent = line.len() - line.trim_start().len();
        let Some(rest) = line.trim_start().strip_prefix("--> ") else {
            return Some(line.to_string());
        };
        let (path, tail) = rest.split_once(':')?;
        let parts: Vec<&str> = path.split('/').collect();
        let short = (0..parts.len())
            .map(|i| parts[i..].join("/"))
            .find(|p| dir.join(p).is_file())?;
        Some(format!("{}--> {short}:{tail}", &line[..indent]))
    };
    let mut lines: Vec<String> = output.lines().filter_map(fix).collect();
    // a test target that failed (`rerun pass `--test name``) is a file of the project too
    for line in output.lines() {
        if let Some(name) = line
            .split("--test `")
            .nth(1)
            .or_else(|| line.split("`--test ").nth(1))
            .and_then(|rest| rest.split('`').next())
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            let file = format!("tests/{name}.rs");
            if dir.join(&file).is_file() {
                lines.push(format!("  --> {file}:1:1"));
            }
        }
    }
    lines.join("\n")
}

/// The remaining steps (`plan.steps[failed..]`) with the failed step merged with every later step that owns a file its
/// errors are in.
///
/// A step that could not pass because the build broke in a file it may not edit (`application.rs` still uses the type the
/// step changed) cannot pass however often it is tried, and a planner that is asked to plan again keeps the same cut. The
/// two belong in one step: its files, context, behaviours and public items are the union, its size the sum. A merged step
/// is not sent back to be split for its size (that would restore the cut); it is the whole change that must compile.
/// `None` when the errors are in no file of a later step: the failure has another cause.
#[must_use]
pub fn merge_for_compile(plan: &Plan, failed: usize, output: &str) -> Option<Plan> {
    let step = plan.steps.get(failed)?;
    let named: Vec<String> = error_files(output)
        .into_iter()
        .filter(|f| !step.files.contains(f))
        .collect();
    let owners: Vec<usize> = (failed + 1..plan.steps.len())
        .filter(|i| plan.steps[*i].files.iter().any(|f| named.contains(f)))
        .collect();
    // a file that fails to build and that no step names (an existing test of the project) cannot be fixed by any step
    let unowned: Vec<String> = named
        .iter()
        .filter(|f| !plan.steps.iter().any(|s| s.files.contains(f)))
        .cloned()
        .collect();
    if owners.is_empty() && unowned.is_empty() {
        return None;
    }
    let mut merged = step.clone();
    union(&mut merged.files, &unowned);
    for i in &owners {
        fold_into(&mut merged, &plan.steps[*i]);
    }
    let mut steps = vec![merged];
    steps.extend(
        (failed + 1..plan.steps.len())
            .filter(|i| !owners.contains(i))
            .map(|i| plan.steps[i].clone()),
    );
    Some(Plan {
        summary: plan.summary.clone(),
        steps,
        folded: plan.folded.clone(),
    })
}

/// `other` becomes part of `merged`: files, context, behaviours and public items united, instructions joined, sizes
/// added, the title `a + b` (160 characters at most).
fn fold_into(merged: &mut Step, other: &Step) {
    union(&mut merged.files, &other.files);
    union(&mut merged.context_files, &other.context_files);
    union(&mut merged.behaviors, &other.behaviors);
    union(&mut merged.public_api, &other.public_api);
    merged.instructions.push_str("\n\n");
    merged.instructions.push_str(&other.instructions);
    merged.size_estimate = merged.size_estimate.saturating_add(other.size_estimate);
    merged.context_files.retain(|f| !merged.files.contains(f));
    merged.title = format!("{} + {}", merged.title, other.title)
        .chars()
        .take(160)
        .collect();
}

/// Each group of steps (1-based) becomes one step at the place of its first.
///
/// The others are gone. A group of fewer than two steps, a step number that does not exist and a step in two groups are ignored.
#[must_use]
pub fn merge_coupled(plan: &Plan, groups: &[Vec<usize>]) -> Plan {
    let mut taken: Vec<usize> = Vec::new();
    let mut merged_at: Vec<(usize, Step)> = Vec::new();
    for group in groups {
        let mut members: Vec<usize> = group
            .iter()
            .filter(|n| (1..=plan.steps.len()).contains(*n) && !taken.contains(n))
            .copied()
            .collect();
        members.sort_unstable();
        members.dedup();
        if members.len() < 2 {
            continue;
        }
        let mut step = plan.steps[members[0] - 1].clone();
        for n in &members[1..] {
            fold_into(&mut step, &plan.steps[n - 1]);
        }
        merged_at.push((members[0], step));
        taken.extend(members);
    }
    let steps = plan
        .steps
        .iter()
        .enumerate()
        .filter_map(|(i, step)| {
            let n = i + 1;
            if let Some((_, merged)) = merged_at.iter().find(|(first, _)| *first == n) {
                Some(merged.clone())
            } else if taken.contains(&n) {
                None
            } else {
                Some(step.clone())
            }
        })
        .collect();
    Plan {
        summary: plan.summary.clone(),
        steps,
        folded: plan.folded.clone(),
    }
}

/// Which steps of a plan for a change to existing code cannot compile apart: the groups of step numbers (1-based).
///
/// A step passes only when the whole crate builds after it, so a step that changes a type, a field or a signature, or
/// removes an item, has to come with every file that uses it. The planner is told so in its rules and still cuts such a
/// change by file; this asks it, step by step, and the answer is merged by [`merge_coupled`].
pub async fn coupled(planner: &Client, plan: &Plan) -> Result<Vec<Vec<usize>>> {
    let schema = json!({
        "type": "object",
        "properties": {
            "groups": {
                "type": "array",
                "maxItems": 6,
                "items": { "type": "array", "minItems": 2, "maxItems": 12, "items": { "type": "integer", "minimum": 1, "maximum": 12 } }
            }
        },
        "required": ["groups"],
        "additionalProperties": false
    });
    let system = "You check a plan for a change to an existing Rust crate. Each step is built and tested alone, on top of the finished \
steps before it, and passes only if the WHOLE crate compiles afterwards. List the groups of steps that cannot be done apart: a \
step changes or removes a type, a field, a function signature, an enum variant or a command that a file of ANOTHER step uses \
(so that file stops compiling until it is changed too). Give each group as the numbers of its steps. Steps that do not break each \
other's files are not grouped, and a step is in at most one group. An empty list is the usual answer for a plan whose steps \
add things.";
    let steps = plan
        .steps
        .iter()
        .enumerate()
        .map(|(i, st)| {
            format!(
                "Step {}: {}\n  files: {}\n  instructions: {}\n  api: {}",
                i + 1,
                st.title,
                st.files.join(", "),
                st.instructions,
                st.public_api.join("; ")
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let messages = [Message::system(system), Message::user(steps)];
    let reply = planner.chat(&messages, Some(("groups", &schema))).await?;
    let answer: quench_serde::Value = quench_serde::json::from_str(&reply.text)?;
    Ok(answer["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|g| {
            g.as_array()
                .into_iter()
                .flatten()
                .filter_map(|n| n.as_u64().and_then(|n| usize::try_from(n).ok()))
                .collect()
        })
        .collect())
}

fn union(into: &mut Vec<String>, more: &[String]) {
    for item in more {
        if !into.contains(item) {
            into.push(item.clone());
        }
    }
}

/// Ask the planner for a plan. `progress` is set when replanning: what is already done and why the last step failed.
/// Everything a planning call is told besides the model and the limits.
#[derive(Debug)]
pub struct PlanInput<'a> {
    pub task: &'a str,
    /// The project: layout, file list, outline.
    pub repo_context: &'a str,
    /// On a replan: what is already done and what went wrong.
    pub progress: Option<&'a str>,
    /// Remembered lessons.
    pub notes: &'a [String],
    pub requirements: &'a [String],
    /// A previous plan of this call's own and what is wrong with it (the coverage check).
    pub revise: Option<(&'a Plan, &'a str)>,
}

#[allow(clippy::too_many_lines)]
pub async fn make_plan(
    planner: &Client,
    input: PlanInput<'_>,
    limits: &Limits,
) -> Result<(Plan, Vec<Message>)> {
    let PlanInput {
        task,
        repo_context,
        progress,
        notes,
        requirements,
        revise,
    } = input;
    let mut user = format!("Task:\n{task}\n\nRepository:\n{repo_context}\n");
    if !requirements.is_empty() {
        let _ = write!(
            user,
            "\nThe task's requirements. Every one of them must be covered by the behaviors of some step; a requirement no step mentions will not be built or tested:\n{}\n",
            requirements
                .iter()
                .enumerate()
                .map(|(i, r)| format!("{}. {r}", i + 1))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
    if !notes.is_empty() {
        let _ = write!(
            user,
            "\nThings learned on earlier runs in this project:\n- {}\n",
            notes.join("\n- ")
        );
    }
    if let Some(progress) = progress {
        let _ = write!(
            user,
            "\nWork so far (already committed; do not redo it):\n{progress}\n\nWrite a new plan for what remains.\n"
        );
    }
    if let Some((previous, problem)) = revise {
        let _ = write!(
            user,
            "\nYour previous plan was:\n{}\nProblem with it: {problem}\nWrite the complete corrected plan (every step, not only the new ones).\n",
            previous
                .steps
                .iter()
                .enumerate()
                .map(|(i, st)| format!("{}. {} (files: {})", i + 1, st.title, st.files.join(", ")))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
    let planner = &planner.with_thinking(false, Some(6000));
    let mut messages = vec![Message::system(system_prompt(limits)), Message::user(user)];
    let schema = schema(limits);
    let mut last_error = String::new();
    // the latest plan whose only fault is how it is cut: better than ending the run with nothing built
    let mut usable: Option<(Plan, Vec<Message>)> = None;
    // the latest plan that would be acceptable without its steps about tests
    let mut foldable: Option<(Plan, Vec<Message>)> = None;
    for _ in 0..3 {
        let reply = planner.chat(&messages, Some(("plan", &schema))).await?;
        if reply.finish_reason == "length" {
            // Cut off at the output limit: the JSON is unusable, and asking again for the same thing would be cut off too.
            last_error = format!(
                "the plan was cut off after {} tokens",
                reply.completion_tokens
            );
            crate::log::progress(&format!(
                "planner: {last_error}; tail: {}",
                reply
                    .text
                    .chars()
                    .rev()
                    .take(200)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect::<String>()
                    .replace('\n', " ")
            ));
            messages.push(Message::assistant(
                reply.text.chars().take(400).collect::<String>() + " ... (cut off)",
            ));
            messages.push(Message::user(
                "Your plan was far too long and was cut off. Write a much shorter one: at most 4 steps, at most 6 behaviors per step, each behavior and instruction in one short sentence."
                    .to_string(),
            ));
            continue;
        }
        messages.push(Message::assistant(reply.text.clone()));
        let parsed = quench_serde::json::from_str::<Plan>(&reply.text)
            .context("the reply is not a valid plan")
            .and_then(|plan| match validate(&plan, limits) {
                Ok(()) => Ok(plan),
                Err(e) => {
                    if let Some(folded) = fold_test_steps(&plan, limits) {
                        foldable = Some((folded, messages.clone()));
                    }
                    Err(e)
                }
            });
        match parsed {
            Ok(plan) => match badly_cut(&plan, limits) {
                None => return Ok((plan, messages)),
                Some(problem) => {
                    last_error = problem;
                    usable = Some((plan, messages.clone()));
                }
            },
            Err(e) => last_error = format!("{e:#}"),
        }
        messages.push(Message::user(format!(
            "That plan is not acceptable: {last_error}. Reply with a corrected plan."
        )));
    }
    if let Some(found) = usable {
        crate::log::progress(&format!("planner: using the plan although {last_error}"));
        return Ok(found);
    }
    if let Some((plan, messages)) = foldable {
        crate::log::progress(&format!(
            "planner: folded into other steps, as tests are written separately: {}",
            plan.folded.join(", ")
        ));
        return Ok((plan, messages));
    }
    bail!("the planner did not produce a valid plan: {last_error}")
}

/// The 1-based numbers of the requirements that no step of `plan` covers, as judged by the planner: for each requirement it
/// names the step whose behaviours or public API would let a test check it, or 0.
///
/// An unreadable answer reports nothing.
#[allow(clippy::cast_possible_truncation)]
pub async fn uncovered(
    planner: &Client,
    requirements: &[String],
    plan: &Plan,
) -> Result<Vec<usize>> {
    if requirements.is_empty() {
        return Ok(Vec::new());
    }
    let schema = json!({
        "type": "object",
        "properties": {
            "coverage": {
                "type": "array",
                "maxItems": 24,
                "items": {
                    "type": "object",
                    "properties": {
                        "requirement": { "type": "integer", "minimum": 1, "maximum": 24 },
                        "step": { "type": "integer", "minimum": 0, "maximum": 12 }
                    },
                    "required": ["requirement", "step"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["coverage"],
        "additionalProperties": false
    });
    let system = "You check a plan against the requirements of a task. For EACH numbered requirement give the number of the \
plan step (1-based) whose behaviors or public API would let a test check that requirement, or 0 if no step does. Be strict: a \
step that merely sits nearby (formatting output when the requirement is about reading files) does not cover it.";
    let steps = plan
        .steps
        .iter()
        .enumerate()
        .map(|(i, st)| {
            format!(
                "Step {}: {}\n  instructions: {}\n  behaviors: {}\n  api: {}",
                i + 1,
                st.title,
                st.instructions,
                st.behaviors.join(" | "),
                st.public_api.join("; ")
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let reqs = requirements
        .iter()
        .enumerate()
        .map(|(i, r)| format!("{}. {r}", i + 1))
        .collect::<Vec<_>>()
        .join("\n");
    let reply = planner
        .with_thinking(false, Some(1500))
        .with_temperature(0.1)
        .chat(
            &[
                Message::system(system),
                Message::user(format!("Requirements:\n{reqs}\n\nPlan:\n{steps}")),
            ],
            Some(("coverage", &schema)),
        )
        .await?;
    let v: Value = quench_serde::json::from_str(&reply.text).unwrap_or(Value::Null);
    let Some(items) = v["coverage"].as_array() else {
        return Ok(Vec::new());
    };
    let covered: std::collections::BTreeSet<usize> = items
        .iter()
        .filter(|c| c["step"].as_u64().unwrap_or(0) > 0)
        .filter_map(|c| c["requirement"].as_u64().map(|n| n as usize))
        .collect();
    Ok((1..=requirements.len())
        .filter(|n| !covered.contains(n))
        .collect())
}
