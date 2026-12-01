use crate::config::Job;
use crate::paths;
use std::collections::VecDeque;
use std::io::{BufReader, Read};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

/// Whether rsync reads `path` as a remote location (`user@host:/dir`, `host:dir`, `rsync://host/module`) rather
/// than a local directory: a `:` before the first `/`, as rsync itself decides.
///
/// A drive on Windows (`C:\data`) is local, and rsync is given it as [`paths::for_rsync`] spells it.
#[must_use]
pub fn is_remote(path: &str) -> bool {
    if cfg!(windows) && paths::drive_to_cygdrive(path).is_some() {
        return false;
    }
    path.starts_with("rsync://")
        || path
            .split('/')
            .next()
            .is_some_and(|first| first.contains(':'))
}

/// Pins `cmd` to the source directory (see `dry_run`) - only when that is a local directory; a remote source has
/// none to enter, and spawning in it fails with `ENOENT`.
fn pin_working_dir(cmd: &mut Command, src: &str) {
    if !is_remote(src) {
        cmd.current_dir(paths::native(src).as_ref());
    }
}

/// The remote shell to give rsync (`-e`), or `None` to leave it to rsync and the environment.
///
/// None where the user chose one (`RSYNC_RSH`), and on Windows, whose rsync may bring an `ssh` of its own. Elsewhere `ssh`
/// with a connect timeout, so a host that is off costs seconds and not the system's two minutes, and keepalives so a host that
/// goes off mid-transfer ends the transfer instead of hanging it. `probe` adds `BatchMode`: a check must never wait for a
/// password.
#[must_use]
pub fn remote_shell(probe: bool) -> Option<String> {
    if cfg!(windows) || std::env::var_os("RSYNC_RSH").is_some_and(|value| !value.is_empty()) {
        return None;
    }
    Some(if probe {
        "ssh -o BatchMode=yes -o ConnectTimeout=5 -o ServerAliveInterval=5 -o ServerAliveCountMax=2"
            .to_string()
    } else {
        "ssh -o ConnectTimeout=10 -o ServerAliveInterval=15 -o ServerAliveCountMax=4".to_string()
    })
}

/// Gives a command that talks to a remote end the shell of [`remote_shell`].
fn use_remote_shell(cmd: &mut Command, job: &Job) {
    if (is_remote(&job.src) || is_remote(&job.dest))
        && let Some(shell) = remote_shell(false)
    {
        cmd.arg("-e").arg(shell);
    }
}

/// Gives rsync the job's `chmod`, if it has one.
fn use_chmod(cmd: &mut Command, job: &Job) {
    if let Some(chmod) = &job.chmod {
        cmd.arg(format!("--chmod={chmod}"));
    }
}

/// What a dry run found, by kind.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Changes {
    pub created: usize,
    pub modified: usize,
    pub deleted: usize,
}

impl Changes {
    #[must_use]
    pub const fn total(&self) -> usize {
        self.created + self.modified + self.deleted
    }

    /// `12 new, 3 changed, 1 deleted`, leaving out what is zero.
    #[must_use]
    pub fn describe(&self) -> String {
        let parts: Vec<String> = [
            (self.created, "new"),
            (self.modified, "changed"),
            (self.deleted, "deleted"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, what)| format!("{count} {what}"))
        .collect();
        if parts.is_empty() {
            "no changes".to_string()
        } else {
            parts.join(", ")
        }
    }
}

/// What a sync of a job would do: the changes, and how many bytes of files it would copy.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    pub changes: Changes,
    pub bytes: u64,
}

/// What rsync's lines have said so far: the changes it has come to, how far the copy is, and its closing statistics.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    pub changes: Changes,
    pub progress: Option<Progress>,
    pub stats: Stats,
}

impl Tally {
    /// Reads one line. Nothing of it is kept, so a tree of millions of files costs no memory.
    pub fn take(&mut self, line: &str) {
        if let Some(progress) = parse_progress(line) {
            self.progress = Some(progress);
            return;
        }
        match classify_line(line) {
            Some(Change::Delete(_)) => self.changes.deleted += 1,
            Some(Change::Create(_)) => self.changes.created += 1,
            Some(Change::Modify(_)) => self.changes.modified += 1,
            None => parse_stat(line, &mut self.stats),
        }
    }
}

/// The arguments both the dry run and the sync have: they must agree on what there is to do.
fn base_command(job: &Job) -> Command {
    let mut cmd = Command::new("rsync");
    // Pinned rather than inherited: src and dest are already absolute-or-as-given
    // in every argument below, so this is not for resolving them - it is so
    // rsync's own `getcwd()` never depends on whatever this process's ambient
    // working directory happens to be at the moment it is spawned. Two jobs
    // never race on it, since each pins to its own source.
    pin_working_dir(&mut cmd, &job.src);
    use_remote_shell(&mut cmd, job);
    // `-v` makes rsync say that it has connected; `--outbuf=L` makes it say each thing when it happens.
    cmd.args([
        "-azuv",
        "--itemize-changes",
        "--stats",
        "--no-human-readable",
        "--outbuf=L",
    ]);
    use_chmod(&mut cmd, job);
    for skip in &job.skip {
        cmd.arg(format!("--exclude={skip}"));
    }
    cmd
}

fn paths_of(mut cmd: Command, job: &Job) -> Command {
    cmd.arg(format!("{}/", paths::for_rsync(&job.src)));
    cmd.arg(format!("{}/", paths::for_rsync(&job.dest)));
    cmd
}

/// The dry run of `job`. It always asks about deletions, whether the job makes them or not.
#[must_use]
pub fn scan_command(job: &Job) -> Command {
    let mut cmd = base_command(job);
    cmd.args(["--dry-run", "--delete"]);
    paths_of(cmd, job)
}

/// The sync of `job`, saying how far it is.
#[must_use]
pub fn update_command(job: &Job) -> Command {
    let mut cmd = base_command(job);
    cmd.arg("--info=progress2");
    if job.delete {
        cmd.arg("--delete");
    }
    paths_of(cmd, job)
}

/// The dry run: what a sync of `job` would change. Nothing is printed.
///
/// # Errors
/// As [`run_streaming`].
pub fn scan(job: &Job) -> Result<Plan, Box<dyn std::error::Error>> {
    let mut tally = Tally::default();
    run_streaming(&mut scan_command(job), |line| tally.take(line))?;
    Ok(Plan {
        changes: tally.changes,
        bytes: tally.stats.bytes,
    })
}

/// One `--itemize-changes` line's meaning, or `None` for a line dry-run
/// doesn't report as a change (a directory entering sync unchanged, a
/// progress line, etc).
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Delete(String),
    /// `None` when the line had no trailing path to show - still a change to
    /// count, just nothing to print.
    Create(Option<String>),
    Modify(Option<String>),
}

#[must_use]
pub fn classify_line(line: &str) -> Option<Change> {
    if line.starts_with("*deleting") {
        return Some(Change::Delete(line.replace("*deleting ", "")));
    }
    if line.starts_with(">f+++++++++") || line.starts_with("<f+++++++++") || line.starts_with("cd+")
    {
        return Some(Change::Create(
            line.split_once(' ').map(|(_, p)| p.to_string()),
        ));
    }
    // `>` is a file received, `<` one sent to the other side.
    if line.starts_with(">f") || line.starts_with("<f") {
        return Some(Change::Modify(
            line.split_once(' ').map(|(_, p)| p.to_string()),
        ));
    }
    None
}

/// The sync itself, saying nothing. Fails with the tail of rsync's own complaints.
///
/// # Errors
/// As [`run_streaming`].
pub fn update_quietly(job: &Job) -> Result<(), Box<dyn std::error::Error>> {
    run_streaming(&mut update_command(job), |_| {})
}

/// Gives each record of `reader` - the text between `\n`s and `\r`s, which are not empty - to `on_record`.
fn for_each_record(reader: impl Read, mut on_record: impl FnMut(&str)) {
    let mut record: Vec<u8> = Vec::new();
    for byte in BufReader::new(reader).bytes() {
        let Ok(byte) = byte else { break };
        if byte == b'\n' || byte == b'\r' {
            if !record.is_empty() {
                on_record(&String::from_utf8_lossy(&record));
                record.clear();
            }
        } else {
            record.push(byte);
        }
    }
    if !record.is_empty() {
        on_record(&String::from_utf8_lossy(&record));
    }
}

/// How many of rsync's last lines of complaint an error keeps.
const STDERR_TAIL: usize = 20;

/// What a running command has to say, and the passing of time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said<'a> {
    /// A line of its output, trimmed. Directory lines (which end in `/`) are left out.
    Line(&'a str),
    /// A line of its standard error.
    Complaint(&'a str),
    /// A tick has passed, whether it said anything or not.
    Tick,
}

/// How a watched command ended.
#[derive(Debug)]
pub struct Ended {
    pub status: ExitStatus,
    /// The last lines of its complaints.
    pub tail: Vec<String>,
}

enum Heard {
    Line(String),
    Complaint(String),
}

/// Runs `command`, giving `on` each thing it says as it says it, and a [`Said::Tick`] every `tick`.
///
/// Nothing is kept: not the lines, and of the complaints only the last few. A command that is read slowly waits, so its
/// output does not pile up.
///
/// # Errors
/// If it cannot be started or waited for. One that fails is not an error here: see [`Ended::status`].
pub fn run_watched(
    command: &mut Command,
    tick: Duration,
    mut on: impl FnMut(Said<'_>),
) -> std::io::Result<Ended> {
    let mut process = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let stdout = process.stdout.take().unwrap();
    let stderr = process.stderr.take().unwrap();

    let (sender, heard) = sync_channel(1024);
    let complaints = sender.clone();
    let readers = [
        // Split at `\r` as well as `\n`: rsync's progress rewrites one line in place.
        std::thread::spawn(move || {
            for_each_record(stdout, |line| {
                let line = line.trim();
                if !line.ends_with('/') {
                    let _ = sender.send(Heard::Line(line.to_string()));
                }
            });
        }),
        std::thread::spawn(move || {
            for_each_record(stderr, |line| {
                let _ = complaints.send(Heard::Complaint(line.to_string()));
            });
        }),
    ];

    let mut tail = VecDeque::new();
    let mut ticked = Instant::now();
    loop {
        match heard.recv_timeout(tick.saturating_sub(ticked.elapsed())) {
            Ok(Heard::Line(line)) => on(Said::Line(&line)),
            Ok(Heard::Complaint(line)) => {
                on(Said::Complaint(&line));
                if tail.len() == STDERR_TAIL {
                    tail.pop_front();
                }
                tail.push_back(line);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if ticked.elapsed() >= tick {
            on(Said::Tick);
            ticked = Instant::now();
        }
    }

    let status = process.wait()?;
    for reader in readers {
        reader.join().unwrap();
    }
    Ok(Ended {
        status,
        tail: tail.into(),
    })
}

/// Runs `command`, giving each line it prints to `on_line` as it arrives (see [`Said::Line`]).
///
/// # Errors
/// If rsync cannot be started, or exits with a failure: `rsync exited with <status>: <what it complained of>`.
pub fn run_streaming(
    command: &mut Command,
    mut on_line: impl FnMut(&str),
) -> Result<(), Box<dyn std::error::Error>> {
    let ended = run_watched(command, Duration::from_secs(3600), |said| {
        if let Said::Line(line) = said {
            on_line(line);
        }
    })?;

    if !ended.status.success() {
        return Err(format!(
            "rsync exited with {}: {}",
            ended.status,
            ended.tail.join(" | ")
        )
        .into());
    }

    Ok(())
}

pub fn run_command(command: &mut Command) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let mut lines = Vec::new();
    run_streaming(command, |line| lines.push(line.to_string()))?;
    Ok(lines)
}

// ---------------------------------------------------------------- measuring a sync

/// How far a copy has got, as rsync's `--info=progress2` line says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub bytes: u64,
    pub percent: u8,
    /// Bytes per second, as rsync measures it over its last moments.
    pub rate: u64,
}

/// What a copy transferred, from the `--stats` rsync prints at the end.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub files: u64,
    pub bytes: u64,
}

/// `1234567  12%   22.00MB/s    0:01:23 (xfr#12, to-chk=3/20)` as a [`Progress`].
#[must_use]
pub fn parse_progress(line: &str) -> Option<Progress> {
    let mut words = line.split_whitespace();
    // Newer rsyncs write the unit even without `--human-readable`: `32768B`.
    let bytes = words.next()?.replace(',', "");
    let bytes = bytes
        .strip_suffix('B')
        .unwrap_or(&bytes)
        .parse::<u64>()
        .ok()?;
    let percent = words.next()?.strip_suffix('%')?.parse::<u8>().ok()?;
    let rate = parse_rate(words.next()?)?;
    Some(Progress {
        bytes,
        percent,
        rate,
    })
}

/// `22.00MB/s` as bytes per second (rsync counts in 1024s).
fn parse_rate(text: &str) -> Option<u64> {
    let text = text.strip_suffix("/s")?;
    let at = text.find(|c: char| c.is_ascii_alphabetic())?;
    let (number, unit) = text.split_at(at);
    let number: f64 = number.parse().ok()?;
    let scale = match unit {
        "B" => 1.0,
        "kB" => 1024.0,
        "MB" => 1024.0 * 1024.0,
        "GB" => 1024.0 * 1024.0 * 1024.0,
        "TB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a rate in bytes per second, rounded"
    )]
    Some((number * scale) as u64)
}

/// Reads one line of rsync's final statistics into `stats`.
pub fn parse_stat(line: &str, stats: &mut Stats) {
    let number = |rest: &str| {
        rest.split_whitespace()
            .next()
            .map(|n| n.replace(',', ""))
            .and_then(|n| n.parse::<u64>().ok())
    };
    if let Some(rest) = line
        .strip_prefix("Number of regular files transferred:")
        .or_else(|| line.strip_prefix("Number of files transferred:"))
        && let Some(files) = number(rest)
    {
        stats.files = files;
    } else if let Some(rest) = line.strip_prefix("Total transferred file size:")
        && let Some(bytes) = number(rest)
    {
        stats.bytes = bytes;
    }
}

/// The sync a daemon runs, measured: nothing printed, but `on_progress` as the copy goes and the totals at the end.
///
/// # Errors
/// As [`update_quietly`].
pub fn update_measured(
    job: &Job,
    mut on_progress: impl FnMut(&Progress),
) -> Result<Stats, Box<dyn std::error::Error>> {
    let mut tally = Tally::default();
    run_streaming(&mut update_command(job), |line| {
        if let Some(progress) = parse_progress(line) {
            on_progress(&progress);
        } else {
            tally.take(line);
        }
    })?;
    Ok(tally.stats)
}
