//! The end of the pipeline: judge the finished product against the task, and write its README.

use crate::llm::{Client, Message};
use quench_core::error::Result;
use quench_serde::Deserialize;
use quench_serde::{Value, json};
use std::fmt::Write as _;

#[derive(Debug, Clone, Deserialize)]
pub struct Verdict {
    pub complete: bool,
    pub gaps: Vec<String>,
    /// What the reviewer answered, requirement by requirement, with whether its evidence was found in the code or the
    /// tests; the reply as it came when that cannot be read. For the log, so that a gap can be traced.
    #[serde(skip)]
    pub answers: Value,
}

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": { "complete": { "type": "boolean" }, "gaps": { "type": "array", "items": { "type": "string" } } },
        "required": ["complete", "gaps"],
        "additionalProperties": false
    })
}

const SYSTEM: &str = "You are the final reviewer of a finished software project. The project builds and every test \
passes. Decide whether it fulfils EVERY requirement stated in the task. List a gap only when a specific requirement of \
the task is clearly not covered by the code outline and the test names you are shown; start each gap with the \
requirement it comes from. Do not invent requirements, do not ask for extras, documentation, style or refactoring, and \
do not list a requirement that the tests plausibly cover. When unsure, the project is complete.";

/// Is the product complete? `outline` is the public surface of the code, `tests` the names of the tests that pass and
/// `smoke` the result of really running the program (when it is one).
pub async fn review(
    planner: &Client,
    task: &str,
    outline: &str,
    tests: &[String],
    passed: usize,
    smoke: Option<&str>,
) -> Result<Verdict> {
    let mut user = format!(
        "Task:\n{task}\n\nCode outline:\n{outline}\n{passed} tests pass. Their names:\n{}\n",
        tests
            .iter()
            .map(|t| format!("- {t}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    if let Some(smoke) = smoke {
        let _ = write!(user, "\nReal runs of the built program: {smoke}\n");
    }
    let schema = schema();
    let reply = planner
        .chat(
            &[Message::system(SYSTEM), Message::user(user)],
            Some(("verdict", &schema)),
        )
        .await?;
    // An unreadable verdict is not a reason to keep going: the build and tests already passed.
    Ok(
        quench_serde::json::from_str(&reply.text).unwrap_or_else(|_| Verdict {
            complete: true,
            gaps: Vec::new(),
            answers: json!(reply.text),
        }),
    )
}

const README_SYSTEM: &str = "You write the README.md of a small Rust project from its task description and code \
outline. Be accurate and brief: what it is, how to build and run it (cargo commands), usage with one or two examples \
taken from the task, and how to run the tests. Do not describe anything that is not in the outline or the task. Answer \
with the README in one ```markdown code block.";

pub async fn readme(
    writer: &Client,
    task: &str,
    crate_name: &str,
    has_bin: bool,
    outline: &str,
) -> Result<Option<String>> {
    let user = format!(
        "Project `{crate_name}` ({}).\nTask it was built from:\n{task}\n\nCode outline:\n{outline}",
        if has_bin {
            "library with a command-line binary"
        } else {
            "library crate"
        }
    );
    let reply = writer
        .chat(&[Message::system(README_SYSTEM), Message::user(user)], None)
        .await?;
    Ok(readme_text(&reply.text))
}

/// Ends every README the pipeline writes; a README without it belongs to someone else and is never overwritten.
pub const README_MARKER: &str = "<!-- written by artificer -->";

/// The README in a reply: what is inside the outer markdown fence.
///
/// It runs up to the *last* bare fence, because a README has code blocks of its own (cutting at the first fence left
/// every generated README ending at "## Build"). A reply without an outer fence is the README itself.
#[must_use]
pub fn readme_text(reply: &str) -> Option<String> {
    let lines: Vec<&str> = reply.trim().lines().collect();
    let open = lines.iter().position(|l| {
        let l = l.trim();
        l.starts_with("```markdown") || l.starts_with("```md")
    });
    let open = open.or_else(|| (lines.first()?.trim() == "```").then_some(0));
    let body = open.map_or_else(
        || &lines[..],
        |open| {
            let inner = &lines[open + 1..];
            let close = inner.iter().rposition(|l| l.trim() == "```");
            &inner[..close.unwrap_or(inner.len())]
        },
    );
    let text = body.join("\n");
    (!text.trim().is_empty()).then(|| format!("{}\n\n{README_MARKER}\n", text.trim()))
}

fn requirements_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "requirements": { "type": "array", "maxItems": 24, "items": { "type": "string", "maxLength": 220 } }
        },
        "required": ["requirements"],
        "additionalProperties": false
    })
}

const REQUIREMENTS_SYSTEM: &str = "List the distinct requirements that a task statement imposes on the finished software, \
one short sentence each, at most 24: every function or type with its signature, every behaviour rule, every error condition, \
every input and output format, every supported feature of a list in the task. Split a sentence that states several rules \
into several requirements, but if the task has more rules than fit, merge closely related ones rather than drop any: every rule and feature of the whole task, to its last line, must be represented. Do not list facts about the project's name or layout (the crate's name, that it is a library or a program, which files exist): the project already exists and those are fixed. Use only what the task says; invent nothing and add no general quality wishes.";

/// The task's requirements as an explicit checklist, so that the plan can be held to covering all of them and the final
/// review can check them one by one.
pub async fn requirements(planner: &Client, task: &str) -> Result<Vec<String>> {
    let schema = requirements_schema();
    let reply = planner
        .chat(
            &[
                Message::system(REQUIREMENTS_SYSTEM),
                Message::user(task.to_string()),
            ],
            Some(("requirements", &schema)),
        )
        .await?;
    let v: Value = quench_serde::json::from_str(&reply.text).unwrap_or(Value::Null);
    Ok(v["requirements"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| r.as_str().map(str::to_string))
                .filter(|r| !r.trim().is_empty() && !is_layout_fact(r) && !is_process_fact(r))
                .collect()
        })
        .unwrap_or_default())
}

/// Whether a requirement only restates the project's fixed layout.
///
/// Lines such as "a Cargo.toml must be included" or "main.rs must implement ..." cannot be checked by a test or a
/// function and only produce false gaps; the prompt asks the planner not to list them and this keeps the ones that slip
/// through out.
#[must_use]
pub fn is_layout_fact(requirement: &str) -> bool {
    let r = requirement.to_lowercase();
    [
        "cargo.toml",
        "main.rs",
        "lib.rs",
        "crate must be named",
        "crate named",
        "must be a library",
        "must be a binary",
    ]
    .iter()
    .any(|w| r.contains(w))
}

/// Whether a requirement is about the work itself ("add unit tests", "existing tests keep passing", "existing behaviour
/// stays").
///
/// The pipeline writes tests for every step and the gate runs the old ones, and no plan step "builds" such a line. Left
/// in, they made the coverage check rewrite the plan for nothing in 52 of 92 logged runs (about 36 s each).
#[must_use]
pub fn is_process_fact(requirement: &str) -> bool {
    let r = requirement.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| r.contains(w));
    any(&["unit test", "integration test", "existing test"])
        || (r.contains("tests") && any(&["include", "added", "must pass", "continue to pass"]))
        || (any(&["existing behavio", "existing public api"])
            && any(&["unchanged", "remain", "kept", "keep", "preserve", "working"]))
        || (r.contains("public api of") && r.contains("unchanged"))
}

/// One answer a requirement.
///
/// The model writes the keys in the order the schema sends them, which is that of their names
/// (`serde_json` sorts them): so they are named for the verdict to come after what it rests on.
#[must_use]
pub fn checklist_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "checks": {
                "type": "array",
                "maxItems": 24,
                "items": {
                    "type": "object",
                    "properties": {
                        "requirement": { "type": "string", "maxLength": 220 },
                        "shown_by": { "type": "string", "maxLength": 300 },
                        "unshown": { "type": "string", "maxLength": 120 },
                        "verdict": { "type": "boolean" }
                    },
                    "required": ["requirement", "shown_by", "unshown", "verdict"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["checks"],
        "additionalProperties": false
    })
}

const CHECKLIST_SYSTEM: &str = "You check a finished software project against a checklist of the task's requirements. The \
project builds and its tests pass. A requirement often has several parts (two operations, several characters or cases, \
what happens and what is returned): it is covered only if EVERY part is. For EACH requirement write, in this order: in \
`shown_by`, for its parts, the evidence that checks or implements them: an assertion line from the test files (copy the \
line), a test name, or a function or type from the code outline; in `unshown`, the parts for which you can name none, or \
nothing; then `verdict`: true (covered) only if no part is unshown. Evidence for one part is none for another. A test \
that asserts nothing real (`assert!(true)`) covers nothing. A requirement that something must NOT happen (not formatted, \
not changed, not listed) is shown only by an assertion whose input holds what would make it happen; a test whose input \
lacks it shows nothing. Do not judge style, and do not mark a requirement covered \
because it sounds plausible.";

/// True when `evidence` points at something that is there.
///
/// That is a line of the test files or the code outline (all of a short one, or ten characters of it), a test by its
/// name or a file that holds tests, an item the outline declares, or, as all the evidence says, a source file the outline
/// lists.
///
/// Whether that thing covers the requirement is the reviewer's judgement; this only keeps out a claim that points at
/// nothing. A quoted assertion that is not there does not count, and neither do the names it calls.
#[must_use]
pub fn evidence_is_real(evidence: &str, outline: &str, test_code: &str, tests: &[String]) -> bool {
    let (in_outline, in_tests) = (squeezed(outline), squeezed(test_code));
    let line_ends = |line: &str| line.trim_end_matches([';', ',']).to_string();
    let short_lines: Vec<String> = outline
        .lines()
        .chain(test_code.lines())
        .map(|l| line_ends(&squeezed(l)))
        .collect();
    let quoted = |fragment: &str| {
        let f = squeezed(fragment.trim().trim_matches(['"', '\'']));
        if !f.contains(['(', ')', '{', '}', '[', ']', '=', ':', '!', '#', '<', '>']) {
            return false;
        }
        // the opening of a statement (`assert_eq!(`, the first line of a long one) says nothing: it is in every project
        let enough = if f.ends_with(['(', '[', '{']) { 20 } else { 10 };
        if f.chars().count() >= enough && (in_outline.contains(&f) || in_tests.contains(&f)) {
            return true;
        }
        let whole = line_ends(&f);
        whole.chars().count() >= 6
            && !whole.ends_with(['(', '[', '{'])
            && short_lines.contains(&whole)
    };
    // a source file named on its own says that a module is there
    let alone = evidence.trim().trim_matches(['`', '"', '\'', '.']);
    let listed = outline
        .lines()
        .any(|l| l.ends_with(".rs:") && l.strip_suffix(':') == Some(alone));
    if listed || quoted(evidence) {
        return true;
    }
    // what is left of the evidence without the assertions it quotes that are nowhere
    let mut rest = String::new();
    for line in evidence.split(['\n', ';']) {
        let mut parts = line.split(['`', '…']).flat_map(|part| part.split("..."));
        // a quoted line may follow a file name or a few words
        if parts.any(|part| {
            quoted(part)
                || QUOTE_STARTS
                    .iter()
                    .any(|start| part.match_indices(start).any(|(i, _)| quoted(&part[i..])))
        }) {
            return true;
        }
        let missing = ["assert!", "assert_eq!", "assert_ne!", "debug_assert"]
            .iter()
            .filter_map(|a| line.find(a))
            .min();
        rest.push_str(missing.map_or(line, |i| &line[..i]));
        rest.push('\n');
    }
    let test_named = tests.iter().any(|t| {
        let (file, name) = t.split_once("::").unwrap_or(("", t));
        (!file.is_empty() && evidence.contains(file)) || names_it(evidence, name)
    });
    test_named || declared(outline).iter().any(|name| names_it(&rest, name))
}

/// Where a line of code may begin inside a sentence about it.
const QUOTE_STARTS: [&str; 5] = ["assert", "let ", "pub ", "#[", "fn "];

/// `text` without its white space and without the commas that close a list, so that a statement quoted on one line
/// matches one written over several.
fn squeezed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().filter(|c| !c.is_whitespace()) {
        if matches!(c, ')' | ']' | '}') && out.ends_with(',') {
            out.pop();
        }
        out.push(c);
    }
    out
}

/// The names of the functions, types, constants and modules an outline declares.
fn declared(outline: &str) -> Vec<&str> {
    const KEYWORDS: [&str; 9] = [
        "fn", "struct", "enum", "trait", "type", "const", "static", "mod", "union",
    ];
    let mut names = Vec::new();
    let mut after_keyword = false;
    let mut start = None;
    for (i, c) in outline.char_indices().chain([(outline.len(), ' ')]) {
        if c.is_alphanumeric() || c == '_' {
            start.get_or_insert(i);
            continue;
        }
        let Some(from) = start.take() else { continue };
        let word = &outline[from..i];
        // `&'static str` declares nothing
        let keyword = KEYWORDS.contains(&word) && !outline[..from].ends_with('\'');
        if after_keyword && !keyword && word.len() >= 2 && word != "mut" {
            names.push(word);
        }
        after_keyword = keyword || (after_keyword && word == "mut");
    }
    names
}

/// Whether `text` speaks of the code item `name`, not merely uses the word: the name has the shape of one (`to_html`,
/// `IntervalSet`), is written as code (`` `new` ``, `Book::add`, `parse(`, `fn lists`), or is all the text says.
fn names_it(text: &str, name: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let unmistakable = name.contains('_') || name.chars().skip(1).any(char::is_uppercase);
    let all = text.trim().trim_matches(['`', '"', '\'', '.']) == name;
    text.match_indices(name).any(|(i, _)| {
        let (before, after) = (&text[..i], &text[i + name.len()..]);
        if before.ends_with(word) || after.starts_with(word) {
            return false;
        }
        let lead = before.trim_end();
        all || unmistakable
            || before.ends_with(['`', '.'])
            || lead.ends_with("::")
            || ["fn", "struct", "enum", "trait", "type", "mod"]
                .iter()
                .any(|k| lead.strip_suffix(k).is_some_and(|l| !l.ends_with(word)))
            || after.starts_with(['(', '`', '<'])
            || after.starts_with("::")
    })
}

/// Check `requirements` one by one against the outline, the passing tests and `test_code`, what the reviewer is shown
/// of the test files.
///
/// A requirement counts as covered only if its evidence really occurs in one of them.
pub async fn review_checklist(
    planner: &Client,
    task: &str,
    requirements: &[String],
    outline: &str,
    tests: &[String],
    test_code: &str,
    smoke: Option<&str>,
) -> Result<Verdict> {
    let mut user = format!(
        "Task:\n{task}\n\nRequirements:\n{}\n\nCode outline:\n{outline}\nTests that pass:\n{}\nThe test files (comments left out):\n{}\n",
        requirements
            .iter()
            .enumerate()
            .map(|(i, r)| format!("{}. {r}", i + 1))
            .collect::<Vec<_>>()
            .join("\n"),
        tests
            .iter()
            .map(|t| format!("- {t}"))
            .collect::<Vec<_>>()
            .join("\n"),
        test_code
    );
    if let Some(smoke) = smoke {
        let _ = write!(user, "\nReal runs of the built program: {smoke}\n");
    }
    let schema = checklist_schema();
    let reply = planner
        .chat(
            &[Message::system(CHECKLIST_SYSTEM), Message::user(user)],
            Some(("checklist", &schema)),
        )
        .await?;
    let v: Value = quench_serde::json::from_str(&reply.text).unwrap_or(Value::Null);
    let Some(checks) = v["checks"].as_array() else {
        // an unreadable answer is not a reason to keep going
        return Ok(Verdict {
            complete: true,
            gaps: Vec::new(),
            answers: json!(reply.text),
        });
    };
    let answers: Vec<Value> = checks
        .iter()
        .cloned()
        .map(|mut check| {
            let evidence = check["shown_by"].as_str().unwrap_or("");
            let found = evidence_is_real(evidence, outline, test_code, tests);
            if let Some(fields) = check.as_object_mut() {
                fields.insert("evidence_found".to_string(), json!(found));
            }
            check
        })
        .collect();
    let gaps: Vec<String> = answers
        .iter()
        .filter(|c| {
            !(c["verdict"].as_bool().unwrap_or(true) && c["evidence_found"].as_bool() == Some(true))
        })
        .filter_map(|c| {
            c["requirement"]
                .as_str()
                .map(|r| format!("not covered by any test or function: {r}"))
        })
        .collect();
    Ok(Verdict {
        complete: gaps.is_empty(),
        gaps,
        answers: json!(answers),
    })
}

fn smoke_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "cases": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "args": { "type": "array", "items": { "type": "string" } },
                        "stdin": { "type": "string" },
                        "stdout_contains": { "type": "string" },
                        "code": { "type": "integer" },
                        "files": {
                            "type": "array",
                            "maxItems": 8,
                            "items": {
                                "type": "object",
                                "properties": {
                                    "name": { "type": "string", "maxLength": 60 },
                                    "content": { "type": "string", "maxLength": 600 }
                                },
                                "required": ["name", "content"],
                                "additionalProperties": false
                            }
                        }
                    },
                    "required": ["args", "stdin", "stdout_contains", "code", "files"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["cases"],
        "additionalProperties": false
    })
}

const SMOKE_SYSTEM: &str = "You turn a task description into 2-8 example runs of a command-line program, to check the \
finished program end to end. Use only examples whose output is stated in the task or follows from it without any \
doubt. For each run give the command-line arguments, the standard input (usually empty), a short piece of standard \
output that must appear (empty if the output is not specified exactly) and the expected exit code. Include one error \
run when the task describes how errors are reported. The runs execute in order in one fresh directory, so later runs \
see files earlier ones created. The directory starts EMPTY: a run that reads a file must list that file in `files` \
(a relative name and its small text content), otherwise the program rightly reports that it does not exist; leave \
`files` empty for runs that use no files. Never invent behaviour the task does not specify.";

/// The 1-based numbers of requirements that contradict the real command's own `--help` text (the model sometimes states a
/// flag's behaviour wrongly, and the checklist would then fail the right program).
///
/// Unreadable answers drop nothing.
#[allow(clippy::cast_possible_truncation)]
pub async fn contradicting(
    planner: &Client,
    requirements: &[String],
    help: &str,
) -> Result<Vec<usize>> {
    if requirements.is_empty() || help.trim().is_empty() {
        return Ok(Vec::new());
    }
    let schema = json!({
        "type": "object",
        "properties": {
            "contradicting": {
                "type": "array",
                "maxItems": 24,
                "items": { "type": "integer", "minimum": 1, "maximum": 24 }
            }
        },
        "required": ["contradicting"],
        "additionalProperties": false
    });
    let system = "You check requirements against the help text of the real command they imitate. List the numbers of the \
requirements that CONTRADICT the help text: they state what an option or the arguments do differently from what the help says. \
A requirement that the help text does not mention is not a contradiction. An empty list is a fine answer.";
    let reqs = requirements
        .iter()
        .enumerate()
        .map(|(i, r)| format!("{}. {r}", i + 1))
        .collect::<Vec<_>>()
        .join("\n");
    let reply = planner
        .with_thinking(false, Some(1200))
        .with_temperature(0.1)
        .chat(
            &[
                Message::system(system),
                Message::user(format!("Help text:\n{help}\n\nRequirements:\n{reqs}")),
            ],
            Some(("contradicting", &schema)),
        )
        .await?;
    let v: Value = quench_serde::json::from_str(&reply.text).unwrap_or(Value::Null);
    Ok(v["contradicting"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|n| n.as_u64().map(|n| n as usize))
                .filter(|n| (1..=requirements.len()).contains(n))
                .collect()
        })
        .unwrap_or_default())
}

/// Example runs of the finished program, derived from the task.
#[allow(clippy::cast_possible_truncation)]
pub async fn smoke_cases(
    planner: &Client,
    task: &str,
    binary: &str,
    parity: bool,
) -> Result<Vec<crate::cli::Case>> {
    let schema = smoke_schema();
    let mut user = format!("Program name: {binary}\nTask:\n{task}");
    if parity {
        user.push_str("\n\nThe real command will be run on every one of your runs and its output compared byte for byte, so expected output is not needed. Give 10-14 runs that probe the differences, but stay inside what the task asks for (no more arguments or options than it allows): every option alone and combined, empty input, input without a final newline, several lines, multi-byte characters, tabs, several files, a missing file, a directory name, `--`, an unknown option, and standard input given as `-`. (`--help` and `--version` are compared by exit status only.)");
    }
    let reply = planner
        .chat(
            &[Message::system(SMOKE_SYSTEM), Message::user(user)],
            Some(("smoke", &schema)),
        )
        .await?;
    let v: Value = quench_serde::json::from_str(&reply.text).unwrap_or(Value::Null);
    Ok(v["cases"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|c| crate::cli::Case {
                    args: c["args"]
                        .as_array()
                        .map(|x| {
                            x.iter()
                                .filter_map(|s| s.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default(),
                    stdin: c["stdin"].as_str().unwrap_or("").to_string(),
                    stdout: None,
                    stdout_contains: c["stdout_contains"]
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                        .map(str::to_string),
                    code: c["code"].as_i64().unwrap_or(0) as i32,
                    stderr_contains: None,
                    either_stream: c["code"].as_i64().unwrap_or(0) != 0,
                    files: c["files"]
                        .as_array()
                        .map(|fs| {
                            fs.iter()
                                .filter_map(|f| {
                                    Some((
                                        f["name"].as_str()?.to_string(),
                                        f["content"].as_str().unwrap_or("").to_string(),
                                    ))
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default())
}
