//! What a pulley agent tells Gantry about its device, and how the two talk.
//!
//! A device that cannot be reached (no SSH, behind someone else's router) runs `pulley daemon` with an agent configured.
//! The agent only ever calls out: it sends a [`Report`] to [`REPORT_PATH`] and then waits at [`NEXT_PATH`] for work, which
//! the service holds open for up to [`POLL_WAIT_SECS`] before answering that there is none. Every call is contact, so a
//! device that is up is heard from at least that often, and one that has not been heard from for [`OFFLINE_AFTER_SECS`] is
//! shown as offline.
//!
//! The agent authenticates with a device key Gantry issued (`Authorization: Bearer pdk_...`), not with a person's login:
//! the key names the device.
//!
//! Times are seconds since the epoch, by the device's clock. Compare them with [`Agent::sent`] (the same clock), never with
//! the reader's: a device whose clock is off still says "4 minutes ago" correctly.

use quench_serde::{Deserialize, Serialize};

/// Where an agent sends its report, under Gantry's prefix (`https://host/gantry`).
pub const REPORT_PATH: &str = "/agent/v1/pulley/report";

/// Where an agent waits for work, under Gantry's prefix. Answers `204 No Content` when there is none.
pub const NEXT_PATH: &str = "/agent/v1/pulley/next";

/// How long the service holds a wait open, at most. Below the 60 s a proxy in front of Gantry allows.
pub const POLL_WAIT_SECS: u64 = 25;

/// How long a device may go unheard before it is shown as offline: three waits, so one lost call does not flip it.
pub const OFFLINE_AFTER_SECS: i64 = 90;

/// What every device key starts with, so a leaked one is recognisable in a scan.
pub const KEY_PREFIX: &str = "pdk_";

/// The largest configuration file whose text a report carries. A larger one is reported by its hash and size only.
pub const MAX_CONFIG_BYTES: u64 = 64 * 1024;

/// How many of a job's last runs a report carries.
pub const RECENT_RUNS: usize = 5;

/// Where an agent tells Gantry how a command is going: output to add, and how it ended.
#[must_use]
pub fn command_path(id: &str) -> String {
    format!("/agent/v1/pulley/commands/{id}")
}

/// The most output Gantry keeps of one command: what is older is dropped, the end is kept.
pub const MAX_OUTPUT_BYTES: usize = 256 * 1024;

/// The kinds of command, as [`Command::kind`] names them.
pub mod kinds {
    /// Sync a job now (`job`, or `all`).
    pub const RUN: &str = "run";
    /// Say what a sync of `job` would change, changing nothing.
    pub const DRY_RUN: &str = "dry_run";
    /// Read the configuration again and restart the job workers (a sync in progress finishes first).
    pub const RELOAD: &str = "reload";
    /// Write (or, with no `content`, delete) the configuration file `name`, then reload.
    pub const WRITE_CONFIG: &str = "write_config";
    /// Install the newest pulley from the crate registry (`cargo install`), then restart as it.
    pub const UPDATE: &str = "update";
    pub const ALL: [&str; 5] = [RUN, DRY_RUN, RELOAD, WRITE_CONFIG, UPDATE];
}

/// Work for an agent: what `next` answers when there is some.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    pub id: String,
    /// One of [`kinds`].
    pub kind: String,
    /// The job, for `run` and `dry_run`.
    #[serde(default)]
    pub job: String,
    /// The file's name in the device's configuration directory, for `write_config`.
    #[serde(default)]
    pub name: String,
    /// The file's new text; `None` deletes it.
    #[serde(default)]
    pub content: Option<String>,
    /// The SHA-256 of the file as the person saw it when they edited it; empty for a file that should not exist yet. The
    /// agent writes only if the file is still that: an edit made on the device meanwhile is not overwritten.
    #[serde(default)]
    pub base_sha256: String,
}

/// Where a device trades a one-time enrollment code for its key (`POST`, no key needed): `pulley agent enroll`.
pub const ENROLL_PATH: &str = "/agent/v1/pulley/enroll";

/// How long an enrollment code works after Gantry shows it.
pub const ENROLL_VALID_SECS: i64 = 15 * 60;

/// The letters an enrollment code is made of: no `0`/`O`, `1`/`I`, which are read for each other.
pub const CODE_ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// How many letters an enrollment code has (40 random bits); shown as two groups of four, `K7QM-4XPR`.
pub const CODE_LEN: usize = 8;

/// An enrollment code as it is compared and hashed: upper case, without dashes or spaces. `None` when it cannot be one.
#[must_use]
pub fn normalize_code(code: &str) -> Option<String> {
    let plain: String = code
        .chars()
        .filter(|c| !matches!(c, '-' | ' ' | '\t'))
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (plain.len() == CODE_LEN && plain.bytes().all(|b| CODE_ALPHABET.contains(&b))).then_some(plain)
}

/// An enrollment code as shown: `K7QM-4XPR`.
#[must_use]
pub fn show_code(plain: &str) -> String {
    if plain.len() == CODE_LEN && plain.is_ascii() {
        format!("{}-{}", &plain[..4], &plain[4..])
    } else {
        plain.to_string()
    }
}

/// What a device sends to enroll.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Enroll {
    pub code: String,
}

/// What it gets back: its name and its key, which Gantry never gives again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Enrolled {
    pub device: String,
    pub key: String,
}

/// What an agent says about a command it is running.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandUpdate {
    /// Output since the last update, to add to what Gantry has.
    #[serde(default)]
    pub output: String,
    /// `running`, or how it ended: `succeeded` or `failed`. `None` changes nothing.
    #[serde(default)]
    pub state: Option<String>,
    /// Why it failed.
    #[serde(default)]
    pub error: Option<String>,
}

/// What the device's owner lets Gantry do, from the agent's settings: Gantry shows only what is allowed, and the agent
/// refuses the rest whatever Gantry sends.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Allow {
    /// Run, dry-run and reload.
    #[serde(default)]
    pub run: bool,
    /// Write and delete configuration files.
    #[serde(default)]
    pub config: bool,
    /// Install a newer pulley with `cargo install` and restart.
    #[serde(default)]
    pub update: bool,
    /// The local paths a job written from Gantry may read or write under; empty is anywhere.
    #[serde(default)]
    pub roots: Vec<String>,
}

/// Everything an agent says about its device at once. The service keeps the latest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub agent: Agent,
    /// Why the agent last could not reach Gantry, sent once it can again: the reason a device was offline, as it saw it.
    #[serde(default)]
    pub contact_error: Option<ContactError>,
    /// Why the configuration did not load, when it did not: the daemon is then running no jobs at all.
    #[serde(default)]
    pub config_error: Option<String>,
    /// The configuration files the daemon read, in the order it merged them.
    #[serde(default)]
    pub configs: Vec<ConfigFile>,
    #[serde(default)]
    pub jobs: Vec<JobReport>,
    /// What Gantry may do on the device.
    #[serde(default)]
    pub allow: Allow,
    /// The commands the agent is running now. One Gantry handed out that is not here, a while later, was lost (the agent
    /// restarted while running it).
    #[serde(default)]
    pub running: Vec<String>,
}

/// The device and the agent on it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    /// The pulley that sent this.
    pub version: String,
    pub hostname: String,
    /// `linux` or `windows`; `arch` is `x86_64`, `aarch64`...
    pub os: String,
    #[serde(default)]
    pub arch: String,
    /// When the device started, where that can be told (Linux).
    #[serde(default)]
    pub booted: Option<i64>,
    /// When this agent (the daemon) started: a restart shows as a recent time here.
    pub started: i64,
    /// When the report was put together: what every other time in it is compared with.
    pub sent: i64,
}

/// The agent's last trouble reaching Gantry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactError {
    /// The first failure in the row, and the last.
    pub since: i64,
    pub last: i64,
    /// How many calls failed in the row.
    pub failures: u32,
    /// What the last one said.
    pub message: String,
}

/// A configuration file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigFile {
    pub path: String,
    /// Hex SHA-256 of the bytes; empty when the file could not be read.
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub bytes: u64,
    /// The text, when it is UTF-8 and no larger than [`MAX_CONFIG_BYTES`].
    #[serde(default)]
    pub content: Option<String>,
    /// Why it could not be read.
    #[serde(default)]
    pub error: Option<String>,
    /// The name Gantry edits it by, when it is in the device's own configuration directory (not a `*.pulley.toml` in
    /// the daemon's working directory); `None` when it cannot be edited from Gantry.
    #[serde(default)]
    pub name: Option<String>,
}

/// One job: what it is, whether its source is there, what it is doing and how its last runs went.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobReport {
    pub id: String,
    #[serde(default)]
    pub desc: String,
    pub src: String,
    pub dest: String,
    #[serde(default)]
    pub delete: bool,
    /// Seconds between runs under the daemon; `None` for a job only run by hand.
    #[serde(default)]
    pub interval: Option<u64>,
    /// `running`, `interrupted` (a run was cut off) or `idle`.
    #[serde(default)]
    pub state: String,
    /// What the daemon last found at the source; `None` before it has looked.
    #[serde(default)]
    pub source: Option<Source>,
    /// The run in progress.
    #[serde(default)]
    pub live: Option<Progress>,
    /// The last runs, newest first, at most [`RECENT_RUNS`].
    #[serde(default)]
    pub runs: Vec<RunReport>,
}

/// What a look at a job's source found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    /// `ready`, `unreachable` (nothing answered) or `not_ready` (it answered, but the data is not there).
    pub state: String,
    /// Why it is not ready; empty when it is.
    #[serde(default)]
    pub reason: String,
    /// Since when it has been like this.
    pub since: i64,
}

impl Source {
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.state == "ready"
    }
}

/// A run in progress.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    /// `scanning` (the dry run) or `syncing` (the copy).
    pub phase: String,
    pub started: i64,
    /// Bytes copied so far, how far that is, and the current rate in bytes per second.
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub percent: u8,
    #[serde(default)]
    pub rate: u64,
}

/// A finished run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunReport {
    pub started: i64,
    pub finished: i64,
    /// `synced`, `no_changes` or `failed`.
    pub outcome: String,
    #[serde(default)]
    pub files: u64,
    #[serde(default)]
    pub bytes: u64,
    /// Why it failed.
    #[serde(default)]
    pub error: String,
}

impl RunReport {
    #[must_use]
    pub fn failed(&self) -> bool {
        self.outcome == "failed"
    }
}

/// Whether `key` looks like a device key at all: the prefix and something after it. Says nothing of whether it is one.
#[must_use]
pub fn is_key(key: &str) -> bool {
    key.strip_prefix(KEY_PREFIX).is_some_and(|rest| {
        rest.len() >= 32
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}

/// Whether `id` may name a device: 1 to 63 of `a-z`, `0-9` and `-`, starting with a letter or digit. It is a path segment
/// and a word in a URL, so nothing else.
#[must_use]
pub fn is_device_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    (1..=63).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

/// Whether `name` may name a configuration file Gantry writes: a plain `*.toml` file name, nothing that climbs out of the
/// directory or hides.
#[must_use]
pub fn is_config_name(name: &str) -> bool {
    let stem = name.strip_suffix(".toml").unwrap_or_default();
    !stem.is_empty()
        && name.len() <= 100
        && !stem.starts_with('.')
        && stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
