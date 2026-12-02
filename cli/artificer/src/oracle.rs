//! The parity oracle: when a task asks for an equivalent of an existing command (`wc`, `sort`, ...), the real command is the
//! specification.
//!
//! Its `--help` text goes into the task, and the finished program is run next to it on the same example
//! inputs; any difference in stdout or exit status is a gap.
//!
//! Safety: only a short allowlist of ordinary text filters is ever run, always with an emptied environment in a scratch
//! directory, with a time limit, and never with an argument that leaves that directory (absolute paths or `..`). The
//! chat announces it; nothing else on the host is executed.

use crate::cli::Case;
use crate::config::Gate;
use crate::sandbox::{self, Confined};
use quench_core::error::{Context, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// Commands that read their input and print; none installs, deletes or talks to the network.
pub const ALLOWED: &[&str] = &[
    "wc",
    "cat",
    "head",
    "tail",
    "sort",
    "uniq",
    "cut",
    "tr",
    "nl",
    "tac",
    "rev",
    "fold",
    "expand",
    "unexpand",
    "paste",
    "comm",
    "join",
    "basename",
    "dirname",
    "od",
    "base64",
    "md5sum",
    "sha1sum",
    "sha256sum",
    "sha512sum",
    "cksum",
    "fmt",
    "pr",
];

/// Words that say the task wants the behaviour of an existing program.
const CUES: &[&str] = &[
    "equivalent",
    "clone",
    "parity",
    "replicate",
    "replica",
    "compatible",
    "same as",
    "reimplement",
    "re-implement",
    "rewrite",
    "port of",
    "drop-in",
    "behaves like",
    "behave like",
    "behaviour of",
    "behavior of",
    "match the output",
    "identical",
];

/// The allowlisted command the task wants an equivalent of, if it clearly does.
///
/// The name must appear as a command (in backticks, or next to "command", "utility", "tool", "program"), and the task
/// must use a cue such as "equivalent".
#[must_use]
pub fn detect(task: &str) -> Option<String> {
    let lower = task.to_lowercase();
    if !CUES.iter().any(|c| lower.contains(c)) {
        return None;
    }
    let mut best: Option<(usize, &str)> = None;
    for name in ALLOWED {
        let patterns = [
            format!("`{name}`"),
            format!("{name} command"),
            format!("{name} utility"),
            format!("{name} tool"),
            format!("{name} program"),
            format!("command {name}"),
            format!("utility {name}"),
            format!("gnu {name}"),
            format!("unix {name}"),
            format!("posix {name}"),
        ];
        let at = patterns.iter().filter_map(|p| word_find(&lower, p)).min();
        if let Some(at) = at
            && best.is_none_or(|(b, _)| at < b)
        {
            best = Some((at, name));
        }
    }
    best.map(|(_, n)| n.to_string())
}

/// `find` that does not match inside a longer word on the left or right.
fn word_find(text: &str, pat: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = text[from..].find(pat) {
        let at = from + i;
        let before = text[..at].chars().next_back();
        let after = text[at + pat.len()..].chars().next();
        let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() && c != '-' && c != '_');
        if edge(before) && edge(after) {
            return Some(at);
        }
        from = at + pat.len();
    }
    None
}

/// The real program, found on `PATH`; `None` when it is not allowlisted or not installed.
#[must_use]
pub fn resolve(name: &str) -> Option<PathBuf> {
    if !ALLOWED.contains(&name) {
        return None;
    }
    std::env::var_os("PATH")?
        .to_string_lossy()
        .split(':')
        .map(|d| Path::new(d).join(name))
        .find(|p| p.is_file())
}

/// An argument or file name that could leave the scratch directory.
fn escapes(s: &str) -> bool {
    s.starts_with('/') || s.split('/').any(|p| p == "..") || s.contains('\0') || s.starts_with('~')
}

/// Cases that are safe to hand to the real command.
#[must_use]
pub fn safe_cases(cases: &[Case]) -> Vec<Case> {
    cases
        .iter()
        .filter(|c| !c.args.iter().any(|a| escapes(a)) && !c.files.keys().any(|f| escapes(f)))
        .cloned()
        .collect()
}

/// `--help` and `--version` print the program's own name and version: only their exit status can be compared.
fn prints_about_itself(args: &[String]) -> bool {
    args.iter().any(|a| a == "--help" || a == "--version")
}

#[derive(Debug)]
pub struct Outcome {
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub code: i32,
}

/// A command with the bare environment both sides of a comparison get.
fn real(program: &Path, cwd: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.current_dir(cwd)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("LC_ALL", "C.UTF-8");
    cmd
}

/// The program under test: generated code, so it runs confined like all of it.
fn candidate(gate: &Gate, binary: &Path, cwd: &Path) -> Result<Command> {
    if !sandbox::active(gate)? {
        return Ok(real(binary, cwd));
    }
    let binary = binary
        .canonicalize()
        .unwrap_or_else(|_| binary.to_path_buf());
    let mut spec = Confined::new(cwd);
    spec.read.extend(binary.parent().map(Path::to_path_buf));
    spec.env.push(("LC_ALL", "C.UTF-8".into()));
    sandbox::confined(gate, binary, spec)
}

async fn exec(mut command: Command, args: &[String], stdin: &str) -> Result<Outcome> {
    let mut child = command
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("starting a program to compare")?;
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(stdin.as_bytes()).await;
    }
    let out = tokio::time::timeout(Duration::from_secs(10), child.wait_with_output())
        .await
        .context("timed out")??;
    Ok(Outcome {
        stdout: out.stdout,
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        code: out.status.code().unwrap_or(-1),
    })
}

/// What the real command says about itself: `--help` (capped), used as the specification in the task.
pub async fn help_text(program: &Path) -> String {
    let dir = std::env::temp_dir().join(format!("artificer-oracle-help-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let text = match exec(real(program, &dir), &["--help".to_string()], "").await {
        Ok(o) => {
            let mut t = String::from_utf8_lossy(&o.stdout).into_owned();
            if t.trim().is_empty() {
                t = o.stderr;
            }
            t
        }
        Err(_) => String::new(),
    };
    let _ = std::fs::remove_dir_all(&dir);
    text.chars().take(5000).collect()
}

/// Run the real command once, as [`differences`] would, to see what it does. `None` when the case is not safe to run or
/// the command does not finish.
pub async fn observe(reference: &Path, scratch: &Path, case: &Case) -> Option<Outcome> {
    safe_cases(std::slice::from_ref(case)).first()?;
    let _ = std::fs::remove_dir_all(scratch);
    std::fs::create_dir_all(scratch).ok()?;
    for (name, content) in &case.files {
        let path = scratch.join(name);
        std::fs::create_dir_all(path.parent()?).ok()?;
        std::fs::write(path, content).ok()?;
    }
    exec(real(reference, scratch), &case.args, &case.stdin)
        .await
        .ok()
}

fn show(bytes: &[u8]) -> String {
    let t = String::from_utf8_lossy(bytes);
    let cut: String = t.chars().take(160).collect();
    format!(
        "{cut:?}{}",
        if t.chars().count() > 160 { "..." } else { "" }
    )
}

/// Run every case on the real command and on `binary` (each in its own scratch directory, with the same files) and list
/// the differences in stdout and exit status.
///
/// Stderr text may differ (it names the program), but one side printing an
/// error and the other not is a difference. At most five are reported; an empty list means parity on these cases.
pub async fn differences(
    reference: &Path,
    binary: &Path,
    scratch: &Path,
    cases: &[Case],
    gate: &Gate,
) -> Result<Vec<String>> {
    let (ref_dir, bin_dir) = (scratch.join("reference"), scratch.join("ours"));
    for d in [&ref_dir, &bin_dir] {
        let _ = std::fs::remove_dir_all(d);
        std::fs::create_dir_all(d)?;
    }
    let mut found = Vec::new();
    for (n, case) in safe_cases(cases).iter().enumerate() {
        for dir in [&ref_dir, &bin_dir] {
            for (name, content) in &case.files {
                let path = dir.join(name);
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(path, content)?;
            }
        }
        let (Ok(want), Ok(got)) = (
            exec(real(reference, &ref_dir), &case.args, &case.stdin).await,
            exec(candidate(gate, binary, &bin_dir)?, &case.args, &case.stdin).await,
        ) else {
            found.push(format!(
                "case {} {:?}: one of the programs did not finish",
                n + 1,
                case.args
            ));
            continue;
        };
        let label = format!("case {} {:?}", n + 1, case.args);
        if want.code != got.code {
            found.push(format!(
                "{label}: exit code {}, the real command exits {}; our stderr: {:?}, theirs: {:?}",
                got.code,
                want.code,
                got.stderr.trim().chars().take(120).collect::<String>(),
                want.stderr.trim().chars().take(120).collect::<String>()
            ));
        } else if want.stdout != got.stdout && !prints_about_itself(&case.args) {
            found.push(format!(
                "{label}: stdout {} but the real command prints {}",
                show(&got.stdout),
                show(&want.stdout)
            ));
        } else if want.stderr.trim().is_empty() != got.stderr.trim().is_empty() {
            found.push(format!(
                "{label}: stderr differs: ours {:?}, the real command's {:?}",
                got.stderr.trim().chars().take(120).collect::<String>(),
                want.stderr.trim().chars().take(120).collect::<String>()
            ));
        }
        if found.len() >= 5 {
            break;
        }
    }
    Ok(found)
}
