//! A last look at a finished library from its edges.
//!
//! The step tests come from the task's examples; this asks the planner
//! for calls with empty, zero, adjacent and extreme inputs and asserts nothing. Only a crash inside the project's own
//! code (or a call that never ends) says something, and it is reported for a person to look at, not "fixed": a panic can
//! be what the task asks for. A panic in a line the run did not change is told apart ([`by_age`]).

use crate::llm::{Client, Message};
use crate::tdd::{self, ProjectInfo};
use quench_core::error::Result;
use quench_serde::{Value, json};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::ops::Range;
use std::path::Path;

/// Where the probe lives while it runs; it is removed afterwards.
pub const PATH: &str = "tests/zz_artificer_probe.rs";

const SYSTEM: &str = "You write edge-case probes for a finished Rust library: tests that call its public functions with \
unusual input and check nothing.\n\n\
Rules:\n\
- Output exactly one ```rust code block: a complete integration test file for `tests/`. No other prose.\n\
- One short #[test] for each edge case, so that one crash does not hide the next. At most 30 tests and 180 lines, \
shared so that every public function gets some: name them `t01_...`, `t02_...` and so on, and end the file after \
`t30_...` at the latest.\n\
- Every test tries a different kind of edge. Never write a series of tests that differ only in a character, a word or \
an ordinary number: put such inputs together in one test (one string, or a loop over a list). The extreme numbers \
below are the exception.\n\
- Write first what is most likely to crash: extreme numbers, then deeply nested and large input, then empty and zero \
input, then badly formed and very long input.\n\
- Go through every public function and method with the inputs at the edges that the specification allows: empty, zero, \
one, repeated, adjacent, nested, non-ASCII text, unbalanced delimiters.\n\
- For every integer parameter, pass the type's smallest and largest value (`i64::MIN`, `i64::MAX`, `u32::MAX`, as the \
type is), and `-1` where it is signed.\n\
- Where the library reads a number from text, pass 0, the largest values that still parse (`2147483647`, `4294967295`, \
`9223372036854775807`, `18446744073709551615`) and one too large for any type, each in a test of its own and each \
followed by further items, so that whatever counts on from the number does so.\n\
- Never pass an extreme value where it sets how much is built, returned or looped over (a length, a count, a capacity, \
the end of a range): there use a few thousand at most.\n\
- Where input can nest (brackets, quotes, lists in lists, signs before a number), nest it 10,000 deep \
(`\"(\".repeat(10_000)`), each way of nesting in a test of its own.\n\
- Where a call's work grows with the size of what it is given (a matrix, a grid, a graph, items to combine), try it \
20 and 50 across as well as small, each size in a test of its own.\n\
- No assert macros. Ignore results with `let _ = ...;`. Do not unwrap results.\n\
- Never make calls the specification says may panic.\n\
- Never type out a long string: more than 20 of one character or digit in a row is built with `.repeat(n)` or a \
loop, the numbers above included (`\"9\".repeat(400)` is too large for any type).\n\
- Use only the standard library and the library's public items with their real module paths.";

/// The most a probe reply may hold. The file asked for is far shorter, and a model that starts typing out a long input
/// would otherwise go on to the model's own limit.
const MAX_TOKENS: u32 = 4096;

/// Why a reply gave no probe that could run: told to the next attempt, and to the person when there is none left.
#[derive(Debug)]
pub enum Rejected {
    /// `file` is what there was of the probe when the limit was reached.
    CutOff {
        file: Option<String>,
    },
    NoTests,
    DidNotCompile {
        file: String,
        errors: String,
    },
}

impl Rejected {
    #[must_use]
    pub const fn reason(&self) -> &'static str {
        match self {
            Self::CutOff { .. } => "the reply was cut off at its length limit",
            Self::NoTests => "the reply held no tests",
            Self::DidNotCompile { .. } => "the probe did not compile",
        }
    }

    /// What the log keeps of a rejected attempt, so that a probe that never ran can be looked into afterwards.
    #[must_use]
    pub fn record(&self) -> Value {
        match self {
            Self::DidNotCompile { file, errors } => {
                json!({ "reason": self.reason(), "errors": errors, "code": file })
            }
            Self::CutOff { file: Some(file) } => {
                json!({ "reason": self.reason(), "code": file })
            }
            _ => json!({ "reason": self.reason() }),
        }
    }
}

/// The probe file for a library, from its specification and the code it has now. The inner error is a reply that is of
/// no use, the outer one a model that could not be asked.
pub async fn write(
    planner: &Client,
    task: &str,
    info: &ProjectInfo,
    code: &str,
    previous: Option<&Rejected>,
) -> Result<std::result::Result<String, Rejected>> {
    let mut user = format!(
        "Specification: {task}\n\nThe library is the crate `{}`.\nIts code:\n{code}",
        info.ident()
    );
    let mut client = planner.capped(MAX_TOKENS);
    match previous {
        None => {}
        Some(Rejected::DidNotCompile { file, errors }) => {
            let _ = write!(
                user,
                "\nYour previous probe file:\n```rust\n{file}```\nIt does not compile:\n{errors}\nSend the complete corrected file.\n"
            );
        }
        Some(unusable) => {
            let _ = write!(
                user,
                "\nYour previous answer could not be used: {}. Send a short, complete file, and build long input with `.repeat(n)`.\n",
                unusable.reason()
            );
            // the same sampling would likely run into the same text again
            client = client.with_temperature(0.7);
        }
    }
    let reply = client
        .chat(&[Message::system(SYSTEM), Message::user(user)], None)
        .await?;
    let code = tdd::extract_code(&reply.text).filter(|code| code.contains("#[test]"));
    if reply.finish_reason == "length" {
        return Ok(Err(Rejected::CutOff { file: code }));
    }
    Ok(code.ok_or(Rejected::NoTests))
}

/// One top-level item of a probe file, with the attributes and comments above it.
#[derive(Debug)]
pub struct Item {
    /// Its lines, numbered from 0.
    lines: Range<usize>,
    test: bool,
    /// Whether its end was found: the last item of a reply that was cut off has none.
    pub finished: bool,
}

/// The top-level items of `file`, told apart by layout alone.
///
/// A file that does not parse has to be split too: an item starts at a line of its own and ends there, at the `;` of a
/// statement or at a closing brace in the first column. A file laid out otherwise is split wrongly, which the compiler
/// then says.
#[must_use]
pub fn items(file: &str) -> Vec<Item> {
    let lines: Vec<&str> = file.lines().collect();
    let mut items = Vec::new();
    let mut next = 0;
    while next < lines.len() {
        if lines[next].trim().is_empty() {
            next += 1;
            continue;
        }
        let start = next;
        let mut test = false;
        let mut head = None;
        while next < lines.len() && head.is_none() {
            let mut rest = lines[next].trim();
            while rest.starts_with("#[") {
                let Some(end) = rest.find(']') else { break };
                test |= rest.starts_with("#[test]");
                rest = rest[end + 1..].trim_start();
            }
            if rest.is_empty() || rest.starts_with("//") {
                next += 1;
            } else {
                head = Some(rest);
            }
        }
        // how many lines after the first of the item proper its end lies
        let end = head.and_then(|head| {
            let words = head.strip_prefix("pub ").unwrap_or(head);
            let statement = ["use ", "const ", "static ", "type "]
                .iter()
                .any(|word| words.starts_with(word))
                && !words.starts_with("const fn ");
            let braces = |c| head.matches(c).count();
            if statement {
                lines[next..]
                    .iter()
                    .position(|l| l.trim_end().ends_with(';'))
            } else if (head.ends_with('}') || head.ends_with(';')) && braces('{') == braces('}') {
                Some(0)
            } else {
                lines[next + 1..]
                    .iter()
                    .take_while(|l| !l.starts_with("#[test]"))
                    .position(|l| l.starts_with('}'))
                    .map(|n| n + 1)
            }
        });
        let finished = end.is_some() || (head.is_none() && !test);
        next = end.map_or_else(
            || {
                lines
                    .iter()
                    .enumerate()
                    .skip(next + 1)
                    .find(|(_, l)| l.starts_with("#[test]"))
                    .map_or(lines.len(), |(n, _)| n)
            },
            |n| next + n + 1,
        );
        items.push(Item {
            lines: start..next,
            test,
            finished,
        });
    }
    items
}

/// How many tests a probe file holds.
#[must_use]
pub fn tests(file: &str) -> usize {
    items(file).iter().filter(|item| item.test).count()
}

/// `file` without its unfinished items and without those that hold one of the lines `at` (numbered from 1). `None` when
/// that leaves nothing out, so that trying again is pointless, or leaves no test.
#[must_use]
pub fn without(file: &str, at: &BTreeSet<usize>) -> Option<String> {
    let lines: Vec<&str> = file.lines().collect();
    let mut keep = vec![true; lines.len()];
    for item in items(file) {
        if !item.finished || at.iter().any(|line| item.lines.contains(&(line - 1))) {
            keep[item.lines].fill(false);
        }
    }
    if keep.iter().all(|kept| *kept) {
        return None;
    }
    let mut rest = String::new();
    for (line, _) in lines.iter().zip(&keep).filter(|(_, kept)| **kept) {
        rest.push_str(line);
        rest.push('\n');
    }
    (tests(&rest) > 0).then_some(rest)
}

/// The lines of the probe file the compiler's errors point at: the first place each error names. Further places are
/// notes ("function defined here"), which say where something sits that may well be right.
#[must_use]
pub fn error_lines(output: &str) -> BTreeSet<usize> {
    error_lines_in(output, PATH)
}

/// [`error_lines`] for a test file kept at `path`.
#[must_use]
pub fn error_lines_in(output: &str, path: &str) -> BTreeSet<usize> {
    let mut at = BTreeSet::new();
    let mut awaited = false;
    for line in output.lines() {
        if line.starts_with("error") {
            awaited = true;
        } else if line.starts_with("warning") {
            awaited = false;
        } else if awaited && let Some(place) = line.trim_start().strip_prefix("--> ") {
            awaited = false;
            let number = place
                .strip_prefix(path)
                .or_else(|| {
                    place
                        .find(&format!("/{path}:"))
                        .map(|i| &place[i + 1 + path.len()..])
                })
                .and_then(|rest| rest.strip_prefix(':'))
                .and_then(|rest| rest.split(':').next())
                .and_then(|n| n.parse().ok())
                .filter(|&n: &usize| n > 0);
            at.extend(number);
        }
    }
    at
}

/// The largest numbers that parse into the usual integer types, with the name each goes by.
const LARGEST: [(&str, &str); 4] = [
    ("18446744073709551615", "u64_max"),
    ("9223372036854775807", "i64_max"),
    ("4294967295", "u32_max"),
    ("2147483647", "i32_max"),
];

/// What the name of every added variant holds, by which a run leaves them out or picks them.
pub const SWAPPED: &str = "__swap_";

/// The most variants added to one probe.
pub const MOST_VARIANTS: usize = 60;

/// `code` with every one of the [`LARGEST`] numbers that stands as a whole number inside a string literal replaced by
/// `with`. Numbers elsewhere stay: there another value could be of the wrong type.
#[must_use]
pub fn swap_in_strings(code: &str, with: &str) -> String {
    let bytes = code.as_bytes();
    // where the text of each string literal lies
    let mut strings: Vec<Range<usize>> = Vec::new();
    let find = |from: usize, what: &str| code[from..].find(what).map(|n| from + n);
    let mut i = 0;
    while i < bytes.len() {
        let rest = &code[i..];
        if rest.starts_with("//") {
            i = find(i, "\n").unwrap_or(bytes.len());
        } else if rest.starts_with("/*") {
            i = find(i + 2, "*/").map_or(bytes.len(), |n| n + 2);
        } else if bytes[i] == b'\'' {
            // a character (which may be a quote), or else a lifetime
            let mut chars = rest.chars().skip(1);
            i += match (chars.next(), chars.next()) {
                (Some('\\'), _) => rest
                    .get(3..)
                    .and_then(|r| r.find('\''))
                    .map_or(1, |n| n + 4),
                (Some(c), Some('\'')) => c.len_utf8() + 2,
                _ => 1,
            };
        } else if bytes[i] == b'r'
            && rest[1..].trim_start_matches('#').starts_with('"')
            && (i == 0
                || bytes[i - 1] == b'b'
                || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
        {
            let hashes = rest.len() - 1 - rest[1..].trim_start_matches('#').len();
            let start = i + hashes + 2;
            let end = find(start, &format!("\"{}", "#".repeat(hashes))).unwrap_or(bytes.len());
            strings.push(start..end);
            i = end + hashes + 1;
        } else if bytes[i] == b'"' {
            let mut end = i + 1;
            while end < bytes.len() && bytes[end] != b'"' {
                end += if bytes[end] == b'\\' { 2 } else { 1 };
            }
            strings.push(i + 1..end.min(bytes.len()));
            i = end + 1;
        } else {
            i += 1;
        }
    }
    let mut swapped = String::new();
    let mut copied = 0;
    for string in strings {
        let mut at = string.start;
        while at < string.end {
            let digits = bytes[at..string.end]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            if digits > 0 && LARGEST.iter().any(|(n, _)| *n == &code[at..at + digits]) {
                swapped.push_str(&code[copied..at]);
                swapped.push_str(with);
                copied = at + digits;
            }
            at += digits.max(1);
        }
    }
    swapped.push_str(&code[copied..]);
    swapped
}

/// More tests for a probe, made from its own: for each test that passes one of the [`LARGEST`] numbers in text, the
/// same test with each of the others, unless the probe has it already.
///
/// Which of them a model passes is chance, and one
/// that overflows a count says nothing about the next. Returns the text to add to the file and how many tests it holds.
#[must_use]
pub fn variants(file: &str) -> (String, usize) {
    /// A test without its name, comments, attributes and layout: what it does.
    fn body(test: &str) -> Option<String> {
        let code: String = test
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with("//"))
            .collect();
        let from = code.find("fn ")?;
        let open = from + code[from..].find('(')?;
        Some(code[open..].split_whitespace().collect())
    }
    let lines: Vec<&str> = file.lines().collect();
    let tests: Vec<String> = items(file)
        .into_iter()
        .filter(|item| item.test && item.finished)
        .map(|item| lines[item.lines].join("\n"))
        .collect();
    let mut seen: BTreeSet<String> = tests.iter().filter_map(|t| body(t)).collect();
    let (mut added, mut count) = (String::new(), 0);
    for (number, label) in LARGEST {
        for test in &tests {
            let swapped = swap_in_strings(test, number);
            if count == MOST_VARIANTS
                || swapped == *test
                || !body(&swapped).is_some_and(|b| seen.insert(b))
            {
                continue;
            }
            let Some(name) = swapped.find("fn ").map(|n| n + 3) else {
                continue;
            };
            let Some(end) = swapped[name..].find(['(', '<']).map(|n| name + n) else {
                continue;
            };
            let _ = write!(
                added,
                "\n{}{SWAPPED}{label}{}\n",
                &swapped[..end],
                &swapped[end..]
            );
            count += 1;
        }
    }
    (added, count)
}

/// The most findings of one kind that are told.
pub const MOST: usize = 5;

/// One thing a run of the probe says about the library.
#[derive(Debug)]
pub struct Finding {
    pub text: String,
    /// The `src/` file and line a panic was raised in; `None` for what has no place (a stack overflow, a call that never
    /// ends). The text of a finding completes the sentence "at the edges the library ...".
    pub at: Option<(String, usize)>,
}

/// What a run of the probe says about the library: panics raised in its own sources (one per place) and stack overflows
/// (for calls that never end see [`stopped`]).
///
/// A panic in the probe file itself (an `unwrap` it should not have made) is the probe's
/// fault, and so, as a rule, is running out of memory: three of the first four findings reported were a probe asking
/// for a result with four billion entries (see [`ran_out_of_memory`]).
pub fn findings(output: &str) -> Vec<Finding> {
    let mut found: Vec<Finding> = Vec::new();
    let lines: Vec<&str> = output.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let Some((before, at)) = line.split_once("panicked at ") else {
            continue;
        };
        // a crate inside a workspace is named with its place (`cli/tool/src/lib.rs`); a path of the registry or of the
        // toolchain is absolute
        let at = if at.starts_with('/') {
            at
        } else {
            at.find("src/").map_or(at, |i| &at[i..])
        };
        if !at.starts_with("src/") {
            continue;
        }
        let mut parts = at.split(':');
        let (Some(file), Some(Ok(number))) = (parts.next(), parts.next().map(str::parse)) else {
            continue;
        };
        let place = Some((file.to_string(), number));
        if found.iter().any(|f| f.at == place) {
            continue;
        }
        let message = lines.get(i + 1).map_or("", |l| l.trim());
        let test = before.split('\'').nth(1).unwrap_or("?");
        found.push(Finding {
            text: format!(
                "panics at {} {message} (probe `{test}`)",
                at.trim_end_matches(':')
            ),
            at: place,
        });
    }
    if output.contains("has overflowed its stack") {
        found.push(Finding {
            text: OVERFLOW.to_string(),
            at: None,
        });
    }
    found
}

const OVERFLOW: &str = "overflows the stack in a call";

/// The test whose stack overflow ended a run: the test runner names its thread after it.
#[must_use]
pub fn overflowed(output: &str) -> Option<String> {
    let before = output
        .lines()
        .find_map(|line| line.split_once(" has overflowed its stack"))?
        .0;
    let name = before.rsplit_once("thread '")?.1.split('\'').next()?;
    Some(name.to_string())
}

/// Say in the finding of a stack overflow which tests ran into one.
pub fn name_overflows(found: &mut [Finding], tests: &[String]) {
    let named: Vec<String> = tests.iter().take(NAMED).map(|t| format!("`{t}`")).collect();
    if named.is_empty() {
        return;
    }
    for finding in found.iter_mut().filter(|f| f.text == OVERFLOW) {
        finding.text = format!("{OVERFLOW} (probe {})", named.join(", "));
    }
}

/// The most tests that a finding names.
const NAMED: usize = 3;

/// The finding for a run of the probe that was stopped after `secs`, naming the tests the test runner reported as
/// slow (it does so after a minute; some of them may have ended since).
#[must_use]
pub fn stopped(output: &str, secs: u64) -> Finding {
    let slow: Vec<String> = output
        .lines()
        .filter_map(|line| line.split_once(" has been running for over "))
        .filter_map(|(before, after)| {
            let name = before.rsplit_once("test ")?.1;
            Some((name, after.trim()))
        })
        .take(NAMED)
        .map(|(name, since)| format!("`{name}` (over {since})"))
        .collect();
    let slow = if slow.is_empty() {
        String::new()
    } else {
        format!("; slow: probe {}", slow.join(", "))
    };
    Finding {
        text: format!("was still busy when the probe was stopped after {secs}s{slow}"),
        at: None,
    }
}

/// The findings of a further run added to those already made, each place once.
pub fn add_findings(found: &mut Vec<Finding>, output: &str) {
    for finding in findings(output) {
        let known = found.iter().any(|f| match &finding.at {
            Some(place) => f.at.as_ref() == Some(place),
            None => f.text == finding.text,
        });
        if !known {
            found.push(finding);
        }
    }
}

/// Findings in two lists: those of what the run wrote, and those raised in lines that stood in the project `before` it,
/// word for word.
///
/// The second kind is a fault the project had already (or one the new code reaches through old code): it
/// is told, and says little about this run. What has no place counts for the run.
#[must_use]
pub fn by_age(
    found: Vec<Finding>,
    dir: &Path,
    before: &[(String, String)],
) -> (Vec<String>, Vec<String>) {
    let (mut new, mut older) = (Vec::new(), Vec::new());
    for finding in found {
        let untouched = finding.at.as_ref().is_some_and(|(file, line)| {
            let Some((_, old)) = before.iter().find(|(path, _)| path == file) else {
                return false;
            };
            std::fs::read_to_string(dir.join(file))
                .is_ok_and(|now| !changed_lines(old, &now).contains(line))
        });
        let list = if untouched { &mut older } else { &mut new };
        // listed places that are not shown would hide the other kind if the limit were shared; what has no place says
        // something else than any panic does, and is always told
        if list.len() < MOST || finding.at.is_none() {
            list.push(finding.text);
        }
    }
    (new, older)
}

/// The numbers (from 1) of the lines of `new` that are not lines of `old`, going by the longest sequence of lines the
/// two share.
#[must_use]
pub fn changed_lines(old: &str, new: &str) -> BTreeSet<usize> {
    /// Beyond this the two are not lined up: a line then counts as old when its text stood anywhere before.
    const MOST_CELLS: usize = 20_000_000;
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (a, b) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let width = b.len() + 1;
    let cells = (a.len() + 1).saturating_mul(width);
    if cells > MOST_CELLS {
        return (0..b.len())
            .filter(|&j| !a.contains(&b[j]))
            .map(|j| head + j + 1)
            .collect();
    }
    // common[i * width + j]: how many lines a[i..] and b[j..] share in order
    let mut common = vec![0u32; cells];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            common[i * width + j] = if a[i] == b[j] {
                common[(i + 1) * width + j + 1] + 1
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let mut changed = BTreeSet::new();
    let (mut i, mut j) = (0, 0);
    while j < b.len() {
        if i < a.len() && a[i] == b[j] {
            (i, j) = (i + 1, j + 1);
        } else if i < a.len() && common[(i + 1) * width + j] >= common[i * width + j + 1] {
            i += 1;
        } else {
            changed.insert(head + j + 1);
            j += 1;
        }
    }
    changed
}

/// Whether a failed allocation ended the run of the probe, so that calls after it may never have been made.
#[must_use]
pub fn ran_out_of_memory(output: &str) -> bool {
    output.contains("memory allocation of ")
}
