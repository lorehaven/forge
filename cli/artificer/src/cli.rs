//! Running a finished command-line program against expected behaviour. Shared by the eval's acceptance checks and the
//! pipeline's smoke run.

use crate::config::Gate;
use crate::sandbox::{self, Confined};
use quench_core::error::{Context, Result};
use quench_serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

/// One invocation of the program. Cases run in order in one directory, so later ones see the files earlier ones left.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Case {
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub stdin: String,
    /// Expected stdout (trailing whitespace ignored).
    pub stdout: Option<String>,
    /// Text that must appear somewhere in stdout.
    pub stdout_contains: Option<String>,
    #[serde(default)]
    pub code: i32,
    pub stderr_contains: Option<String>,
    /// Files (relative name -> content) written into the working directory before the case runs, for programs that read
    /// files: a case can only use files it lists, or ones an earlier case left behind. A file the program has written
    /// itself is not replaced (see [`Written`]).
    #[serde(default)]
    pub files: std::collections::BTreeMap<String, String>,
    /// `stdout_contains` may also appear on stderr. For example runs a model made up that expect a failure: it can only
    /// name text on stdout, and error and usage messages belong on stderr. Task files cannot set it.
    #[serde(skip)]
    pub either_stream: bool,
}

/// The files named by cases that the program has since created, changed or removed itself. They hold what it stored: no
/// later case writes over them.
#[derive(Debug, Default)]
pub struct Written(BTreeSet<String>);

/// What is at a file's name, to tell whether a run of the program touched it.
#[derive(PartialEq)]
enum Seen {
    Nothing,
    /// The length and (the start of) the content.
    File(u64, Vec<u8>),
    /// A directory, a link or anything else.
    Other,
}

/// Whether the way from `cwd` to `name` leads through a link. Only the program can have put it there, and writing
/// through it could change a file outside the directory.
fn through_a_link(cwd: &Path, name: &str) -> bool {
    let mut path = cwd.to_path_buf();
    Path::new(name).components().any(|part| {
        path.push(part);
        path.is_symlink()
    })
}

fn seen(cwd: &Path, name: &str) -> Seen {
    if through_a_link(cwd, name) {
        return Seen::Other;
    }
    let path = cwd.join(name);
    match std::fs::symlink_metadata(&path) {
        Err(_) => Seen::Nothing,
        Ok(meta) if meta.is_file() => {
            let mut start = Vec::new();
            let _ = std::fs::File::open(&path).map(|f| f.take(1 << 20).read_to_end(&mut start));
            Seen::File(meta.len(), start)
        }
        Ok(_) => Seen::Other,
    }
}

/// The state of every file any of the cases names, before a run.
fn look<'a>(cwd: &Path, cases: &'a [Case]) -> Vec<(&'a str, Seen)> {
    let names: BTreeSet<&str> = cases
        .iter()
        .flat_map(|c| c.files.keys().map(String::as_str))
        .filter(|name| crate::edits::safe_path(name).is_ok())
        .collect();
    names.into_iter().map(|n| (n, seen(cwd, n))).collect()
}

impl Written {
    /// After a run: whatever differs from `before` is the program's.
    fn note(&mut self, cwd: &Path, before: Vec<(&str, Seen)>) {
        for (name, was) in before {
            if seen(cwd, name) != was {
                self.0.insert(name.to_string());
            }
        }
    }

    /// Write an input file of a case, unless the program has made that name its own.
    fn lay_out(&self, cwd: &Path, name: &str, content: &str) -> std::io::Result<()> {
        if self.0.contains(name) || through_a_link(cwd, name) {
            return Ok(());
        }
        let path = cwd.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, content)
    }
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

/// The built program as a command in `cwd`, confined like everything else that runs generated code.
fn program(gate: &Gate, binary: &Path, cwd: &Path) -> Result<tokio::process::Command> {
    let mut spec = Confined::new(cwd);
    if let Some(dir) = binary.parent().filter(|d| !d.as_os_str().is_empty()) {
        spec.read.push(dir.to_path_buf());
    }
    // the path must mean the same from inside `cwd`
    let binary = binary
        .canonicalize()
        .unwrap_or_else(|_| binary.to_path_buf());
    sandbox::confined(gate, binary, spec)
}

/// Run the cases in order against `binary` with `cwd` as the working directory. `Ok(None)` when all match, otherwise a
/// description of the first mismatch.
pub async fn run_cases(
    binary: &Path,
    cwd: &Path,
    cases: &[Case],
    gate: &Gate,
) -> Result<Option<String>> {
    run_cases_noting(binary, cwd, cases, gate, &mut Written::default()).await
}

/// [`run_cases`], leaving in `written` which files the program made its own, for further runs in the same directory.
pub async fn run_cases_noting(
    binary: &Path,
    cwd: &Path,
    cases: &[Case],
    gate: &Gate,
    written: &mut Written,
) -> Result<Option<String>> {
    std::fs::create_dir_all(cwd)?;
    for (n, case) in cases.iter().enumerate() {
        for (name, content) in &case.files {
            // names come from a model: keep them inside the working directory
            if crate::edits::safe_path(name).is_err() {
                return Ok(Some(format!(
                    "case {} {:?}: input file name `{name}` is not allowed",
                    n + 1,
                    case.args
                )));
            }
            written.lay_out(cwd, name, content)?;
        }
        let before = look(cwd, cases);
        let mut child = program(gate, binary, cwd)?
            .args(&case.args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("starting {}", binary.display()))?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(case.stdin.as_bytes()).await;
        }
        let output =
            match tokio::time::timeout(Duration::from_secs(10), child.wait_with_output()).await {
                Ok(result) => result?,
                Err(_) => return Ok(Some(format!("case {} {:?}: timed out", n + 1, case.args))),
            };
        written.note(cwd, before);
        let out = String::from_utf8_lossy(&output.stdout);
        let err = String::from_utf8_lossy(&output.stderr);
        let code = output.status.code().unwrap_or(-1);
        let label = format!("case {} {:?}", n + 1, case.args);
        if code != case.code {
            return Ok(Some(format!(
                "{label}: exit code {code}, expected {}; stderr: {}",
                case.code,
                tail(&err, 200)
            )));
        }
        if let Some(want) = &case.stdout
            && out.trim_end() != want.trim_end()
        {
            return Ok(Some(format!(
                "{label}: stdout {:?}, expected {:?}",
                out.trim_end(),
                want.trim_end()
            )));
        }
        if let Some(needle) = &case.stdout_contains
            && !out.contains(needle.as_str())
            && !(case.either_stream && err.contains(needle.as_str()))
        {
            let also = if case.either_stream {
                format!(" and stderr {:?}", tail(&err, 200))
            } else {
                String::new()
            };
            return Ok(Some(format!(
                "{label}: stdout {:?}{also} lacks {needle:?}",
                tail(&out, 200)
            )));
        }
        if let Some(needle) = &case.stderr_contains
            && !err.contains(needle.as_str())
        {
            return Ok(Some(format!(
                "{label}: stderr {:?} lacks {needle:?}",
                tail(&err, 200)
            )));
        }
    }
    Ok(None)
}

/// Variants of the example runs at the edges: every whole-number argument replaced by 0, -1 and a number too big for 64
/// bits, the last argument left out, and no arguments at all.
///
/// What they should print is anyone's guess, so only a crash
/// counts against the program.
#[must_use]
pub fn edge_variants(cases: &[Case]) -> Vec<Case> {
    const MOST: usize = 24;
    let mut seen: std::collections::BTreeSet<(Vec<String>, String)> = cases
        .iter()
        .map(|c| (c.args.clone(), c.stdin.clone()))
        .collect();
    let mut out = Vec::new();
    let mut push = |case: Case, out: &mut Vec<Case>| {
        if out.len() < MOST && seen.insert((case.args.clone(), case.stdin.clone())) {
            out.push(case);
        }
    };
    for case in cases {
        for (i, arg) in case.args.iter().enumerate() {
            if arg.parse::<i64>().is_ok() {
                for edge in ["0", "-1", "99999999999999999999"] {
                    let mut variant = case.clone();
                    variant.args[i] = edge.to_string();
                    push(variant, &mut out);
                }
            }
        }
    }
    for case in cases {
        let mut shorter = case.clone();
        if shorter.args.pop().is_some() {
            push(shorter, &mut out);
        }
    }
    let nothing = Case {
        args: Vec::new(),
        stdin: String::new(),
        stdout: None,
        stdout_contains: None,
        code: 0,
        stderr_contains: None,
        files: std::collections::BTreeMap::default(),
        either_stream: false,
    };
    push(nothing, &mut out);
    out
}

/// Run the edge variants of `cases` in `cwd` (after the cases themselves, so files they created are there) and describe
/// the first run that panics.
pub async fn first_crash(
    binary: &Path,
    cwd: &Path,
    cases: &[Case],
    gate: &Gate,
    written: &mut Written,
) -> Result<Option<String>> {
    std::fs::create_dir_all(cwd)?;
    for case in edge_variants(cases) {
        for (name, content) in &case.files {
            if crate::edits::safe_path(name).is_ok() {
                written.lay_out(cwd, name, content)?;
            }
        }
        let before = look(cwd, cases);
        let mut child = program(gate, binary, cwd)?
            .args(&case.args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("starting {}", binary.display()))?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(case.stdin.as_bytes()).await;
        }
        let ran = tokio::time::timeout(Duration::from_secs(5), child.wait_with_output()).await;
        written.note(cwd, before);
        // a run that hangs or waits for more is not a crash
        let Ok(output) = ran else {
            continue;
        };
        let err = String::from_utf8_lossy(&output?.stderr).into_owned();
        if let Some(at) = err.find("panicked at") {
            let panic: Vec<&str> = err[at..].lines().take(2).collect();
            return Ok(Some(format!(
                "the program crashes with arguments {:?}: {}",
                case.args,
                panic.join(" ")
            )));
        }
    }
    Ok(None)
}
