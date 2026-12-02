//! The deterministic validator: configured commands run in the worktree. A model never overrules this.

use crate::config::Gate;
use crate::sandbox;
use quench_core::error::{Context, Result};
use std::path::Path;
use std::process::{Output, Stdio};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

#[derive(Debug, Clone)]
pub struct GateResult {
    pub ok: bool,
    pub failed_command: Option<String>,
    /// Combined stdout and stderr of the failing command (trimmed), or a note when everything passed.
    pub output: String,
}

/// Keep the start (the first compiler error) and the end (the test summary) of a long output.
#[must_use]
pub fn trim_output(text: &str, head: usize, tail: usize) -> String {
    if text.len() <= head + tail {
        return text.to_string();
    }
    let mut h = head;
    while !text.is_char_boundary(h) {
        h -= 1;
    }
    let mut t = text.len() - tail;
    while !text.is_char_boundary(t) {
        t += 1;
    }
    format!(
        "{}\n... [{} bytes omitted] ...\n{}",
        &text[..h],
        t - h,
        &text[t..]
    )
}

/// Drop compiler warning blocks: they come first and bury the error that actually failed the gate.
#[must_use]
pub fn drop_warnings(text: &str) -> String {
    let kept: Vec<&str> = text
        .split("\n\n")
        .filter(|block| !block.trim_start().starts_with("warning"))
        .collect();
    if kept.iter().all(|b| b.trim().is_empty()) {
        text.to_string()
    } else {
        kept.join("\n\n")
    }
}

/// Kills a process and everything it started when dropped while still armed.
struct Tree(Option<u32>);

impl Drop for Tree {
    fn drop(&mut self) {
        let Some(root) = self.0 else { return };
        // (pid, parent) of every process; the name in `stat` may hold spaces, so read what follows its last `)`
        let parents: Vec<(u32, u32)> = std::fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let pid = entry.file_name().to_str()?.parse().ok()?;
                let stat = std::fs::read_to_string(entry.path().join("stat")).ok()?;
                let parent = stat.rsplit_once(')')?.1.split_whitespace().nth(1)?;
                Some((pid, parent.parse().ok()?))
            })
            .collect();
        let mut tree = vec![root];
        let mut next = 0;
        while next < tree.len() {
            let of = tree[next];
            tree.extend(parents.iter().filter(|p| p.1 == of).map(|p| p.0));
            next += 1;
        }
        let _ = std::process::Command::new("kill")
            .arg("-KILL")
            .args(tree.iter().map(u32::to_string))
            .stderr(Stdio::null())
            .status();
    }
}

/// Run `cmd` and collect its output; `None` after `secs`.
///
/// A command that runs out of time or is abandoned (the run is
/// interrupted) takes its children with it: stopping only `cargo` would leave a hanging test binary running.
pub async fn output_within(mut cmd: Command, secs: u64) -> Result<Option<Output>> {
    let program = cmd.as_std().get_program().to_string_lossy().into_owned();
    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("starting {program}"))?;
    let pid = child.id();
    let mut running = std::pin::pin!(child.wait_with_output());
    // declared after `running`, so it is dropped first: the tree is only visible while the parent is alive
    let mut tree = Tree(pid);
    match tokio::time::timeout(Duration::from_secs(secs), &mut running).await {
        Err(_) => Ok(None),
        Ok(output) => {
            tree.0 = None;
            Ok(Some(output?))
        }
    }
}

/// A command of the gate (program first) in the project `dir`, under the gate's limits and sandbox.
async fn prepare(gate: &Gate, dir: &Path, command: &[String]) -> Result<Command> {
    let (program, args) = command.split_first().context("an empty command")?;
    let mut cmd = if program == "cargo" {
        sandbox::cargo(gate, dir, args).await?
    } else {
        let mut spec = sandbox::Confined::new(dir);
        if let Some(target) = &gate.target_dir {
            spec.env.push(("CARGO_TARGET_DIR", target.into()));
            spec.write.push(target.into());
        }
        let mut cmd = sandbox::confined(gate, program, spec)?;
        cmd.args(args);
        cmd
    };
    cmd.env("CARGO_TERM_COLOR", "never");
    Ok(cmd)
}

/// What to add to a failure that ran into the memory limit, so that whoever fixes it looks in the right place.
#[must_use]
pub fn memory_note(output: &str, memory_mb: u64) -> String {
    if memory_mb == 0 || !output.contains("memory allocation of ") {
        return String::new();
    }
    format!(
        "\n\nnote: a process asked for more than its memory limit of {memory_mb} MiB. Either the code allocates without \
         bound, or a test uses an input far too large to produce a result for; fix whichever is wrong."
    )
}

/// Run one command to completion and return (success, combined output) without trimming.
///
/// Used for facts the loop
/// needs (does the test file compile, how many tests passed), as opposed to the gate's pass/fail verdict.
pub async fn capture(gate: &Gate, dir: &Path, command: &[&str]) -> Result<(bool, String)> {
    let words: Vec<String> = command
        .iter()
        .map(std::string::ToString::to_string)
        .collect();
    let cmd = prepare(gate, dir, &words).await?;
    match output_within(cmd, gate.timeout_secs).await? {
        None => Ok((false, format!("timed out after {}s", gate.timeout_secs))),
        Some(output) => {
            let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stdout));
            Ok((output.status.success(), text))
        }
    }
}

/// What a command printed, also when it had to be stopped.
#[derive(Debug)]
pub struct Captured {
    /// Combined stderr and stdout, as far as they got.
    pub output: String,
    /// After how many seconds the command was stopped, if it ran out of time.
    pub stopped: Option<u64>,
}

/// At most this much of each stream is kept.
const MOST_OUTPUT: usize = 8 << 20;

/// Read a pipe to its end into `into`, which keeps what arrived even when the reading is given up.
async fn drain(pipe: Option<impl AsyncRead + Unpin>, into: &mut Vec<u8>) {
    let Some(mut pipe) = pipe else { return };
    let mut chunk = [0; 8192];
    while let Ok(n @ 1..) = pipe.read(&mut chunk).await {
        let room = MOST_OUTPUT.saturating_sub(into.len());
        into.extend_from_slice(&chunk[..n.min(room)]);
    }
}

/// [`capture`] for a command whose messages matter even if it never ends: what was printed before the time ran out is
/// returned, where `capture` only says that it did.
pub async fn capture_partial(gate: &Gate, dir: &Path, command: &[&str]) -> Result<Captured> {
    let words: Vec<String> = command
        .iter()
        .map(std::string::ToString::to_string)
        .collect();
    let mut cmd = prepare(gate, dir, &words).await?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("starting {}", words.join(" ")))?;
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    // declared after `child`, so it is dropped first: the tree is only visible while the parent is alive
    let mut tree = Tree(child.id());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let ran = async {
        let ((), (), status) = tokio::join!(
            drain(stdout, &mut out),
            drain(stderr, &mut err),
            child.wait()
        );
        status
    };
    let stopped = match Box::pin(tokio::time::timeout(
        Duration::from_secs(gate.timeout_secs),
        ran,
    ))
    .await
    {
        Err(_) => Some(gate.timeout_secs),
        Ok(status) => {
            status?;
            tree.0 = None;
            None
        }
    };
    let mut output = String::from_utf8_lossy(&err).into_owned();
    output.push_str(&String::from_utf8_lossy(&out));
    Ok(Captured { output, stopped })
}

/// Best-effort `cargo fmt`; a project that does not parse yet simply stays as written.
pub async fn format(gate: &Gate, dir: &Path) {
    let _ = capture(gate, dir, &["cargo", "fmt"]).await;
}

/// Total of the `N passed` figures in `cargo test` output.
#[must_use]
pub fn count_passed(output: &str) -> usize {
    output
        .lines()
        .filter(|l| l.starts_with("test result: ok."))
        .filter_map(|l| {
            l.split("ok. ")
                .nth(1)?
                .split(' ')
                .next()?
                .parse::<usize>()
                .ok()
        })
        .sum()
}

pub async fn run(gate: &Gate, dir: &Path) -> Result<GateResult> {
    for command in &gate.commands {
        let shown = command.join(" ");
        let cmd = prepare(gate, dir, command).await?;
        let Some(output) = output_within(cmd, gate.timeout_secs).await? else {
            return Ok(GateResult {
                ok: false,
                failed_command: Some(shown),
                output: format!("timed out after {}s", gate.timeout_secs),
            });
        };
        if !output.status.success() {
            let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stdout));
            let mut shortened = trim_output(&drop_warnings(&text), 4000, 2000);
            shortened.push_str(&memory_note(&text, gate.memory_mb));
            return Ok(GateResult {
                ok: false,
                failed_command: Some(shown),
                output: shortened,
            });
        }
    }
    Ok(GateResult {
        ok: true,
        failed_command: None,
        output: "all gate commands passed".into(),
    })
}
