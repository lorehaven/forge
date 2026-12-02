//! A last check of a finished library where its features meet.
//!
//! Each step's tests take one behaviour at a time, so a
//! fault that only shows when two things come together (a code span after other text, two edits to one file) passes
//! them all. The planner writes tests that mix features, seeing the task and the signatures but no function bodies,
//! so that an expected value cannot be read off the code under test. Such a test is wrong more often than the code
//! is (arithmetic, mostly), so a failing one is judged a second time against the task, and what survives is told to a
//! person: nothing is "fixed" on this evidence.

use crate::llm::{Client, Message};
use crate::tdd::{self, ProjectInfo};
use quench_core::error::Result;
use quench_serde::{Value, json};
use std::fmt::Write as _;

/// Where the tests live while they run; the file is removed afterwards.
pub const PATH: &str = "tests/zz_artificer_mixed.rs";

const SYSTEM: &str = "You write tests that check a finished Rust library against its specification, in the places \
where its features meet. Each feature has already been tested on its own.\n\n\
Rules:\n\
- Output exactly one ```rust code block: a complete integration test file for `tests/`. No other prose.\n\
- At most 10 #[test] functions and 150 lines, named `c01_...` to `c10_...`.\n\
- Every test puts at least two things from the specification together in one input or one sequence of calls: several \
kinds of syntax in one text, a construct before, after or inside another, several items that act on the same thing, \
one operation on the result of another, a failure after successes.\n\
- Where one call takes several items, in at least one test give it items that act on the same thing, each later one \
depending on what an earlier one did: it uses, changes or undoes that result.\n\
- Try different combinations; between them the tests bring in every feature.\n\
- Derive every expected value from the specification alone, working it out step by step. Never guess what the code \
does. Where the specification leaves a result open, do not test it.\n\
- Keep inputs small enough that the expected result can be checked by reading.\n\
- Use only the standard library and the library's public items with their real module paths.\n\
- Compare computed floating-point values with a tolerance, never exactly.\n\
- A test that touches files makes its own directory under `std::env::temp_dir()`, named with the process id and the \
name of the test. It writes every file through one helper that first creates the file's parent directories \
(`create_dir_all`).\n\
- Keep numbers small, and work out each one a second time before it goes into an assertion.";

const JUDGE: &str = "A test of a Rust library failed: either the test is wrong or the library is. You judge the test \
alone, against the specification. For each call it makes, work out step by step what the specification requires, then \
compare with what the test expects.\n\
The test is wrong if any expectation does not follow from the specification, if it relies on behaviour the \
specification leaves open, if it compares computed floating-point values exactly, or if it can fail by its own doing \
(a file in a directory it never created, an unwrap of something the specification does not promise).\n\
Answer with your reasoning first, then the verdict.\n\
What the run said shows what the library returned. Either value, both, or neither may be what the specification \
requires: work the required result out yourself, from the input, before you compare it with either.";

/// Output tokens for writing the tests, thinking included.
const WRITE_TOKENS: u32 = 16384;
/// Output tokens for judging one failed test, thinking included.
const JUDGE_TOKENS: u32 = 12288;

/// What the planner is told about the library: the task, the code it started from (that behaviour is part of the
/// specification) and what it offers now.
#[must_use]
pub fn view(task: &str, info: &ProjectInfo, before: &str, now: &[(String, String)]) -> String {
    let mut view = format!(
        "Specification: {task}\n\nThe library is the crate `{}`.\n",
        info.ident()
    );
    if !before.is_empty() {
        view.push_str("\nIts code before this task (what it did then, it still does):\n");
        view.push_str(before);
    }
    view.push_str("\nIts public interface now (function bodies left out):\n");
    for (file, text) in now {
        let _ = write!(view, "`{file}`:\n```rust\n{}\n```\n", without_bodies(text));
    }
    view
}

/// A test file for the library `view` describes: the file, and whether the reply was cut off. `None` without tests.
pub async fn write(planner: &Client, view: &str) -> Result<Option<(String, bool)>> {
    let client = planner.with_thinking(true, Some(WRITE_TOKENS));
    let reply = client
        .chat(&[Message::system(SYSTEM), Message::user(view)], None)
        .await?;
    let cut_off = reply.finish_reason == "length";
    Ok(tdd::extract_code(&reply.text)
        .filter(|code| code.contains("#[test]"))
        .map(|code| (code, cut_off)))
}

/// A test that failed, with what the test runner said about it.
#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    pub test: String,
    pub said: String,
}

impl Failure {
    /// Whether the test failed over its own handling of files, which says nothing about the library.
    #[must_use]
    pub fn own_fault(&self) -> bool {
        self.said.contains("Os { code:")
    }

    /// What the run said, as a second look is shown it.
    #[must_use]
    pub fn shown(&self) -> String {
        const MOST: usize = 1500;
        let said: Vec<&str> = self
            .said
            .lines()
            .filter(|l| !l.starts_with("note:"))
            .collect();
        said.join("\n").trim().chars().take(MOST).collect()
    }

    /// The failure in one line, for a report.
    pub fn line(&self) -> String {
        const MOST: usize = 300;
        let said: Vec<&str> = self
            .said
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("note:") && !l.starts_with("thread '"))
            .collect();
        let said = said.join("; ");
        match said.char_indices().nth(MOST) {
            Some((end, _)) => format!("`{}`: {}...", self.test, &said[..end]),
            None => format!("`{}`: {said}", self.test),
        }
    }
}

/// The failed tests in the output of a test run, by name: libtest prints them as they happen to finish.
#[must_use]
pub fn failures(output: &str) -> Vec<Failure> {
    let mut found: Vec<Failure> = Vec::new();
    let mut inside = false;
    for line in output.lines() {
        let heading = line
            .strip_prefix("---- ")
            .and_then(|rest| rest.strip_suffix(" stdout ----"));
        if let Some(test) = heading {
            found.push(Failure {
                test: test.to_string(),
                said: String::new(),
            });
            inside = true;
            continue;
        }
        // the list of names that closes the report ends the last test's part
        inside &= line != "failures:" && !line.starts_with("test result:");
        if let (true, Some(failure)) = (inside, found.last_mut()) {
            failure.said.push_str(line);
            failure.said.push('\n');
        }
    }
    found.sort_by(|a, b| a.test.cmp(&b.test));
    found
}

/// A second opinion on a failed test of `file`: whether the test is right, and why.
///
/// The library's code is not shown, but
/// what the run said is: a judge that saw the test's expected value alone tended to "work it out" as that value, and with
/// both answers before it let fewer than half as many wrong tests through (the same real faults held up). `None` when no
/// verdict came back.
pub async fn judge(
    planner: &Client,
    view: &str,
    file: &str,
    failure: &Failure,
) -> Result<Option<(bool, String)>> {
    let Some(test) = function(file, &failure.test) else {
        return Ok(None);
    };
    let user = format!(
        "{view}\nThe failing test, after the other items of its file:\n```rust\n{}\n#[test]\n{test}\n```\n\
         What the test run said:\n```\n{}\n```\n",
        without_tests(file),
        failure.shown()
    );
    let schema = json!({
        "type": "object",
        "properties": { "reasoning": { "type": "string" }, "test_is_right": { "type": "boolean" } },
        "required": ["reasoning", "test_is_right"],
        "additionalProperties": false,
    });
    let reply = planner
        .with_thinking(true, Some(JUDGE_TOKENS))
        .chat(
            &[Message::system(JUDGE), Message::user(user)],
            Some(("verdict", &schema)),
        )
        .await?;
    let Ok(verdict) = quench_serde::json::from_str::<Value>(&reply.text) else {
        return Ok(None);
    };
    Ok(verdict["test_is_right"].as_bool().map(|right| {
        let why = verdict["reasoning"].as_str().unwrap_or_default();
        (right, why.to_string())
    }))
}

/// The function `name` of a test file, up to the closing brace in the first column.
#[must_use]
pub fn function(file: &str, name: &str) -> Option<String> {
    // a test in a module is reported with its path
    let start = format!("fn {}(", name.rsplit("::").next()?);
    let mut lines = file
        .lines()
        .skip_while(|l| !l.trim_start().starts_with(&start));
    let mut body = vec![lines.next()?];
    if !body[0].ends_with('}') {
        for line in lines {
            body.push(line);
            if line.starts_with('}') {
                break;
            }
        }
    }
    Some(body.join("\n"))
}

/// The file without its test functions: imports and helpers.
#[must_use]
pub fn without_tests(file: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for line in file.lines() {
        inside |= line.trim() == "#[test]";
        if !inside {
            out.push_str(line);
            out.push('\n');
        }
        inside &= !line.starts_with('}');
    }
    out
}

/// `source` with every function body replaced and the unit tests at its end left off.
#[must_use]
pub fn without_bodies(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let code = code_mask(&chars);
    let at = |i: usize, word: &str| {
        word.chars()
            .enumerate()
            .all(|(n, w)| chars.get(i + n) == Some(&w) && code[i + n])
    };
    let in_word = |i: usize| {
        chars
            .get(i)
            .is_some_and(|c| c.is_alphanumeric() || *c == '_')
    };
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if at(i, "#[cfg(test)]") {
            break;
        }
        if !(at(i, "fn ") && (i == 0 || !in_word(i - 1))) {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        // to the body, or to the semicolon of a function without one
        let (mut j, mut depth) = (i, 0i32);
        while j < chars.len() {
            if code[j] {
                match chars[j] {
                    '(' | '[' => depth += 1,
                    ')' | ']' => depth -= 1,
                    '{' | ';' if depth == 0 => break,
                    _ => {}
                }
            }
            j += 1;
        }
        out.extend(&chars[i..j]);
        if chars.get(j) != Some(&'{') {
            i = j;
            continue;
        }
        let mut open = 0i32;
        while j < chars.len() {
            if code[j] {
                match chars[j] {
                    '{' => open += 1,
                    '}' => open -= 1,
                    _ => {}
                }
            }
            j += 1;
            if open == 0 {
                break;
            }
        }
        out.push_str("{ /* .. */ }");
        i = j;
    }
    out.trim_end().to_string()
}

/// For each character, whether it is code rather than part of a comment, string or character literal.
fn code_mask(c: &[char]) -> Vec<bool> {
    let mut code = vec![true; c.len()];
    let next = |i: usize| c.get(i).copied();
    let mut i = 0;
    while i < c.len() {
        let from = i;
        if c[i] == '/' && next(i + 1) == Some('/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if c[i] == '/' && next(i + 1) == Some('*') {
            let mut depth = 0;
            while i < c.len() {
                if c[i] == '/' && next(i + 1) == Some('*') {
                    depth += 1;
                    i += 2;
                } else if c[i] == '*' && next(i + 1) == Some('/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        } else if c[i] == 'r' && matches!(next(i + 1), Some('"' | '#')) {
            let hashes = c[i + 1..].iter().take_while(|&&x| x == '#').count();
            if next(i + 1 + hashes) != Some('"') {
                // a raw name such as `r#type`
                i += 1;
                continue;
            }
            i += 2 + hashes;
            while i < c.len() && !(c[i] == '"' && (1..=hashes).all(|n| next(i + n) == Some('#'))) {
                i += 1;
            }
            i += 1 + hashes;
        } else if c[i] == '"' {
            i += 1;
            while i < c.len() && c[i] != '"' {
                i += if c[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
        } else if c[i] == '\'' && (next(i + 1) == Some('\\') || next(i + 2) == Some('\'')) {
            // a character; a lifetime has no closing quote
            i += if next(i + 1) == Some('\\') { 3 } else { 2 };
            while i < c.len() && c[i] != '\'' {
                i += 1;
            }
            i += 1;
        } else {
            i += 1;
            continue;
        }
        let end = i.min(c.len());
        code[from..end].fill(false);
    }
    code
}
