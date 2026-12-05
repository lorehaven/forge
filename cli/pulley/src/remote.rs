//! What people in Gantry ask the device to do, carried out here: run or dry-run a job, reload, write a configuration file.
//!
//! The device's owner has the last word: the agent's `[allow]` says which of these may come from Gantry, and Gantry is
//! told (it shows only what is allowed), but whatever it sends is checked again here. A configuration file written from
//! Gantry is refused unless every local path of its jobs is under one of `allow.roots`, so a pushed job cannot point rsync
//! at the rest of the machine. A file is written only if it is still what the person saw when they edited it: an edit made
//! on the device meanwhile is not overwritten. The file it replaces is kept in `agent/backups/`.

use crate::agent::{AgentConfig, Link};
use crate::config::{Config, Job};
use crate::daemon;
use crate::paths;
use crate::rsync::{self, Change};
use pulley_wire::{Allow, Command, CommandUpdate, kinds};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Output is sent at least this often while a command runs...
const SEND_EVERY: Duration = Duration::from_secs(1);
/// ...or sooner when this much has piled up.
const SEND_AT_BYTES: usize = 16 * 1024;
/// How many ended commands are remembered.
const REMEMBERED: usize = 100;
/// How many earlier versions of each configuration file are kept.
const BACKUPS_KEPT: usize = 10;

/// What the agent and the daemon share: the settings, the configuration as last loaded, the commands running, and the
/// request to restart the job workers.
#[derive(Debug)]
pub struct Device {
    agent: AgentConfig,
    jobs: Mutex<Result<Config, String>>,
    running: Mutex<Vec<String>>,
    /// The last commands that ended, with how: one Gantry hands out again (it never heard that it was taken) is answered,
    /// not run twice.
    finished: Mutex<std::collections::VecDeque<(String, Result<(), String>)>>,
    /// Set to have the job workers stop (once a sync in progress is over) and start again with [`Device::jobs`].
    pub restart: AtomicBool,
    /// After an update: the program to restart as, once no sync is running. The workers stay stopped meanwhile.
    relaunch: Mutex<Option<std::path::PathBuf>>,
    /// The job workers are stopped for the restart.
    parked: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Device {
    #[must_use]
    pub const fn new(agent: AgentConfig, jobs: Result<Config, String>) -> Self {
        Self {
            agent,
            jobs: Mutex::new(jobs),
            running: Mutex::new(Vec::new()),
            finished: Mutex::new(std::collections::VecDeque::new()),
            restart: AtomicBool::new(false),
            relaunch: Mutex::new(None),
            parked: AtomicBool::new(false),
        }
    }

    /// Stops the job workers (once a sync in progress is over) for a restart as `program`.
    pub fn restart_as(&self, program: std::path::PathBuf) {
        *lock(&self.relaunch) = Some(program);
        self.restart.store(true, Ordering::SeqCst);
    }

    /// The program to restart as, when an update asked for one.
    pub fn relaunch(&self) -> Option<std::path::PathBuf> {
        lock(&self.relaunch).clone()
    }

    /// Gives up the restart (it could not be done): the workers start again.
    pub fn resume(&self) {
        *lock(&self.relaunch) = None;
    }

    /// The workers say they are stopped for the restart, or running again.
    pub fn set_parked(&self, parked: bool) {
        self.parked.store(parked, Ordering::SeqCst);
    }

    #[must_use]
    pub fn is_parked(&self) -> bool {
        self.parked.load(Ordering::SeqCst)
    }

    #[must_use]
    pub const fn allow(&self) -> &Allow {
        &self.agent.allow
    }

    /// The configuration as last loaded, or why it did not load.
    pub fn jobs(&self) -> Result<Config, String> {
        lock(&self.jobs).clone()
    }

    /// Reads the configuration again and has the job workers restart with it. Answers how many jobs it has.
    ///
    /// # Errors
    /// It does not load; the workers then stop, and the device runs nothing until it does.
    pub fn reload(&self) -> Result<usize, String> {
        let loaded = Config::load_merged_quietly().map_err(|e| e.to_string());
        let answer = loaded
            .as_ref()
            .map(|config| config.jobs.len())
            .map_err(Clone::clone);
        *lock(&self.jobs) = loaded;
        self.restart.store(true, Ordering::SeqCst);
        answer
    }

    /// Notes a command as running; `false` when it already is.
    pub fn begin(&self, id: &str) -> bool {
        let mut running = lock(&self.running);
        if running.iter().any(|known| known == id) {
            return false;
        }
        running.push(id.to_string());
        true
    }

    /// Notes a command as over, and how it ended.
    pub fn end(&self, id: &str, outcome: &Result<(), String>) {
        let mut finished = lock(&self.finished);
        if finished.len() == REMEMBERED {
            finished.pop_front();
        }
        finished.push_back((id.to_string(), outcome.clone()));
        drop(finished);
        lock(&self.running).retain(|known| known != id);
    }

    /// How a command that already ran ended, if it did.
    #[must_use]
    pub fn finished(&self, id: &str) -> Option<Result<(), String>> {
        lock(&self.finished)
            .iter()
            .find(|(known, _)| known == id)
            .map(|(_, outcome)| outcome.clone())
    }

    /// The commands running now, for the report.
    #[must_use]
    pub fn running(&self) -> Vec<String> {
        lock(&self.running).clone()
    }
}

/// Sends a command's output to Gantry as it comes, a second's worth at a time.
#[allow(missing_debug_implementations)] // holds a `dyn Link`
pub struct Teller<'a> {
    link: &'a dyn Link,
    id: String,
    pending: String,
    sent: Instant,
    /// Gantry no longer takes word of it: nothing more is sent.
    gone: bool,
}

impl<'a> Teller<'a> {
    /// Tells Gantry the command started.
    pub fn new(link: &'a dyn Link, id: &str) -> Self {
        let mut teller = Self {
            link,
            id: id.to_string(),
            pending: String::new(),
            sent: Instant::now(),
            gone: false,
        };
        teller.send(Some("running"), None);
        teller
    }

    /// One line of output.
    pub fn say(&mut self, line: &str) {
        self.pending.push_str(line);
        self.pending.push('\n');
        if self.sent.elapsed() >= SEND_EVERY || self.pending.len() >= SEND_AT_BYTES {
            self.send(None, None);
        }
    }

    /// Says how it ended. That matters more than a line of output, so it is tried a few times.
    pub fn finish(&mut self, outcome: &Result<(), String>) {
        let (state, error) = match outcome {
            Ok(()) => ("succeeded", None),
            Err(e) => ("failed", Some(e.as_str())),
        };
        for attempt in 0..5 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_secs(2 << attempt));
            }
            if self.send(Some(state), error) {
                return;
            }
        }
    }

    /// Sends what is pending; `true` when it got there (or there is no one to tell). What did not get there is kept for
    /// the next try.
    fn send(&mut self, state: Option<&str>, error: Option<&str>) -> bool {
        if self.gone {
            return true;
        }
        let update = CommandUpdate {
            output: std::mem::take(&mut self.pending),
            state: state.map(str::to_string),
            error: error.map(str::to_string),
        };
        self.sent = Instant::now();
        if let Ok(taken) = self.link.update(&self.id, &update) {
            self.gone = !taken;
            true
        } else {
            self.pending = update.output + &self.pending;
            false
        }
    }
}

/// Carries out `command`, telling `say` what happens line by line.
///
/// # Errors
/// Why it failed, or why it was refused: for the person in Gantry.
pub fn execute(
    command: &Command,
    device: &Device,
    say: &mut dyn FnMut(&str),
) -> Result<(), String> {
    let allow = device.allow();
    let (allowed, setting, what) = match command.kind.as_str() {
        kinds::WRITE_CONFIG => (allow.config, "config", "configuration"),
        kinds::UPDATE => (allow.update, "update", "updates"),
        _ => (allow.run, "run", "commands"),
    };
    if !allowed {
        return Err(format!(
            "this device does not take {what} from Gantry (`[allow] {setting}` in its agent.toml)"
        ));
    }
    match command.kind.as_str() {
        kinds::RUN => run(&command.job, device, say),
        kinds::DRY_RUN => dry_run(&command.job, device, say),
        kinds::RELOAD => reload(device, say),
        kinds::WRITE_CONFIG => {
            let dir = Config::global_config_dir()
                .ok_or("there is no home directory to keep configuration in")?;
            write_config(command, &dir, &allow.roots, say)?;
            reload(device, say)
        }
        kinds::UPDATE => {
            if let crate::update::Updated::Installed { program, .. } = crate::update::install(say)?
            {
                device.restart_as(program);
            }
            Ok(())
        }
        other => Err(format!(
            "this pulley does not know the command `{other}`: update it"
        )),
    }
}

fn loaded(device: &Device) -> Result<Config, String> {
    device
        .jobs()
        .map_err(|e| format!("the configuration does not load: {e}"))
}

fn find<'a>(config: &'a Config, id: &str) -> Result<&'a Job, String> {
    config
        .jobs
        .iter()
        .find(|job| job.id == id)
        .ok_or_else(|| format!("there is no job `{id}` (reload, if it was just added)"))
}

/// Syncs `id` (or every job, for `all`) now, as the daemon would, one after another.
fn run(id: &str, device: &Device, say: &mut dyn FnMut(&str)) -> Result<(), String> {
    let config = loaded(device)?;
    let jobs: Vec<&Job> = if id == "all" {
        config.jobs.iter().collect()
    } else {
        vec![find(&config, id)?]
    };
    let mut failed = Vec::new();
    for job in jobs {
        say(&format!("== {}", job.id));
        let Some(_busy) = daemon::claim(job) else {
            say("a sync to the same destination is running: not started");
            failed.push(job.id.clone());
            continue;
        };
        if let Err(e) = daemon::sync_job(job, &mut |line| say(line)) {
            say(&format!("failed: {e}"));
            failed.push(job.id.clone());
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("failed: {}", failed.join(", ")))
    }
}

/// What a sync of `id` would change, file by file; changes nothing.
fn dry_run(id: &str, device: &Device, say: &mut dyn FnMut(&str)) -> Result<(), String> {
    let config = loaded(device)?;
    let job = find(&config, id)?;
    say(&format!("{} -> {}", job.src, job.dest));
    let (mut created, mut modified, mut deleted, mut kept) = (0, 0, 0, 0);
    rsync::run_streaming(
        &mut rsync::scan_command(job),
        |line| match rsync::classify_line(line) {
            Some(Change::Create(path)) => {
                created += 1;
                say(&format!("+ {}", path.unwrap_or_default()));
            }
            Some(Change::Modify(path)) => {
                modified += 1;
                say(&format!("~ {}", path.unwrap_or_default()));
            }
            // The dry run always asks about deletions; a job that does not delete keeps them.
            Some(Change::Delete(path)) if job.delete => {
                deleted += 1;
                say(&format!("- {path}"));
            }
            Some(Change::Delete(_)) => kept += 1,
            None => {}
        },
    )
    .map_err(|e| e.to_string())?;
    say(&format!(
        "would create {created}, update {modified}, delete {deleted}"
    ));
    if kept > 0 {
        say(&format!(
            "{kept} file(s) only at the destination stay: the job does not delete"
        ));
    }
    Ok(())
}

fn reload(device: &Device, say: &mut dyn FnMut(&str)) -> Result<(), String> {
    let jobs = device.reload().map_err(|e| {
        format!("the configuration does not load: {e}; the device runs no jobs until it does")
    })?;
    say(&format!(
        "configuration loaded: {jobs} job(s); the workers restart once a sync in progress is over"
    ));
    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    quench_crypto::hash::sha256(bytes)
        .iter()
        .fold(String::new(), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

/// Whether `path` (a job's `src` or `dest`) may be used by a job written from Gantry.
///
/// A remote path always may (it is the other machine's business); a local one when it is a whole path under one of
/// `roots`, or anywhere when there are none.
#[must_use]
pub fn within(path: &str, roots: &[String]) -> bool {
    if roots.is_empty() || rsync::is_remote(path) {
        return true;
    }
    let fold = |text: &str| {
        if cfg!(windows) {
            text.replace('\\', "/").to_lowercase()
        } else {
            text.to_string()
        }
    };
    let native = fold(&paths::native(path));
    let candidate = Path::new(&native);
    if !candidate.is_absolute() {
        return false;
    }
    if candidate
        .components()
        .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
    {
        return false;
    }
    roots
        .iter()
        .any(|root| candidate.starts_with(fold(&paths::native(root))))
}

/// Writes (or, without content, deletes) the configuration file `command.name` in `dir`, if it is still what the person
/// saw, the new text is a configuration, and its jobs stay under `roots`.
///
/// # Errors
/// Why it was not written.
pub fn write_config(
    command: &Command,
    dir: &Path,
    roots: &[String],
    say: &mut dyn FnMut(&str),
) -> Result<(), String> {
    let name = &command.name;
    if !pulley_wire::is_config_name(name) {
        return Err(format!("`{name}` is not a configuration file name"));
    }
    let path = dir.join(name);
    let current = match std::fs::read(&path) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    match (&current, command.base_sha256.is_empty()) {
        (Some(_), true) => {
            return Err(format!(
                "{name} already exists on the device: open it and edit that"
            ));
        }
        (None, false) => return Err(format!("{name} is no longer on the device")),
        (Some(bytes), false) if sha256_hex(bytes) != command.base_sha256 => {
            return Err(format!(
                "{name} was changed on the device since it was opened: nothing was written; look again and redo the edit"
            ));
        }
        (None, true) if command.content.is_none() => {
            return Err(format!("{name} is not on the device"));
        }
        _ => {}
    }

    if let Some(text) = &command.content {
        let config: Config = quench_serde::toml::from_str(text)
            .map_err(|e| format!("{name} is not a pulley configuration: {e}"))?;
        for job in &config.jobs {
            for (what, used) in [("src", &job.src), ("dest", &job.dest)] {
                if !within(used, roots) {
                    return Err(format!(
                        "job `{}`: {what} `{used}` is outside the paths this device lets Gantry use (`allow.roots`)",
                        job.id
                    ));
                }
            }
        }
    }

    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    if let Some(bytes) = &current {
        backup(dir, name, bytes);
    }
    if let Some(text) = &command.content {
        let temporary = dir.join(format!(".{name}.writing"));
        std::fs::write(&temporary, text)
            .and_then(|()| std::fs::rename(&temporary, &path))
            .map_err(|e| {
                let _ = std::fs::remove_file(&temporary);
                format!("cannot write {}: {e}", path.display())
            })?;
        say(&format!("wrote {} ({} bytes)", path.display(), text.len()));
    } else {
        std::fs::remove_file(&path)
            .map_err(|e| format!("cannot delete {}: {e}", path.display()))?;
        say(&format!("deleted {}", path.display()));
    }
    Ok(())
}

/// Where earlier versions of the configuration files are kept: beside the agent's settings, where the jobs loader does
/// not look.
#[must_use]
pub fn backup_dir(dir: &Path) -> PathBuf {
    dir.join("agent").join("backups")
}

/// Keeps `bytes` as `<name>.<time>`, and only the last few of each file.
fn backup(dir: &Path, name: &str, bytes: &[u8]) {
    let into = backup_dir(dir);
    if std::fs::create_dir_all(&into).is_err() {
        return;
    }
    let _ = std::fs::write(into.join(format!("{name}.{}", crate::state::now())), bytes);
    let prefix = format!("{name}.");
    let mut kept: Vec<PathBuf> = std::fs::read_dir(&into)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_prefix(&prefix))
                .is_some_and(|rest| rest.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect();
    kept.sort();
    let extra = kept.len().saturating_sub(BACKUPS_KEPT);
    for old in &kept[..extra] {
        let _ = std::fs::remove_file(old);
    }
}
