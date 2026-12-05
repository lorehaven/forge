use crate::agent::{AgentConfig, HttpLink};
use crate::config::{Config, Job};
use crate::job_log;
use crate::paths;
use crate::remote::Device;
use crate::rsync;
use crate::source::{self, Availability};
use crate::state::{Outcome, Recording, Store};
use forge_tui::console::{Tone, print_status};
use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_secs(1);

/// How often a source that is not there is looked at again, at most. A source that comes back is synced within this, not
/// after the job's own interval, which may be long.
const RECHECK: Duration = Duration::from_secs(60);

/// Syncs one job.
pub type Runner<'a> = &'a dyn Fn(&Job) -> Result<(), Box<dyn std::error::Error>>;

/// A [`Runner`] that several workers may call at once.
pub type SharedRunner<'a> = &'a (dyn Fn(&Job) -> Result<(), Box<dyn std::error::Error>> + Sync);

/// What the daemon remembers about its jobs between passes.
#[derive(Debug, Default)]
pub struct Watch {
    /// When each job last started a sync. A job whose source was not there has not started one, so it stays due.
    pub last_run: HashMap<String, Instant>,
    /// What the last check of each job's source found. A job missing here has not been checked yet.
    pub availability: HashMap<String, Availability>,
    /// Until when a job whose source was not there is left alone.
    next_check: HashMap<String, Instant>,
}

/// Something a pass has to tell the person. The state machine returns these instead of printing them, so it can be tested
/// without a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The source stopped being there, or stopped being there in another way. Said once, not on every check.
    Unavailable { job: String, why: Availability },
    /// A source that was not there is again.
    Recovered { job: String },
    /// A sync started and failed.
    Failed { job: String, error: String },
}

/// The jobs that have an `interval`, with it.
fn watched(config: &Config) -> Vec<(Job, Duration)> {
    config
        .jobs
        .iter()
        .filter_map(|j| {
            j.interval
                .map(|secs| (j.clone(), Duration::from_secs(secs)))
        })
        .collect()
}

/// Says what is about to be watched, and answers it grouped by destination; empty when nothing has an `interval`.
fn announce_jobs(config: &Config) -> Vec<Vec<(Job, Duration)>> {
    let jobs = watched(config);
    if jobs.is_empty() {
        print_status(
            Tone::Warn,
            "daemon",
            "no jobs have `interval` set; nothing to watch. add `interval = <seconds>` to a job to include it.",
        );
        return Vec::new();
    }
    print_status(
        Tone::Info,
        "daemon",
        &format!("watching {} job(s)", jobs.len()),
    );
    for (job, interval) in &jobs {
        println!("  {} - every {}s", job.id, interval.as_secs());
    }
    let groups = group_by_dest(&jobs);
    for group in groups.iter().filter(|group| group.len() > 1) {
        let ids: Vec<&str> = group.iter().map(|(job, _)| job.id.as_str()).collect();
        println!(
            "  {} share a destination, so they run one after another",
            ids.join(", ")
        );
    }
    println!();
    groups
}

/// Runs the daemon without an agent: every job that has an `interval`.
///
/// # Errors
/// A worker died; see [`serve`].
pub fn run(config: &Config) -> Result<(), Box<dyn std::error::Error>> {
    let groups = announce_jobs(config);
    if groups.is_empty() {
        return Ok(());
    }
    serve(
        &groups,
        &AtomicBool::new(false),
        TICK,
        &source::check,
        &run_job,
    )
}

/// Runs the daemon with the agent beside the jobs (see [`crate::agent`]): until killed, or a worker dies.
///
/// The jobs start again whenever the configuration is reloaded from Gantry. A configuration that does not load, or has no
/// job with an `interval`, leaves the agent alone running, so the device stays in sight and says why it runs nothing.
///
/// # Errors
/// The agent could not set up its HTTPS client, or a worker died.
pub fn run_with_agent(
    agent: AgentConfig,
    jobs: Result<Config, String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let link = HttpLink::new(agent.clone())?;
    print_status(
        Tone::Info,
        "agent",
        &format!("reporting to {} as `{}`", agent.server, agent.device),
    );
    crate::update::tidy();
    let device = Device::new(agent, jobs);
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| crate::agent::serve(&link, &device, &stop));
        let outcome = supervise(&device, TICK, &source::check, &run_job);
        // Only a dead worker ends it: the agent goes too, so the service manager restarts it all.
        stop.store(true, Ordering::SeqCst);
        outcome
    })
}

/// The job workers of a daemon with an agent: started with the configuration as loaded, stopped and started again on
/// every reload.
///
/// # Errors
/// A worker died; see [`serve`].
pub fn supervise(
    device: &Device,
    tick: Duration,
    probe: &(dyn Fn(&Job) -> Availability + Sync),
    run: SharedRunner<'_>,
) -> Result<(), Box<dyn std::error::Error>> {
    loop {
        let groups = match device.jobs() {
            Ok(config) => announce_jobs(&config),
            Err(e) => {
                print_status(Tone::Error, "config", &format!("failed to load: {e}"));
                Vec::new()
            }
        };
        if groups.is_empty() {
            while !device.restart.load(Ordering::SeqCst) {
                std::thread::sleep(tick);
            }
        } else {
            serve(&groups, &device.restart, tick, probe, run)?;
        }
        device.restart.store(false, Ordering::SeqCst);
        // An update: the workers stay stopped until the restart (or start again if it could not be done).
        if device.relaunch().is_some() {
            print_status(Tone::Info, "daemon", "job workers stopped for the restart");
            device.set_parked(true);
            while device.relaunch().is_some() {
                std::thread::sleep(tick);
            }
            device.set_parked(false);
        }
        print_status(Tone::Info, "daemon", "configuration reloaded");
    }
}

/// Whether no sync is running in this process.
#[must_use]
pub fn idle() -> bool {
    BUSY.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_empty()
}

/// After an update: waits until the workers have stopped and no sync runs, then becomes the new program. Returns only if
/// that failed, having set the workers going again.
pub fn restart_after_update(device: &Device, program: &std::path::Path, tick: Duration) {
    while !(device.is_parked() && idle()) {
        std::thread::sleep(tick);
    }
    print_status(
        Tone::Info,
        "daemon",
        &format!("restarting as {}", program.display()),
    );
    let error = crate::update::relaunch(program);
    print_status(
        Tone::Error,
        "daemon",
        &format!(
            "could not restart as {}: {error}; carrying on",
            program.display()
        ),
    );
    device.resume();
}

/// Destinations being synced to now, by anyone in this process: the workers and commands from Gantry.
static BUSY: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// A destination taken; given back when dropped.
#[derive(Debug)]
pub struct Busy(String);

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.0);
    }
}

/// Takes `job`'s destination for a sync; `None` while another sync to it runs (two rsyncs into one place fight).
#[must_use]
pub fn claim(job: &Job) -> Option<Busy> {
    let key = job.dest.trim_end_matches(['/', '\\']).to_string();
    BUSY.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(key.clone())
        .then(|| Busy(key))
}

/// The jobs split into groups that may run at the same time: one group per destination.
///
/// Jobs that write to the same destination must not, so they share a group, in the order given; every other job has its
/// own, so a copy that takes hours does not hold up the rest.
#[must_use]
pub fn group_by_dest(jobs: &[(Job, Duration)]) -> Vec<Vec<(Job, Duration)>> {
    let mut groups: Vec<(String, Vec<(Job, Duration)>)> = Vec::new();
    for (job, interval) in jobs {
        let key = paths::for_rsync(&job.dest)
            .trim_end_matches('/')
            .to_string();
        match groups.iter_mut().find(|(found, _)| *found == key) {
            Some((_, group)) => group.push((job.clone(), *interval)),
            None => groups.push((key, vec![(job.clone(), *interval)])),
        }
    }
    groups.into_iter().map(|(_, group)| group).collect()
}

/// Watches every group, each on a thread of its own, until `stop` is set (never, for the daemon).
///
/// `probe` finds out whether a source is there and `run` syncs a job; both are called from several threads at once.
///
/// # Errors
/// If a worker died (it panicked): the others are stopped too, so a service manager restarts the whole daemon instead of
/// leaving some jobs silently unwatched.
pub fn serve(
    groups: &[Vec<(Job, Duration)>],
    stop: &AtomicBool,
    tick: Duration,
    probe: &(dyn Fn(&Job) -> Availability + Sync),
    run: SharedRunner<'_>,
) -> Result<(), Box<dyn std::error::Error>> {
    let crashed = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for group in groups {
            let crashed = &crashed;
            scope.spawn(move || {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    watch_group(group, stop, tick, probe, run);
                }));
                if outcome.is_err() {
                    print_status(
                        Tone::Error,
                        "daemon",
                        "a worker stopped unexpectedly; stopping so it can be restarted",
                    );
                    crashed.store(true, Ordering::SeqCst);
                    stop.store(true, Ordering::SeqCst);
                }
            });
        }
    });
    if crashed.load(Ordering::SeqCst) {
        Err("a worker stopped unexpectedly".into())
    } else {
        Ok(())
    }
}

/// The loop of one worker: its jobs, passed over once a tick.
fn watch_group(
    group: &[(Job, Duration)],
    stop: &AtomicBool,
    tick: Duration,
    probe: &(dyn Fn(&Job) -> Availability + Sync),
    run: SharedRunner<'_>,
) {
    let jobs: Vec<(&Job, Duration)> = group
        .iter()
        .map(|(job, interval)| (job, *interval))
        .collect();
    let mut watch = Watch::default();
    while !stop.load(Ordering::SeqCst) {
        report(&poll_once(&jobs, &mut watch, Instant::now(), probe, run));
        std::thread::sleep(tick);
    }
}

/// Says what a pass found, on the terminal and in the job's log.
pub fn report(events: &[Event]) {
    for event in events {
        match event {
            Event::Unavailable { job, why } => {
                let reason = why.reason();
                print_status(
                    Tone::Warn,
                    "daemon",
                    &format!(
                        "job `{job}`: source not available ({reason}); checking again, nothing is synced meanwhile"
                    ),
                );
                job_log::append(job, &format!("source not available: {reason}"));
                note_source(job, why.kind(), reason);
            }
            Event::Recovered { job } => {
                print_status(
                    Tone::Info,
                    "daemon",
                    &format!("job `{job}`: source is available again"),
                );
                job_log::append(job, "source is available again");
                note_source(job, "ready", "");
            }
            Event::Failed { job, error } => {
                print_status(
                    Tone::Error,
                    "daemon",
                    &format!("job `{job}` failed: {error}"),
                );
            }
        }
    }
}

/// Keeps what a look at a source found, for `pulley status` and the agent's report. Best-effort, like the job log.
fn note_source(job: &str, kind: &str, reason: &str) {
    if let Some(store) = Store::global() {
        store.note_source(job, kind, reason);
    }
}

/// One pass over `jobs`: for each that is due, look at its source; sync it if the source is there, otherwise leave the
/// destination alone and look again soon.
///
/// `probe` finds out whether a source is there and `run` syncs a job; they are parameters so a pass can be tested without
/// rsync or a network. The loop body of [`run`].
pub fn poll_once(
    jobs: &[(&Job, Duration)],
    watch: &mut Watch,
    now: Instant,
    probe: &dyn Fn(&Job) -> Availability,
    run: Runner<'_>,
) -> Vec<Event> {
    let mut events = Vec::new();
    for (job, interval) in jobs {
        let id = &job.id;
        if !is_due(watch.last_run.get(id).copied(), now, *interval) {
            continue;
        }
        if watch.next_check.get(id).is_some_and(|until| now < *until) {
            continue;
        }

        let found = probe(job);
        let before = watch.availability.insert(id.clone(), found.clone());
        if !found.is_ready() {
            // Not started, so still due: it syncs as soon as the source is back, however long its interval is.
            watch
                .next_check
                .insert(id.clone(), now + RECHECK.min(*interval));
            if before.is_none_or(|before| !before.same_kind(&found)) {
                events.push(Event::Unavailable {
                    job: id.clone(),
                    why: found,
                });
            }
            continue;
        }
        watch.next_check.remove(id);
        if before.is_some_and(|before| !before.is_ready()) {
            events.push(Event::Recovered { job: id.clone() });
        }

        watch.last_run.insert(id.clone(), now);
        if let Err(error) = run(job) {
            // A host that went away mid-sync fails the sync. If that is why, it is not a failed job but a source that is not
            // there: the job stays due and is looked at again in a minute, so it resumes as soon as the host is back, not
            // after its whole interval.
            let after = probe(job);
            if after.is_ready() {
                events.push(Event::Failed {
                    job: id.clone(),
                    error: error.to_string(),
                });
            } else {
                // Work is left undone, so it is due again as soon as the source is back, whatever the last run was.
                watch.last_run.remove(id);
                watch.availability.insert(id.clone(), after.clone());
                watch
                    .next_check
                    .insert(id.clone(), now + RECHECK.min(*interval));
                events.push(Event::Unavailable {
                    job: id.clone(),
                    why: after,
                });
            }
        }
    }
    events
}

/// Whether a job with this interval, last run at `last_run` (never, if
/// `None`), is due to run again as of `now`.
#[must_use]
pub fn is_due(last_run: Option<Instant>, now: Instant, interval: Duration) -> bool {
    last_run.is_none_or(|last| now.duration_since(last) >= interval)
}

/// Syncs one job as the daemon does: what happened, in the job's log and as one line on the terminal.
///
/// No line per file and no progress; the terminal line ends up in the journal. A job whose destination is being synced to
/// (a run from Gantry) waits for the next pass.
pub fn run_job(job: &Job) -> Result<(), Box<dyn std::error::Error>> {
    let Some(_busy) = claim(job) else {
        return Ok(());
    };
    sync_job(job, &mut |_| {})
}

/// [`run_job`] for a caller that has taken the destination ([`claim`]), telling `say` what the job's log is told.
///
/// # Errors
/// The dry run or the sync failed.
pub fn sync_job(job: &Job, say: &mut dyn FnMut(&str)) -> Result<(), Box<dyn std::error::Error>> {
    let mut log = |line: &str| {
        job_log::append(&job.id, line);
        say(line);
    };
    print_status(Tone::Info, "daemon", &format!("running job `{}`", job.id));
    log("running job");
    // The daemon runs a job only once its source was found there.
    note_source(&job.id, "ready", "");
    let mut recording = Recording::begin(&job.id);

    let plan = match rsync::scan(job) {
        Ok(plan) => plan,
        Err(e) => {
            log(&format!("dry-run failed: {e}"));
            recording.finish(Outcome::Failed, 0, 0, &e.to_string());
            return Err(e);
        }
    };
    let changes = plan.changes;
    recording.expect(plan.bytes);
    recording.scanned(
        changes.created as u64,
        changes.modified as u64,
        changes.deleted as u64,
    );

    if changes.total() == 0 {
        log("no changes");
        recording.finish(Outcome::NoChanges, 0, 0, "");
        return Ok(());
    }

    let what = changes.describe();
    log(&format!("changes detected ({what}), syncing"));
    let started = Instant::now();
    let stats =
        match rsync::update_measured(job, |p| recording.progress(p.bytes, p.percent, p.rate)) {
            Ok(stats) => stats,
            Err(e) => {
                log(&format!("sync failed: {e}"));
                recording.finish(Outcome::Failed, 0, 0, &e.to_string());
                return Err(e);
            }
        };

    let took = format_duration(started.elapsed());
    log(&format!(
        "sync completed in {took}: {} file(s), {} bytes",
        stats.files, stats.bytes
    ));
    recording.finish(Outcome::Synced, stats.files, stats.bytes, "");
    print_status(
        Tone::Success,
        "daemon",
        &format!("job `{}`: {what}; synced in {took}", job.id),
    );
    Ok(())
}

/// `45s`, `4m12s`, `3h05m`: whole seconds, and only the units that matter.
#[must_use]
pub fn format_duration(took: Duration) -> String {
    let secs = took.as_secs();
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m{:02}s", secs / 60, secs % 60),
        _ => format!("{}h{:02}m", secs / 3600, secs % 3600 / 60),
    }
}
