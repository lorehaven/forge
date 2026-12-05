//! The agent: lets Gantry see a device it cannot reach.
//!
//! With `~/.config/pulley/agent/agent.toml` in place, the daemon also calls Gantry: it sends a report of the device (its
//! configuration files, every job's state and last runs, whether each source is there) whenever that changes, and in
//! between waits at Gantry for work. Every call is contact, so Gantry can tell the device is up; one that stops calling is
//! shown as offline. Only the device calls out: nothing has to reach it.
//!
//! Work is what people give the device in Gantry: run or dry-run a job, reload, write a configuration file (see
//! [`crate::remote`]). The device's owner decides what may come that way, in `[allow]`; by default nothing does.
//!
//! ```toml
//! server = "https://ennor.ddns.net/gantry"
//! device = "nas"
//! key = "pdk_..."
//!
//! [allow]
//! run = true                # run, dry-run, reload
//! config = true             # write and delete configuration files
//! roots = ["/home/me/data"] # paths a job written from Gantry may use; none = anywhere
//! ```
//!
//! The file is the device's credential and lives apart from the job configuration (in `agent/`, so the jobs loader never
//! reads it). Gantry shows the key once, when the device is added.

use crate::config::{Config, Job};
use crate::remote::{Device, Teller};
use crate::state::{Outcome, Run, Store, now};
use crate::status;
use pulley_wire::{
    Agent as AgentFacts, Allow, Command, CommandUpdate, ConfigFile, ContactError, JobReport,
    MAX_CONFIG_BYTES, NEXT_PATH, POLL_WAIT_SECS, Progress, RECENT_RUNS, REPORT_PATH, Report,
    RunReport, Source, command_path,
};
use quench_serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// A report that has not changed is sent again after this anyway, so Gantry's copy is never far behind.
const REPORT_EVERY: Duration = Duration::from_secs(300);

/// The longest pause after a failed call.
const MAX_BACKOFF: Duration = Duration::from_secs(60);

/// What the agent needs to call Gantry.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AgentConfig {
    /// Gantry's address, with its prefix (`https://ennor.ddns.net/gantry`).
    pub server: String,
    /// The device's name in Gantry.
    pub device: String,
    /// The device key Gantry showed when the device was added.
    pub key: String,
    /// What Gantry may do here. Nothing unless the owner says so.
    #[serde(default)]
    pub allow: Allow,
}

impl AgentConfig {
    /// Reads and checks the file.
    ///
    /// # Errors
    /// The file cannot be read, is not TOML, or holds a value that cannot be right.
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut config: Self =
            quench_serde::toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        config.server = config.server.trim().trim_end_matches('/').to_string();
        config.device = config.device.trim().to_string();
        config.key = config.key.trim().to_string();
        for root in &mut config.allow.roots {
            *root = root.trim().to_string();
        }
        if !(config.server.starts_with("https://") || config.server.starts_with("http://")) {
            return Err(format!(
                "{}: `server` must be Gantry's address, starting with https:// (got `{}`)",
                path.display(),
                config.server
            ));
        }
        if !pulley_wire::is_device_id(&config.device) {
            return Err(format!(
                "{}: `device` must be the device's name in Gantry: lowercase letters, digits and dashes (got `{}`)",
                path.display(),
                config.device
            ));
        }
        if !pulley_wire::is_key(&config.key) {
            return Err(format!(
                "{}: `key` is not a device key (they start with `pdk_`): copy it again from Gantry",
                path.display()
            ));
        }
        if let Some(root) =
            config.allow.roots.iter().find(|root| {
                !std::path::Path::new(crate::paths::native(root).as_ref()).is_absolute()
            })
        {
            return Err(format!(
                "{}: `allow.roots` takes whole paths (got `{root}`)",
                path.display()
            ));
        }
        Ok(config)
    }
}

/// `~/.config/pulley/agent/agent.toml`, or `None` without a home directory.
#[must_use]
pub fn config_path() -> Option<PathBuf> {
    Config::global_config_dir().map(|dir| dir.join("agent").join("agent.toml"))
}

/// The agent's settings, if the device has them.
///
/// # Errors
/// The file is there but wrong: better said at once than a device that silently never shows up.
pub fn load() -> Result<Option<AgentConfig>, String> {
    let Some(path) = config_path().filter(|path| path.exists()) else {
        return Ok(None);
    };
    AgentConfig::from_file(&path).map(Some)
}

/// Whether others than the owner may read the key file (Unix; elsewhere it cannot be told this way).
#[must_use]
pub fn readable_by_others(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o077 != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

// ---------------------------------------------------------------- the report

/// The machine's name.
#[must_use]
pub fn hostname() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "unknown".to_string())
}

/// When the machine started, from `/proc/stat` (Linux); `None` elsewhere.
#[must_use]
pub fn booted() -> Option<i64> {
    booted_from(&std::fs::read_to_string("/proc/stat").ok()?)
}

/// The `btime` line of a `/proc/stat`.
#[must_use]
pub fn booted_from(stat: &str) -> Option<i64> {
    stat.lines()
        .find_map(|line| line.strip_prefix("btime "))
        .and_then(|secs| secs.trim().parse().ok())
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

/// The name Gantry may edit a configuration file by: a plain `*.toml` file name directly in the device's configuration
/// directory. A `*.pulley.toml` in the daemon's working directory has none.
#[must_use]
pub fn editable_name(path: &Path, dir: Option<&Path>) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    (dir.is_some() && path.parent() == dir && pulley_wire::is_config_name(name))
        .then(|| name.to_string())
}

/// One configuration file as a report carries it: its hash and size, and its text when it is small and UTF-8.
#[must_use]
pub fn config_file(path: &Path) -> ConfigFile {
    let shown = path.display().to_string();
    let name = editable_name(path, Config::global_config_dir().as_deref());
    match std::fs::read(path) {
        Ok(bytes) => {
            let size = bytes.len() as u64;
            ConfigFile {
                path: shown,
                sha256: hex(&quench_crypto::hash::sha256(&bytes)),
                bytes: size,
                content: (size <= MAX_CONFIG_BYTES)
                    .then(|| String::from_utf8(bytes).ok())
                    .flatten(),
                error: None,
                name,
            }
        }
        Err(e) => ConfigFile {
            path: shown,
            error: Some(e.to_string()),
            name,
            ..ConfigFile::default()
        },
    }
}

const fn outcome(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Synced => "synced",
        Outcome::NoChanges => "no_changes",
        Outcome::Failed => "failed",
    }
}

fn run_report(run: &Run) -> RunReport {
    RunReport {
        started: run.started,
        finished: run.finished,
        outcome: outcome(run.outcome).to_string(),
        files: run.files,
        bytes: run.bytes,
        error: run.error.clone(),
    }
}

fn job_report(job: &Job, state: &status::JobStatus, store: Option<&Store>) -> JobReport {
    JobReport {
        id: job.id.clone(),
        desc: job.desc.clone(),
        src: job.src.clone(),
        dest: job.dest.clone(),
        delete: job.delete,
        interval: job.interval,
        state: state.state.clone(),
        source: store
            .and_then(|store| store.source(&job.id))
            .map(|found| Source {
                state: found.state,
                reason: found.reason,
                since: found.since,
            }),
        live: state
            .live
            .as_ref()
            .filter(|_| state.state == "running")
            .map(|live| Progress {
                phase: live.phase.clone(),
                started: live.started,
                bytes: live.bytes,
                percent: live.percent,
                rate: live.rate,
            }),
        runs: state
            .runs
            .iter()
            .rev()
            .take(RECENT_RUNS)
            .map(run_report)
            .collect(),
    }
}

/// What the device is running, as the daemon loaded it.
#[derive(Clone, Debug)]
pub enum Jobs<'a> {
    Loaded(&'a Config),
    /// The configuration did not load: the daemon runs nothing, and the report says why.
    Broken(String),
}

/// Everything there is to say about the device now.
#[must_use]
pub fn report(
    jobs: &Jobs<'_>,
    files: &[PathBuf],
    store: Option<&Store>,
    started: i64,
    contact_error: Option<ContactError>,
) -> Report {
    let (job_reports, config_error) = match jobs {
        Jobs::Loaded(config) => {
            let states = store.map_or_else(Vec::new, |store| status::collect(config, store, &[]));
            let reports = config
                .jobs
                .iter()
                .map(|job| {
                    let state = states
                        .iter()
                        .find(|s| s.id == job.id)
                        .cloned()
                        .unwrap_or_else(|| status::JobStatus {
                            id: job.id.clone(),
                            desc: job.desc.clone(),
                            interval: job.interval,
                            state: "idle".to_string(),
                            live: None,
                            runs: Vec::new(),
                        });
                    job_report(job, &state, store)
                })
                .collect();
            (reports, None)
        }
        Jobs::Broken(error) => (Vec::new(), Some(error.clone())),
    };
    Report {
        agent: AgentFacts {
            version: env!("CARGO_PKG_VERSION").to_string(),
            hostname: hostname(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            booted: booted(),
            started,
            sent: now(),
        },
        contact_error,
        config_error,
        configs: files.iter().map(|path| config_file(path)).collect(),
        jobs: job_reports,
        allow: Allow::default(),
        running: Vec::new(),
    }
}

/// The configuration files the daemon reads, in the order it merges them.
#[must_use]
pub fn config_files() -> Vec<PathBuf> {
    let mut files = Config::find_global_configs();
    files.extend(Config::find_local_configs());
    files
}

/// What changes in a report when something worth telling happened: everything but the time it was put together.
#[must_use]
pub fn fingerprint(report: &Report) -> String {
    let mut quiet = report.clone();
    quiet.agent.sent = 0;
    quench_serde::json::to_string(&quiet)
}

// ---------------------------------------------------------------- talking to Gantry

/// How the agent reaches Gantry: its three calls. A trait so the loop can be tested without a network; `Sync` because a
/// command runs on a thread of its own and says how it goes over the same link.
pub trait Link: Sync {
    /// Sends a report.
    ///
    /// # Errors
    /// What went wrong, for the person.
    fn report(&self, report: &Report) -> Result<(), String>;

    /// Waits for work: a command, or `None` when the wait ended with none.
    ///
    /// # Errors
    /// What went wrong, for the person.
    fn next(&self) -> Result<Option<Command>, String>;

    /// Says how a command goes; `false` when Gantry no longer takes word of it (it is over there, or not this device's).
    ///
    /// # Errors
    /// What went wrong, for the person.
    fn update(&self, id: &str, update: &CommandUpdate) -> Result<bool, String>;
}

/// [`Link`] over HTTPS.
pub struct HttpLink {
    config: AgentConfig,
    client: quench_client::blocking::Client,
}

impl std::fmt::Debug for HttpLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpLink")
            .field("server", &self.config.server)
            .field("device", &self.config.device)
            .finish_non_exhaustive()
    }
}

impl HttpLink {
    /// # Errors
    /// The HTTP client cannot be built (its TLS set-up failed).
    pub fn new(config: AgentConfig) -> Result<Self, String> {
        let client = quench_client::blocking::Client::builder()
            // Longer than Gantry holds a wait, so its "nothing to do" arrives before this gives up.
            .timeout(Duration::from_secs(POLL_WAIT_SECS + 20))
            .user_agent(format!("pulley/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| format!("cannot set up HTTPS: {e}"))?;
        Ok(Self { config, client })
    }

    fn answer(
        &self,
        response: Result<quench_client::blocking::Response, quench_client::transport::Error>,
    ) -> Result<(), String> {
        self.response(response).map(|_| ())
    }

    fn response(
        &self,
        response: Result<quench_client::blocking::Response, quench_client::transport::Error>,
    ) -> Result<quench_client::blocking::Response, String> {
        let response =
            response.map_err(|e| format!("cannot reach Gantry at {}: {e}", self.config.server))?;
        let code = response.status().as_u16();
        match code {
            200..=299 | 410 => Ok(response),
            401 => Err(format!(
                "Gantry refused the key of `{}`: the device was removed, or given a new key",
                self.config.device
            )),
            404 => Err(format!(
                "{} has no pulley agent API (404): check `server` (it includes Gantry's prefix, e.g. /gantry), and that \
                 Gantry is new enough",
                self.config.server
            )),
            _ => Err(format!("Gantry answered HTTP {code}")),
        }
    }
}

impl Link for HttpLink {
    fn report(&self, report: &Report) -> Result<(), String> {
        let response = self
            .client
            .post(format!("{}{REPORT_PATH}", self.config.server))
            .bearer_auth(&self.config.key)
            .json(report)
            .send();
        self.answer(response)
    }

    fn next(&self) -> Result<Option<Command>, String> {
        let response = self
            .client
            .get(format!("{}{NEXT_PATH}", self.config.server))
            .query(&[("wait", POLL_WAIT_SECS.to_string())])
            .bearer_auth(&self.config.key)
            .send();
        let response = self.response(response)?;
        if response.status().as_u16() != 200 {
            return Ok(None);
        }
        response
            .json::<Command>()
            .map(Some)
            .map_err(|e| format!("Gantry sent a command this pulley cannot read: {e}"))
    }

    fn update(&self, id: &str, update: &CommandUpdate) -> Result<bool, String> {
        let response = self
            .client
            .post(format!("{}{}", self.config.server, command_path(id)))
            .bearer_auth(&self.config.key)
            .json(update)
            .send();
        Ok(self.response(response)?.status().as_u16() != 410)
    }
}

// ---------------------------------------------------------------- the loop

/// What the agent remembers between calls.
#[derive(Debug, Default)]
pub struct Agent {
    /// The last trouble reaching Gantry; kept after it is over, so Gantry can show why the device was away.
    pub contact_error: Option<ContactError>,
    /// Whether the last call failed (a new failure then continues the same run of them).
    failing: bool,
    last_sent: Option<(String, Instant)>,
}

impl Agent {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn failed(&mut self, message: String, at: i64) {
        let error = match self.contact_error.take() {
            Some(mut error) if self.failing => {
                error.last = at;
                error.failures += 1;
                error.message = message;
                error
            }
            _ => ContactError {
                since: at,
                last: at,
                failures: 1,
                message,
            },
        };
        self.contact_error = Some(error);
        self.failing = true;
    }

    /// How long to wait after a failed call: 5 s, doubling, at most a minute.
    #[must_use]
    pub fn backoff(&self) -> Duration {
        let failures = self.contact_error.as_ref().map_or(1, |e| e.failures.max(1));
        let secs = 5u64.saturating_mul(1 << (failures - 1).min(4));
        Duration::from_secs(secs).min(MAX_BACKOFF)
    }

    /// One round: send the report if it changed (or has not been sent for a while), then wait for work, giving what comes
    /// to `work`. Answers how long to pause before the next round: nothing after a wait that ended well, a backoff after a
    /// failure.
    pub fn step(
        &mut self,
        link: &dyn Link,
        build: &dyn Fn(Option<ContactError>) -> Report,
        at: Instant,
        work: &mut dyn FnMut(Command),
    ) -> Duration {
        let report = build(self.contact_error.clone());
        let print = fingerprint(&report);
        let due = self
            .last_sent
            .as_ref()
            .is_none_or(|(sent, when)| *sent != print || at.duration_since(*when) >= REPORT_EVERY);
        if due {
            match link.report(&report) {
                Ok(()) => {
                    self.failing = false;
                    self.last_sent = Some((print, at));
                }
                Err(message) => {
                    self.failed(message, report.agent.sent);
                    return self.backoff();
                }
            }
        }
        match link.next() {
            Ok(command) => {
                self.failing = false;
                if let Some(command) = command {
                    work(command);
                }
                Duration::ZERO
            }
            Err(message) => {
                self.failed(message, now());
                self.backoff()
            }
        }
    }
}

/// Sleeps `pause`, looking at `stop` every second.
fn pause_unless_stopped(pause: Duration, stop: &AtomicBool) {
    let until = Instant::now() + pause;
    while !stop.load(Ordering::SeqCst) {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        std::thread::sleep(left.min(Duration::from_secs(1)));
    }
}

/// Keeps in touch with Gantry until `stop` is set: the agent's thread in the daemon.
///
/// Each command runs on a thread of its own, so a long sync does not keep the device from calling (and so from showing as
/// up).
pub fn serve(link: &dyn Link, device: &Device, stop: &AtomicBool) {
    let started = now();
    let store = Store::global();
    let mut agent = Agent::new();
    let mut was_failing = false;
    std::thread::scope(|scope| {
        while !stop.load(Ordering::SeqCst) {
            let build = |contact| {
                let loaded = device.jobs();
                let jobs = match &loaded {
                    Ok(config) => Jobs::Loaded(config),
                    Err(e) => Jobs::Broken(e.clone()),
                };
                let mut built = report(&jobs, &config_files(), store.as_ref(), started, contact);
                built.allow = device.allow().clone();
                built.running = device.running();
                built
            };
            let mut work = |command: Command| {
                if !device.begin(&command.id) {
                    return; // handed out twice: it already runs
                }
                scope.spawn(move || {
                    let mut teller = Teller::new(link, &command.id);
                    // Handed out again after it ran: Gantry did not hear how it went, so it is told, not run again.
                    let outcome = device.finished(&command.id).unwrap_or_else(|| {
                        crate::remote::execute(&command, device, &mut |line| teller.say(line))
                    });
                    teller.finish(&outcome);
                    device.end(&command.id, &outcome);
                    // An update that installed a new pulley: Gantry has been told, so the restart may come.
                    if let Some(program) = device.relaunch() {
                        crate::daemon::restart_after_update(
                            device,
                            &program,
                            Duration::from_secs(1),
                        );
                    }
                });
            };
            let pause = agent.step(link, &build, Instant::now(), &mut work);
            // One line when contact is lost and one when it is back: not one per failed call.
            if agent.failing != was_failing {
                use forge_tui::console::{Tone, print_status};
                if agent.failing {
                    let why = agent
                        .contact_error
                        .as_ref()
                        .map(|e| e.message.as_str())
                        .unwrap_or_default();
                    print_status(
                        Tone::Warn,
                        "agent",
                        &format!("cannot reach Gantry: {why}; trying again"),
                    );
                } else {
                    print_status(Tone::Success, "agent", "in touch with Gantry");
                }
                was_failing = agent.failing;
            }
            pause_unless_stopped(pause, stop);
        }
    });
}

/// `pulley agent check`: sends one report now and says how it went.
///
/// # Errors
/// There are no agent settings, they are wrong, or Gantry could not be reached or refused the report.
pub fn check() -> Result<(), Box<dyn std::error::Error>> {
    use forge_tui::console::{Tone, print_status};
    let path = config_path().ok_or("there is no home directory to keep the agent's settings in")?;
    let config = load()?.ok_or_else(|| {
        format!(
            "no agent settings at {}: add the device in Gantry's Pulley section and save what it shows there",
            path.display()
        )
    })?;
    if readable_by_others(&path) {
        print_status(
            Tone::Warn,
            "agent",
            &format!(
                "{} can be read by other users: `chmod 600` it, it holds the device's key",
                path.display()
            ),
        );
    }
    let loaded = Config::load_merged_quietly();
    let jobs = match &loaded {
        Ok(config) => Jobs::Loaded(config),
        Err(e) => Jobs::Broken(e.to_string()),
    };
    let built = report(
        &jobs,
        &config_files(),
        Store::global().as_ref(),
        now(),
        None,
    );
    let mut built = built;
    built.allow = config.allow.clone();
    let link = HttpLink::new(config.clone())?;
    link.report(&built)?;
    print_status(
        Tone::Success,
        "agent",
        &format!(
            "reported to {} as `{}`: {} job(s), {} configuration file(s)",
            config.server,
            config.device,
            built.jobs.len(),
            built.configs.len()
        ),
    );
    if let Some(error) = &built.config_error {
        print_status(
            Tone::Warn,
            "agent",
            &format!("the configuration does not load: {error}"),
        );
    }
    Ok(())
}

/// `pulley agent report`: the report as JSON, sent nowhere.
///
/// # Errors
/// Never; the signature matches the other commands.
pub fn print_report() -> Result<(), Box<dyn std::error::Error>> {
    let loaded = Config::load_merged_quietly();
    let jobs = match &loaded {
        Ok(config) => Jobs::Loaded(config),
        Err(e) => Jobs::Broken(e.to_string()),
    };
    let built = report(
        &jobs,
        &config_files(),
        Store::global().as_ref(),
        now(),
        None,
    );
    let mut built = built;
    built.allow = load()
        .ok()
        .flatten()
        .map(|agent| agent.allow)
        .unwrap_or_default();
    println!("{}", quench_serde::json::to_string_pretty(&built));
    Ok(())
}
