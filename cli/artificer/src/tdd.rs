//! Tests first: the planner writes each step's acceptance tests from the plan before the worker sees the step, so the
//! tests encode the specification rather than the worker's reading of it.

use crate::llm::{Client, Message};
use crate::plan::{Plan, Step};
use quench_core::bail;
use quench_core::error::Result;
use std::fmt::Write as _;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectInfo {
    /// Package name from Cargo.toml.
    pub name: String,
    pub has_lib: bool,
    pub has_bin: bool,
}

impl ProjectInfo {
    #[must_use]
    pub fn detect(dir: &Path) -> Self {
        let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap_or_default();
        let name = manifest
            .lines()
            .find_map(|l| {
                l.trim()
                    .strip_prefix("name")
                    .and_then(|r| r.split('"').nth(1))
            })
            .unwrap_or("project")
            .to_string();
        Self {
            name,
            has_lib: dir.join("src/lib.rs").exists(),
            has_bin: dir.join("src/main.rs").exists(),
        }
    }

    /// The identifier used in `use` paths.
    #[must_use]
    pub fn ident(&self) -> String {
        crate::project::crate_ident(&self.name)
    }
}

/// `tests/s03_word_frequencies.rs`
#[must_use]
pub fn test_path(step_no: usize, title: &str) -> String {
    let slug: String = title
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>()
        .split('_')
        .filter(|w| !w.is_empty())
        .take(5)
        .collect::<Vec<_>>()
        .join("_");
    format!(
        "tests/s{step_no:02}_{}.rs",
        if slug.is_empty() { "step" } else { &slug }
    )
}

/// The step number of a step's test file (`tests/s03_name.rs`, written by this run or an earlier one); `None` for every
/// other file, such as the project's own `tests/sanitize.rs`.
#[must_use]
pub fn step_number(path: &str) -> Option<usize> {
    let name = path.strip_prefix("tests/s")?.strip_suffix(".rs")?;
    let (number, rest) = name.split_once('_')?;
    (number.len() >= 2 && number.bytes().all(|b| b.is_ascii_digit()) && !rest.contains('/'))
        .then(|| number.parse().ok())
        .flatten()
}

/// With `autotests = false` cargo builds only the test targets the manifest lists, so a new file under `tests/` would be
/// ignored and its step would "pass" without a single test.
///
/// Returns the manifest with an entry for `path` appended, or
/// `None` when cargo finds the file by itself or already lists it.
#[must_use]
pub fn register_target(manifest: &str, path: &str) -> Option<String> {
    let table = quench_serde::toml::parse(manifest).ok()?;
    let autotests = table.get("package")?.get("autotests")?.as_bool()?;
    let listed = table
        .get("test")
        .and_then(|t| t.as_array())
        .is_some_and(|targets| {
            targets
                .iter()
                .any(|t| t.get("path").and_then(|p| p.as_str()) == Some(path))
        });
    if autotests || listed {
        return None;
    }
    let name = path.strip_prefix("tests/")?.strip_suffix(".rs")?;
    Some(format!(
        "{}\n\n[[test]]\nname = \"{name}\"\npath = \"{path}\"\n",
        manifest.trim_end()
    ))
}

/// The first fenced code block of a reply (any language tag), or the whole reply when it has no fences.
#[must_use]
pub fn extract_code(reply: &str) -> Option<String> {
    let mut lines = reply.lines();
    let mut found = false;
    let mut code = Vec::new();
    for line in lines.by_ref() {
        if line.trim_start().starts_with("```") {
            found = true;
            break;
        }
    }
    if !found {
        let t = reply.trim();
        return (t.contains("#[test]") || t.contains("fn ")).then(|| format!("{t}\n"));
    }
    for line in lines {
        if line.trim_start().starts_with("```") {
            break;
        }
        code.push(line);
    }
    let text = code.join("\n");
    (!text.trim().is_empty()).then(|| format!("{text}\n"))
}

/// Error codes that mean the file is not well-formed Rust (unterminated string or comment, ...), as opposed to naming
/// an item that does not exist yet (E0432, E0425, E0599, ...), which is exactly what a failing-first test produces.
const MALFORMED_CODES: [&str; 6] = ["E0758", "E0762", "E0763", "E0765", "E0766", "E0768"];

/// Compiler errors that show the test file itself is malformed. Errors without a code (parse errors) count too.
pub fn syntax_errors(check_output: &str) -> Vec<String> {
    check_output
        .lines()
        .filter(|l| l.starts_with("error"))
        .filter(|l| {
            !l.contains("could not compile")
                && !l.contains("aborting due to")
                && !l.contains("test failed")
                // a rustc wrapper (cargo-llvm-cov's) makes cargo add this after the diagnostics it already printed
                && !l.contains("process didn't exit successfully")
        })
        .filter(|l| {
            l.strip_prefix("error[")
                .and_then(|r| r.split(']').next())
                .is_none_or(|code| MALFORMED_CODES.contains(&code))
        })
        .map(str::to_string)
        .collect()
}

/// Test files longer than this are sent back to be shortened.
pub const MAX_TEST_LINES: usize = 220;

const SYSTEM: &str = "You write the acceptance tests for ONE step of a Rust project, before the code exists. A junior \
engineer will then write the code until your tests pass, and cannot change them, so they must be right.\n\n\
Rules:\n\
- Output exactly one ```rust code block: a complete integration test file for `tests/`. No other prose.\n\
- Keep it SHORT: 6-12 #[test] functions and at most 150 lines in total. Never write out long tables of cases or loops \
over big ranges; a handful of well-chosen examples per behaviour is enough.\n\
- Use only the standard library and the project crate. For a library, `use <crate>::...` with the exact signatures \
given. To test a command-line program, run it with `std::process::Command::new(env!(\"CARGO_BIN_EXE_<binary>\"))` in \
a fresh directory under `std::env::temp_dir()` (name it with the process id and the test name so tests do not \
collide), and check stdout, stderr and the exit code.\n\
- Derive every expected value from the behaviours by careful hand calculation; a wrong expectation makes the step \
impossible. Choose inputs whose results you can verify exactly (round numbers, Pythagorean triples such as 3-4-5, \
small integers); never put in an expected value you have not worked out. When an exact value is hard to know, test a \
property instead (the result is non-negative, symmetric, equals another function's result). Prefer several small, \
independent #[test] functions over a few big ones.\n\
- NEVER type padded, aligned or column-formatted text by hand: counting spaces is where test writers go wrong. Build \
the expected string in the test with the format! macro and a width specifier (like {:>6}) or str::repeat, from the same widths the \
behaviours state.\n\
- The file must compile as soon as the API exists. Check an empty result with `.is_empty()`, never by comparing it \
with `vec![]` or `Vec::new()` (the element type cannot be inferred), and compare owned strings with owned strings \
(`vec![\"a\".to_string()]`, not `vec![\"a\"]`).\n\
- Only where the code parses a number out of TEXT (a command-line argument, a file, an attribute): add one test that \
passes \"0\" and a number too large for its type (\"99999999999999999999\") and only makes the calls, with no \
assertion unless the behaviours say what must happen. Numeric function arguments are not text: do not make up extreme \
values or expectations for them.\n\
- Keep every test cheap, a few thousand items at most. Never pass a huge value (u32::MAX, usize::MAX, billions) where \
it sets how much is built, returned or looped over (a length, a count, a size): such a test exhausts memory or never \
ends. Use huge values only where the work and the result stay small.\n\
- Cover the normal cases, the edge cases and every error case the behaviours mention. Compare floating-point values \
with a tolerance.\n\
- Test only public items that appear in the given API (or the earlier steps' API). Do not test private functions, \
and do not invent items that are not in the API.";

fn describe(step: &Step) -> String {
    let list = |title: &str, items: &[String]| {
        if items.is_empty() {
            String::new()
        } else {
            format!("{title}:\n- {}\n", items.join("\n- "))
        }
    };
    format!(
        "Step: {}\n{}\n\n{}{}",
        step.title,
        step.instructions,
        list("Behaviours", &step.behaviors),
        list("Public API added by this step", &step.public_api)
    )
}

const CHARACTERIZE: &str = "You write characterization tests for an existing Rust project, before a change is made to \
it. They record what the code does TODAY wherever the task does NOT ask for something else, so that the change cannot \
break it unnoticed.\n\n\
Rules:\n\
- Output exactly one ```rust code block: a complete integration test file for `tests/`. No other prose.\n\
- 6-12 short #[test] functions, at most 150 lines.\n\
- Use only the standard library and public items of the project, with their real module paths. Test a command-line \
program with `std::process::Command::new(env!(\"CARGO_BIN_EXE_<binary>\"))`.\n\
- Concentrate on the code the task will touch, with inputs the task does not talk about: empty, nested, repeated, \
adjacent, mixed and boundary cases. Keep every test cheap: never a huge value where it sets how much is built or \
looped over.\n\
- Every expected value is exactly what the code shown does today: trace it carefully.\n\
- Never test behaviour that the task adds or changes.";

/// A test file recording today's behaviour of an existing project. The caller runs it against the unchanged code and
/// keeps only what passes there, so a wrong expectation costs nothing.
pub async fn write_characterization(
    planner: &Client,
    task: &str,
    info: &ProjectInfo,
    existing: &str,
    previous: Option<(&str, &str)>,
) -> Result<String> {
    let mut user = format!(
        "The coming task: {task}\n\nThe project is the crate `{}`.\nIts code today:\n{existing}",
        info.ident()
    );
    if let Some((code, output)) = previous {
        let _ = write!(
            user,
            "\nYour previous test file:\n```rust\n{code}```\nRun against the unchanged code it fails:\n{output}\n\
The code is right by definition: where a test fails, its expected value is wrong. Keep the inputs, correct the \
expected values (the output above shows what the code returns) or the compile errors, and send the complete file.\n"
        );
    }
    let messages = [Message::system(CHARACTERIZE), Message::user(user)];
    let reply = planner.chat(&messages, None).await?;
    if reply.finish_reason == "length" {
        bail!("the reply was cut off");
    }
    extract_code(&reply.text)
        .filter(|code| code.contains("#[test]"))
        .ok_or_else(|| quench_core::err!("the reply holds no tests"))
}

/// Of tests that record today's behaviour, those whose expected result the task is meant to change.
///
/// The writer is told
/// not to include any, and does (on the first real run, 9 of 12): asked about finished tests it can tell.
pub async fn changed_by_task(planner: &Client, task: &str, code: &str) -> Result<Vec<String>> {
    let schema = quench_serde::json!({
        "type": "object",
        "properties": { "changed": { "type": "array", "maxItems": 24, "items": { "type": "string", "maxLength": 100 } } },
        "required": ["changed"],
        "additionalProperties": false
    });
    let messages = [
        Message::system(
            "A task is about to change a project. You are given tests that pass on the code as it is BEFORE the change. \
List the name of every test whose expected result the finished task makes different: the task's new behaviour applies to \
the test's input, so the old expected value will be wrong. Do not list tests that must still pass afterwards.",
        ),
        Message::user(format!("Task:\n{task}\n\nTests:\n{code}")),
    ];
    let reply = planner.chat(&messages, Some(("changed", &schema))).await?;
    let answer: quench_serde::Value = quench_serde::json::from_str(&reply.text)?;
    Ok(answer["changed"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| n.as_str().map(|n| n.trim().to_string()))
        .collect())
}

/// The names of the tests libtest reports as failed.
#[must_use]
pub fn failed_tests(output: &str) -> Vec<String> {
    let mut names: Vec<String> = output
        .lines()
        .filter_map(|l| l.strip_prefix("---- ")?.strip_suffix(" stdout ----"))
        .map(|name| name.rsplit("::").next().unwrap_or(name).to_string())
        .collect();
    names.dedup();
    names
}

/// What the test writer is told about the project.
#[derive(Debug)]
pub struct Known<'a> {
    pub info: &'a ProjectInfo,
    /// The API of steps already implemented.
    pub earlier_api: &'a [String],
    /// The code the project had before the run (empty for a new one).
    pub existing: &'a str,
}

/// Write the tests of step `index` of `plan`.
pub async fn write_tests(
    planner: &Client,
    task: &str,
    plan: &Plan,
    index: usize,
    known: Known<'_>,
    feedback: Option<&str>,
) -> Result<String> {
    let Known {
        info,
        earlier_api,
        existing,
    } = known;
    let kind = match (info.has_lib, info.has_bin) {
        (true, true) => format!(
            "a library crate `{}` and a binary `{}` (the binary is a thin shell around the library)",
            info.ident(),
            info.name
        ),
        (false, true) => format!(
            "a binary `{}` (its code cannot be imported; test it through the command line)",
            info.name
        ),
        _ => format!("a library crate `{}`", info.ident()),
    };
    let mut user = format!(
        "Project task: {task}\nPlan: {}\nThe project is {kind}.\n\nAPI of steps already implemented:\n{}\n\n{}",
        plan.summary,
        if earlier_api.is_empty() {
            "(none)".to_string()
        } else {
            earlier_api.join("\n")
        },
        describe(&plan.steps[index])
    );
    if !existing.is_empty() {
        let _ = write!(
            user,
            "\nThe project already has code, shown here as it was before this task. Use its real module paths in `use` lines. \
Where behaviour stays as it is, expect exactly what this code does today (trailing newlines, trimming, error texts): trace \
it, even if a behaviour above says otherwise. Where the task asks for something different, the task wins.\n{existing}"
        );
    }
    if let Some(feedback) = feedback {
        let _ = write!(
            user,
            "\nYour previous test file needs fixing:\n{feedback}\nSend the complete corrected test file.\n"
        );
    }
    let mut messages = vec![Message::system(SYSTEM), Message::user(user)];
    let mut oversize: Option<String> = None;
    for _ in 0..3 {
        let reply = planner.chat(&messages, None).await?;
        if reply.finish_reason == "length" {
            // Cut off at the output limit: the file is unusable. Ask for a much shorter one.
            messages.push(Message::assistant(
                reply.text.chars().take(300).collect::<String>() + "\n... (cut off)",
            ));
            messages.push(Message::user(
                "Your reply was cut off before the test file ended. Write a much shorter file: at most 8 tests and 100 lines.",
            ));
            continue;
        }
        if let Some(code) = extract_code(&reply.text) {
            let lines = code.lines().count();
            if lines > MAX_TEST_LINES {
                // The size rule is in the prompt, but the model does not always keep it; long files are slow to write,
                // slow to compile and full of small mistakes.
                messages.push(Message::assistant(
                    code.lines().take(12).collect::<Vec<_>>().join("\n") + "\n... (long)",
                ));
                messages.push(Message::user(format!(
                    "Your test file has {lines} lines; the maximum is 150. Keep only about 10 tests that cover the most important behaviours and every error case, and drop the rest. Send the complete shorter file."
                )));
                oversize = Some(code);
                continue;
            }
            return Ok(code);
        }
    }
    // Only over-long files came back: a long test file is still better than none.
    if let Some(code) = oversize {
        return Ok(code);
    }
    bail!("the planner did not return a complete test file")
}
