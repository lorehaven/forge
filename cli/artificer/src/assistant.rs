//! The assistant behind the chat: a model that answers a message by using tools, one step at a time.
//!
//! It looks at the directory, reads, searches, changes files, runs a command and remembers something, until it has an
//! answer, or it hands a larger piece of work to the build pipeline.
//!
//! The model does not use the server's tool-call format. Every step is one JSON object that the server constrains to a
//! schema, like the other stages of this program: the tool and its arguments in fixed fields. The fields are numbered
//! because the schema is sent with its keys sorted by name, and the model has to say what it means to do (`s1_tool`)
//! before it fills in the details, and the longest text (`s9_content`) last.
//!
//! What it may do without asking: look, read, search, and change files inside the working directory. It asks before a
//! command that is not on a short list of harmless ones, and before writing a note that outlives the directory. Commands
//! run in the sandbox of `sandbox.rs`. It never uses git.

use crate::chat::{Line, Role, inside};
use crate::config::Gate;
use crate::llm::{Client, Message};
use crate::session::{Places, Scope};
use crate::{repo, sandbox};
use quench_core::error::Result;
use quench_serde::Deserialize;
use quench_serde::{Value, json};
use std::fmt::Write as _;
use std::future::Future;
use std::path::{Path, PathBuf};
use tokio::sync::{mpsc::UnboundedSender, oneshot};

/// What the person's directory looks like to the assistant, and what it may do there.
#[derive(Debug, Clone)]
pub struct Env {
    pub root: PathBuf,
    pub gate: Gate,
    pub places: Places,
    /// The Cargo project the conversation is about, if any.
    pub project: Option<PathBuf>,
    /// A build is running in the directory: the assistant only looks.
    pub busy: bool,
    /// Project outline, what the last run left open, and so on (from the chat).
    pub context: String,
    /// What it may spend on a message (`[assistant]`, with the request budget worked out).
    pub limits: crate::config::Assistant,
}

/// What the assistant shows or asks while it works.
#[derive(Debug)]
pub enum Out {
    Line(Line),
    /// A question for the person; the work waits for the answer.
    Ask {
        question: String,
        reply: oneshot::Sender<bool>,
    },
}

/// How a request ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Reply(String),
    /// Hand this to the build pipeline (the chat asks first, as it always does).
    Build {
        name: String,
        kind: String,
        task: String,
    },
}

/// A finished request: its outcome, and one line for each step taken (for the record).
#[derive(Debug)]
pub struct Done {
    pub outcome: Outcome,
    pub steps: Vec<String>,
}

/// Where the next step comes from: the model, or a script in the tests.
pub trait Brain: Send + Sync {
    fn next(&self, messages: &[Message]) -> impl Future<Output = Result<String>> + Send;
}

impl Brain for Client {
    async fn next(&self, messages: &[Message]) -> Result<String> {
        let schema = action_schema();
        let reply = self
            .with_thinking(false, Some(8000))
            .with_temperature(0.2)
            .chat(messages, Some(("action", &schema)))
            .await?;
        Ok(reply.text)
    }
}

const TOOLS: [&str; 9] = [
    "list", "read", "search", "write", "edit", "run", "remember", "build", "reply",
];

#[must_use]
pub fn action_schema() -> Value {
    let text = |max: u32| json!({ "type": "string", "maxLength": max });
    json!({
        "type": "object",
        "properties": {
            "s1_tool": { "type": "string", "enum": TOOLS },
            "s2_path": text(200),
            "s3_query": text(300),
            "s4_command": text(600),
            "s5_scope": { "type": "string", "enum": ["", "project", "global"] },
            "s6_kind": { "type": "string", "enum": ["", "bin", "lib"] },
            "s7_old": text(6000),
            "s8_new": text(6000),
            "s9_content": text(14000),
        },
        "required": ["s1_tool", "s2_path", "s3_query", "s4_command", "s5_scope", "s6_kind", "s7_old", "s8_new", "s9_content"],
        "additionalProperties": false
    })
}

#[derive(Debug, Default, Deserialize)]
struct Action {
    #[serde(default)]
    s1_tool: String,
    #[serde(default)]
    s2_path: String,
    #[serde(default)]
    s3_query: String,
    #[serde(default)]
    s4_command: String,
    #[serde(default)]
    s5_scope: String,
    #[serde(default)]
    s6_kind: String,
    #[serde(default)]
    s7_old: String,
    #[serde(default)]
    s8_new: String,
    #[serde(default)]
    s9_content: String,
}

const SYSTEM: &str = "You are artificer, a coding assistant that works in the user's current directory on their own machine. \
You help with anything about the code and files there: explaining, finding things, fixing, refactoring, writing small \
pieces, running tests, answering questions. You work in steps. Every reply is ONE JSON object with these fields; fill the \
ones a tool does not use with empty strings:\n\
- s1_tool: what to do now.\n\
- s2_path: a path inside the directory (relative, no `..`).\n\
- s3_query: text to search for, or the first line number to show for `read`.\n\
- s4_command: a shell command.\n\
- s5_scope: `project` or `global` for `remember`.\n\
- s6_kind: `bin` or `lib` for `build`.\n\
- s7_old, s8_new: for `edit`, the exact text to replace and its replacement.\n\
- s9_content: the file text for `write`, the note for `remember`, the task for `build`, the answer for `reply`.\n\
Tools (s1_tool):\n\
- list: the entries of the directory s2_path (default: the working directory).\n\
- read: the file s2_path with line numbers; long files come in parts, ask for the next part with s3_query = line number.\n\
- search: lines that contain s3_query, in the directory or file s2_path (default: everything).\n\
- write: create or replace the file s2_path with s9_content (the whole file).\n\
- edit: in the file s2_path replace the text s7_old, which must occur exactly once, with s8_new. Prefer this to `write` \
for changes to an existing file; copy s7_old exactly from what you read.\n\
- run: run the shell command s4_command in the directory, in a sandbox without network. The person is asked first unless \
the command is a harmless one (listing, reading, `cargo build/check/test/clippy/fmt`).\n\
- remember: keep s9_content as a note for later conversations, for this directory (s5_scope project) or for every \
directory (global). Only when the person asks you to remember something, or states a lasting preference.\n\
- build: hand a LARGER job to the build pipeline, which plans, writes tests first, codes, reviews and reports (Rust only). \
Use it to create a new program or library (s2_path: a short lowercase directory name, s6_kind) or to add a sizeable \
feature to the Cargo project here (s2_path empty). s9_content: the complete task with every detail. Do small edits \
yourself instead. The pipeline's result comes back as the next message.\n\
- reply: the final answer to the person (s9_content). Every request ends with one.\n\
Rules: look before you change (read the file, search for uses). Make the smallest change that does what was asked and say \
what you changed. After changing code, run the tests if the project has any. Never use git, in any form; if asked, say \
you do not. Never claim that something works if you did not check it. Answer in the language the person writes in, \
briefly. If a request is unclear in a way that matters, ask in `reply` instead of guessing.\n\
Everything you read stays in this conversation: do not read a file again unless you changed it since, or the result says \
it was cut or left out. Start changing files as soon as you have read what you need, one file at a time, and read on while \
you work. When the task is clear, do not end with a question: do the work, and answer with `reply` when it is done or when \
something blocks you. Make changes yourself with `edit` and `write`, one file at a time, also when they span several \
files: change a type together with everything that uses it, then run `cargo check --all-targets` and the tests. Use \
`build` only to create a new program or library, or for a sizeable feature whose parts do not depend on each other.";

/// The system message: the rules, the directory, the notes, and what the chat knows about the project.
#[must_use]
pub fn system_prompt(env: &Env) -> String {
    let mut out = SYSTEM.to_string();
    let _ = write!(out, "\n\nWorking directory: {}\n", env.root.display());
    let mut names: Vec<String> = std::fs::read_dir(&env.root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if e.path().is_dir() {
                format!("{name}/")
            } else {
                name
            }
        })
        .filter(|n| !hidden(n.trim_end_matches('/')))
        .collect();
    names.sort();
    names.truncate(60);
    if names.is_empty() {
        out.push_str("The directory is empty.\n");
    } else {
        let _ = writeln!(out, "It holds: {}", names.join(", "));
    }
    out.push_str(&env.places.for_prompt());
    out.push_str(&env.context);
    if env.busy {
        out.push_str("A build is running in this directory right now: you can only look, not change or run anything.\n");
    }
    out
}

/// Entries the assistant does not show or search: what tools and the assistant itself keep there.
fn hidden(name: &str) -> bool {
    matches!(name, "target" | ".git" | ".artificer")
}

/// `rel` inside `root`, with no way out through `..`, an absolute path or a link.
fn resolve(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = rel.trim();
    if rel.is_empty() || rel == "." {
        return Ok(root.to_path_buf());
    }
    let Some(path) = inside(root, rel) else {
        return Err(format!(
            "'{rel}' is outside the working directory; give a relative path without `..`"
        ));
    };
    let mut walk = root.to_path_buf();
    for part in Path::new(rel).components() {
        walk.push(part);
        if walk.is_symlink() {
            return Err(format!(
                "'{rel}' goes through a link; I do not follow links"
            ));
        }
    }
    Ok(path)
}

/// Paths the assistant never writes: version control, and what the tool itself keeps.
fn protected(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root).is_ok_and(|rel| {
        rel.components()
            .next()
            .is_some_and(|c| matches!(c.as_os_str().to_str(), Some(".git" | ".artificer")))
    })
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let head: String = text.chars().take(max).collect();
    format!(
        "{head}\n... (cut: {} more characters)",
        text.chars().count() - max
    )
}

fn tail(text: &str, max: usize) -> String {
    let n = text.chars().count();
    if n <= max {
        return text.to_string();
    }
    let rest: String = text.chars().skip(n - max).collect();
    format!("... (earlier output cut)\n{rest}")
}

fn tool_list(root: &Path, rel: &str) -> String {
    let path = match resolve(root, rel) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if path.is_file() {
        return format!(
            "{rel} is a file ({} bytes); use read",
            path.metadata().map_or(0, |m| m.len())
        );
    }
    let Ok(entries) = std::fs::read_dir(&path) else {
        return format!("there is no directory '{rel}'");
    };
    let mut rows: Vec<String> = entries
        .flatten()
        .filter(|e| !hidden(&e.file_name().to_string_lossy()))
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if e.path().is_dir() {
                format!("{name}/")
            } else {
                format!("{name}  ({} bytes)", e.metadata().map_or(0, |m| m.len()))
            }
        })
        .collect();
    rows.sort();
    if rows.is_empty() {
        "(empty)".to_string()
    } else {
        rows.truncate(200);
        rows.join("\n")
    }
}

#[must_use]
pub fn tool_read(root: &Path, rel: &str, from: &str, result_chars: usize) -> String {
    let path = match resolve(root, rel) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if !path.is_file() {
        return format!("there is no file '{rel}'");
    }
    if path.metadata().is_ok_and(|m| m.len() > 2_000_000) {
        return format!("'{rel}' is larger than 2 MB; search it instead");
    }
    let Ok(text) = std::fs::read_to_string(&path) else {
        return format!("'{rel}' is not text");
    };
    let start: usize = from.trim().parse::<usize>().unwrap_or(1).max(1);
    let lines: Vec<&str> = text.lines().collect();
    let mut out = String::new();
    let mut shown = 0;
    for (i, line) in lines.iter().enumerate().skip(start - 1) {
        let row = format!("{}\t{line}\n", i + 1);
        if out.len() + row.len() > result_chars.saturating_sub(200) && shown > 0 {
            break;
        }
        out.push_str(&row);
        shown += 1;
    }
    if shown == 0 {
        return format!("'{rel}' has {} lines; nothing at line {start}", lines.len());
    }
    let last = start + shown - 1;
    if last < lines.len() {
        let _ = writeln!(
            out,
            "... lines {start}-{last} of {}; read on with s3_query = {}",
            lines.len(),
            last + 1
        );
    }
    out
}

#[must_use]
pub fn tool_search(root: &Path, rel: &str, query: &str) -> String {
    if query.trim().is_empty() {
        return "give the text to look for in s3_query".to_string();
    }
    let scope = match resolve(root, rel) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let needle = query.to_lowercase();
    let mut out = Vec::new();
    let mut more = false;
    'files: for file in repo::walk_files(root) {
        let path = root.join(&file);
        if !path.starts_with(&scope) {
            continue;
        }
        if path.metadata().is_ok_and(|m| m.len() > 1_000_000) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            if line.to_lowercase().contains(&needle) {
                if out.len() == 60 {
                    more = true;
                    break 'files;
                }
                out.push(format!("{file}:{}: {}", i + 1, clip(line.trim(), 160)));
            }
        }
    }
    if out.is_empty() {
        return format!("no line contains '{query}'");
    }
    if more {
        out.push("... more matches; search for something narrower".to_string());
    }
    out.join("\n")
}

#[must_use]
pub fn tool_write(env: &Env, rel: &str, content: &str) -> String {
    if env.busy {
        return "a build is running here; I cannot change files until it ends".to_string();
    }
    let path = match resolve(&env.root, rel) {
        Ok(p) if p != env.root => p,
        Ok(_) => return "give the file's path in s2_path".to_string(),
        Err(e) => return e,
    };
    if protected(&env.root, &path) {
        return format!("'{rel}' is not mine to change");
    }
    if path.is_dir() {
        return format!("'{rel}' is a directory");
    }
    let existed = path.exists();
    if let Some(parent) = path.parent()
        && let Err(e) = std::fs::create_dir_all(parent)
    {
        return format!("could not create the directory of '{rel}': {e}");
    }
    match std::fs::write(&path, content) {
        Ok(()) => format!(
            "{} {rel} ({} lines)",
            if existed { "replaced" } else { "created" },
            content.lines().count()
        ),
        Err(e) => format!("could not write '{rel}': {e}"),
    }
}

#[must_use]
pub fn tool_edit(env: &Env, rel: &str, old: &str, new: &str) -> String {
    if env.busy {
        return "a build is running here; I cannot change files until it ends".to_string();
    }
    let path = match resolve(&env.root, rel) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if protected(&env.root, &path) {
        return format!("'{rel}' is not mine to change");
    }
    let Ok(text) = std::fs::read_to_string(&path) else {
        return format!("there is no text file '{rel}'");
    };
    if old.is_empty() {
        return "s7_old is empty: give the exact text to replace".to_string();
    }
    match text.matches(old).count() {
        0 => format!(
            "the text in s7_old is not in '{rel}'; read the file again and copy the lines exactly"
        ),
        1 => match std::fs::write(&path, text.replacen(old, new, 1)) {
            Ok(()) => format!(
                "changed {rel}: {} lines replaced by {}",
                old.lines().count(),
                new.lines().count()
            ),
            Err(e) => format!("could not write '{rel}': {e}"),
        },
        n => format!(
            "the text in s7_old occurs {n} times in '{rel}'; include more lines around it so that it is unique"
        ),
    }
}

/// Whether a command uses git, in any position.
#[must_use]
pub fn mentions_git(command: &str) -> bool {
    command
        .split(|c: char| c.is_whitespace() || ";&|()`$<>\"'".contains(c))
        .any(|w| w == "git" || w.ends_with("/git"))
}

/// A command that needs no question: a single simple command from a short list, without any shell syntax.
#[must_use]
pub fn is_harmless(command: &str) -> bool {
    // a chain of harmless commands is harmless: `cargo fmt --check && cargo clippy && cargo test`
    let parts = chain(command);
    if parts.len() > 1 {
        return parts.iter().all(|part| is_harmless(part));
    }
    if command.contains([
        '\n', ';', '&', '|', '<', '>', '`', '$', '(', ')', '{', '}', '\\', '*', '?', '~',
    ]) {
        return false;
    }
    let words: Vec<&str> = command.split_whitespace().collect();
    match words.as_slice() {
        [] => false,
        ["cargo", sub, rest @ ..] => {
            ["build", "check", "test", "clippy", "fmt", "doc", "tree", "metadata"].contains(sub)
                // a path or a manifest outside the directory, or a program run by `--`-style options, is not harmless
                && rest.iter().all(|w| !w.contains("..") && !w.starts_with('/') && *w != "--manifest-path" && !w.starts_with("--config"))
        }
        [program, rest @ ..] => {
            [
                "ls", "pwd", "cat", "head", "tail", "wc", "grep", "rg", "diff", "file", "stat",
                "tree",
            ]
            .contains(program)
                && rest.iter().all(|w| {
                    !w.contains("..") && !w.starts_with('/') && !w.starts_with('-')
                        || w.len() <= 4 && w.starts_with('-')
                })
        }
    }
}

/// The commands of a chain joined with `&&`, each trimmed (one command is a chain of one). A chain stops at the first that
/// fails.
#[must_use]
pub fn chain(command: &str) -> Vec<&str> {
    command.split("&&").map(str::trim).collect()
}

pub async fn tool_run(env: &Env, command: &str, out: &UnboundedSender<Out>) -> String {
    let command = command.trim();
    if env.busy {
        return "a build is running here; I cannot run commands until it ends".to_string();
    }
    if command.is_empty() {
        return "give the command in s4_command".to_string();
    }
    if mentions_git(command) {
        return "I never use git, in any form".to_string();
    }
    if let Some(why) = sandbox::missing(&env.gate) {
        return format!("I do not run commands without a sandbox: {why}");
    }
    if !is_harmless(command) {
        let sandboxed = sandbox::active(&env.gate).unwrap_or(false);
        let question = format!(
            "Run `{}` in {}? {}",
            clip(command, 200),
            env.root.display(),
            if sandboxed {
                "It runs in the sandbox: it can write only in this directory and has no network."
            } else {
                "The sandbox is switched off in the configuration."
            }
        );
        if !ask(out, question).await {
            return "the person did not allow this command".to_string();
        }
    }
    let parts = chain(command);
    if parts.len() > 1
        && parts.iter().all(|p| {
            !p.is_empty()
                && !p.contains([
                    '\n', ';', '&', '|', '<', '>', '`', '$', '(', ')', '\\', '"', '\'',
                ])
        })
    {
        // one after the other, each as a command of its own (a cargo command through the sandbox's cargo, which also
        // makes the build directory and the workspace readable), and no further than the first that fails
        let mut shown = String::new();
        for part in parts {
            let (code, text) = run_one(env, part).await;
            let _ = write!(shown, "$ {part}\nexit {code}\n{text}\n");
            if code != "0" {
                break;
            }
        }
        return tail(shown.trim(), env.limits.result_chars.saturating_sub(200));
    }
    let (code, text) = run_one(env, command).await;
    format!("exit {code}\n{text}")
}

/// One command, confined; its exit code (or what went wrong) and its output.
async fn run_one(env: &Env, command: &str) -> (String, String) {
    let secs = env.gate.timeout_secs.clamp(10, 300);
    let words: Vec<String> = command.split_whitespace().map(str::to_string).collect();
    let simple = !command.contains([
        '\n', ';', '&', '|', '<', '>', '`', '$', '(', ')', '{', '}', '\\', '*', '?', '~', '"', '\'',
    ]);
    let started = if simple && words.first().is_some_and(|w| w == "cargo") {
        let dir = env.project.clone().unwrap_or_else(|| env.root.clone());
        sandbox::cargo(&env.gate, &dir, &words[1..]).await
    } else {
        sandbox::confined(&env.gate, "bash", sandbox::Confined::new(&env.root)).map(|mut c| {
            c.args(["-c", command]);
            c
        })
    };
    let cmd = match started {
        Ok(c) => c,
        Err(e) => {
            return (
                "not started".to_string(),
                format!("could not start it: {e:#}"),
            );
        }
    };
    match crate::gate::output_within(cmd, secs).await {
        Err(e) => ("not run".to_string(), format!("could not run it: {e:#}")),
        Ok(None) => (
            "timeout".to_string(),
            format!("stopped after {secs} seconds without finishing"),
        ),
        Ok(Some(o)) => {
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            );
            (
                o.status
                    .code()
                    .map_or_else(|| "by signal".to_string(), |c| c.to_string()),
                tail(text.trim(), env.limits.result_chars.saturating_sub(200)),
            )
        }
    }
}

/// Ask the person; no answer (the front end went away) counts as no.
async fn ask(out: &UnboundedSender<Out>, question: String) -> bool {
    let (reply, answer) = oneshot::channel();
    if out.send(Out::Ask { question, reply }).is_err() {
        return false;
    }
    answer.await.unwrap_or(false)
}

async fn tool_remember(env: &Env, scope: &str, text: &str, out: &UnboundedSender<Out>) -> String {
    let scope = if scope == "global" {
        Scope::Global
    } else {
        Scope::Project
    };
    if text.trim().is_empty() {
        return "give the note in s9_content".to_string();
    }
    if scope == Scope::Global {
        let place = env
            .places
            .path(Scope::Global)
            .map_or(String::new(), |p| p.display().to_string());
        if !ask(
            out,
            format!(
                "Save this note for every project, in {place}?\n{}",
                clip(text.trim(), 300)
            ),
        )
        .await
        {
            return "the person did not allow a global note".to_string();
        }
    }
    match env.places.add(scope, text) {
        Ok(true) => format!("noted ({})", scope.word()),
        Ok(false) => "that note exists already".to_string(),
        Err(e) => format!("could not save the note: {e:#}"),
    }
}

fn line(out: &UnboundedSender<Out>, text: String) {
    let _ = out.send(Out::Line(Line {
        role: Role::Note,
        text,
    }));
}

/// What a step did, in a few words (for the screen and the record).
fn describe(a: &Action) -> String {
    let arg = match a.s1_tool.as_str() {
        "search" => format!(
            "{:?}{}",
            a.s3_query,
            if a.s2_path.is_empty() {
                String::new()
            } else {
                format!(" in {}", a.s2_path)
            }
        ),
        "run" => clip(&a.s4_command, 100),
        "remember" | "build" => clip(&a.s9_content, 80),
        "write" => format!("{} ({} lines)", a.s2_path, a.s9_content.lines().count()),
        _ => a.s2_path.clone(),
    };
    format!("{} {arg}", a.s1_tool).trim().to_string()
}

/// Keep a request within the budget: the oldest tool results go first, as a short stub.
fn trim(messages: &mut [Message], budget: usize) {
    let size = |m: &[Message]| m.iter().map(|x| x.content.len()).sum::<usize>();
    let keep_from = messages.len().saturating_sub(6);
    for i in 1..keep_from {
        if size(messages) <= budget {
            return;
        }
        if messages[i].role == "user" && messages[i].content.starts_with("Result of ") {
            let head: String = messages[i]
                .content
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(80)
                .collect();
            messages[i].content = format!("{head}\n(the result is left out to save room)");
        }
    }
}

/// Answer one message of the person: `history` is the conversation so far (user and assistant messages), `message` the
/// new one. Steps are shown through `out` as they happen.
#[allow(clippy::too_many_lines)]
pub async fn answer(
    brain: &impl Brain,
    env: &Env,
    history: &[Message],
    message: &str,
    out: &UnboundedSender<Out>,
) -> Result<Done> {
    let mut messages = vec![Message::system(system_prompt(env))];
    messages.extend(history.iter().cloned());
    messages.push(Message::user(message));
    let mut steps = Vec::new();
    let mut bad = 0;
    let mut looked = 0;
    for step in 0..env.limits.max_steps {
        trim(&mut messages, env.limits.budget_chars);
        let raw = brain.next(&messages).await?;
        let action: Action = match quench_serde::json::from_str(&raw) {
            Ok(a) => a,
            Err(e) => {
                bad += 1;
                if bad > 2 {
                    return Ok(Done {
                        outcome: Outcome::Reply(
                            "I could not form a usable step; please say it again, shorter.".into(),
                        ),
                        steps,
                    });
                }
                messages.push(Message::assistant(clip(&raw, 400)));
                messages.push(Message::user(format!(
                    "That was not a valid step ({e}). Answer with one JSON object."
                )));
                continue;
            }
        };
        let tool = action.s1_tool.as_str();
        match tool {
            "reply" => {
                return Ok(Done {
                    outcome: Outcome::Reply(action.s9_content.trim().to_string()),
                    steps,
                });
            }
            "build" => {
                if env.busy {
                    messages.push(Message::assistant(raw));
                    messages.push(Message::user(
                        "Result of build:\na build is already running here; wait for it.",
                    ));
                    continue;
                }
                if action.s9_content.trim().is_empty() {
                    messages.push(Message::assistant(raw));
                    messages.push(Message::user(
                        "Result of build:\ns9_content is empty: give the complete task.",
                    ));
                    continue;
                }
                steps.push(describe(&action));
                return Ok(Done {
                    outcome: Outcome::Build {
                        name: action.s2_path.trim().to_string(),
                        kind: action.s6_kind.clone(),
                        task: action.s9_content.trim().to_string(),
                    },
                    steps,
                });
            }
            _ => {}
        }
        let what = describe(&action);
        line(out, format!("· {what}"));
        steps.push(what);
        let looking = matches!(tool, "list" | "read" | "search");
        let limit = env.limits.explore_steps;
        let result = if looking && limit > 0 && looked >= limit {
            format!(
                "You have looked at {looked} things in a row without changing anything: that is enough. Act now: call `build` with the complete task (s2_path empty) if it spans several files or needs new tests, or `edit` / `write` to change a file."
            )
        } else {
            looked = if looking { looked + 1 } else { 0 };
            match tool {
                "list" => tool_list(&env.root, &action.s2_path),
                "read" => tool_read(
                    &env.root,
                    &action.s2_path,
                    &action.s3_query,
                    env.limits.result_chars,
                ),
                "search" => tool_search(&env.root, &action.s2_path, &action.s3_query),
                "write" => tool_write(env, &action.s2_path, &action.s9_content),
                "edit" => tool_edit(env, &action.s2_path, &action.s7_old, &action.s8_new),
                "run" => tool_run(env, &action.s4_command, out).await,
                "remember" => tool_remember(env, &action.s5_scope, &action.s9_content, out).await,
                other => format!(
                    "there is no tool '{other}'; use one of: {}",
                    TOOLS.join(", ")
                ),
            }
        };
        if matches!(tool, "write" | "edit" | "run" | "remember") {
            line(
                out,
                format!("  {}", clip(result.lines().next().unwrap_or(""), 120)),
            );
        }
        messages.push(Message::assistant(raw));
        messages.push(Message::user(format!(
            "Result of {tool}:\n{}",
            clip(&result, env.limits.result_chars)
        )));
        if step + 1 == env.limits.max_steps.saturating_sub(1) {
            messages.push(Message::user("You have one step left: answer with `reply` now, with what you found and what is still open."));
        }
    }
    Ok(Done {
        outcome: Outcome::Reply(
            "I used all my steps on this without reaching an answer. Tell me where to go on."
                .into(),
        ),
        steps,
    })
}
