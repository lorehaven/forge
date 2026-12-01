//! What `pulley run` and the REPL show of a sync: counts that move, the time it has taken and the time it still needs,
//! never a line per file.
//!
//! On a terminal one line is rewritten in place; anywhere else a line is written every half a minute. The time left is
//! judged from the bytes: what the dry run found to copy, against how fast it has gone so far.

use crate::config::Job;
use crate::daemon::format_duration;
use crate::rsync::{self, Changes, Ended, Plan, Said, Tally};
use crate::status::bytes;
use std::io::{IsTerminal, Write};
use std::time::{Duration, Instant};

/// How wide the line that moves may be: one column short of the narrowest usual terminal, so it never wraps.
pub const WIDTH: usize = 79;

/// How long a copy must have gone before its speed says anything about the time left.
const SETTLE: Duration = Duration::from_secs(5);

/// The longest time left that is written out.
const FOREVER: Duration = Duration::from_hours(999);

/// How often the line is rewritten on a terminal, and written anywhere else.
const REDRAW: Duration = Duration::from_secs(1);
const LOG_EVERY: Duration = Duration::from_secs(30);

/// How much longer a copy of `total` bytes needs when `done` of them took `elapsed`, or `None` while that cannot be told.
#[must_use]
pub fn time_left(done: u64, total: u64, elapsed: Duration) -> Option<Duration> {
    if done == 0 || total == 0 || elapsed < SETTLE {
        return None;
    }
    let left = u128::from(total.saturating_sub(done));
    let millis = elapsed.as_millis() * left / u128::from(done);
    Some(Duration::from_millis(
        u64::try_from(millis).unwrap_or(u64::MAX),
    ))
}

/// `done` as a percentage of `total`, at most 100.
#[must_use]
pub fn percent(done: u64, total: u64) -> u64 {
    if total == 0 {
        return 0;
    }
    let percent = u128::from(done) * 100 / u128::from(total);
    u64::try_from(percent.min(100)).unwrap_or(100)
}

/// As many of `parts`, most wanted first, as fit in [`WIDTH`].
fn fit(parts: &[String]) -> String {
    let mut line = String::new();
    for part in parts {
        let separator = if line.is_empty() { "  " } else { " | " };
        if line.chars().count() + separator.len() + part.chars().count() > WIDTH {
            break;
        }
        line.push_str(separator);
        line.push_str(part);
    }
    line
}

/// The line that moves during the dry run.
#[must_use]
pub fn scan_line(found: &Changes, elapsed: Duration) -> String {
    fit(&[
        format!("running {}", format_duration(elapsed)),
        format!(
            "found: new {}, changed {}, deleted {}",
            found.created, found.modified, found.deleted
        ),
    ])
}

/// A count in at most five characters: `9999`, `474k`, `4.0M`.
#[must_use]
pub fn short(count: usize) -> String {
    match count {
        0..10_000 => count.to_string(),
        10_000..1_000_000 => format!("{}k", count / 1000),
        _ => format!("{}.{}M", count / 1_000_000, count % 1_000_000 / 100_000),
    }
}

/// The line that moves during the sync of a job that `deletes` or does not. Counts too long for the line are shortened.
#[must_use]
pub fn sync_line(plan: &Plan, tally: &Tally, deletes: bool, elapsed: Duration) -> String {
    let (copied, rate) = tally.progress.map_or((0, 0), |p| (p.bytes, p.rate));
    // At a crawl the guess runs to numbers nobody can use, and the line has no room for them.
    let left = match time_left(copied, plan.bytes, elapsed) {
        None => "?".to_string(),
        Some(left) if left > FOREVER => ">999h".to_string(),
        Some(left) => format_duration(left),
    };
    let done = &tally.changes;
    let parts = |number: fn(usize) -> String| {
        let of = |done, planned| format!("{}/{}", number(done), number(planned));
        let mut counts = format!(
            "new {} mod {}",
            of(done.created, plan.changes.created),
            of(done.modified, plan.changes.modified)
        );
        if deletes {
            counts = format!("{counts} del {}", of(done.deleted, plan.changes.deleted));
        }
        [
            format!("run {}", format_duration(elapsed)),
            format!("left {left}"),
            format!("{}%", percent(copied, plan.bytes)),
            counts,
            format!("{}/s", bytes(rate)),
        ]
    };
    let full = parts(|count| count.to_string());
    // The counts are the fourth part: the line must hold at least that much.
    if fit(&full).contains(&full[3]) {
        fit(&full)
    } else {
        fit(&parts(short))
    }
}

/// What the dry run came to.
#[must_use]
pub fn scan_summary(plan: &Plan, deletes: bool, took: Duration) -> String {
    let found = &plan.changes;
    let gone = if deletes {
        format!("{} to delete", found.deleted)
    } else {
        format!(
            "{} only at the destination (kept: the job does not delete)",
            found.deleted
        )
    };
    format!(
        "  scan took {}: {} new, {} changed, {gone}; {} to copy",
        format_duration(took),
        found.created,
        found.modified,
        bytes(plan.bytes)
    )
}

/// What the sync did, or had done when it stopped.
#[must_use]
pub fn sync_summary(tally: &Tally, took: Duration) -> String {
    // The closing statistics are exact; a copy that was cut off has only its last progress.
    let copied = if tally.stats.bytes > 0 {
        tally.stats.bytes
    } else {
        tally.progress.map_or(0, |p| p.bytes)
    };
    let average = u128::from(copied) * 1000 / took.as_millis().max(1);
    let done = &tally.changes;
    format!(
        "{}: {} new, {} changed, {} deleted; copied {} at {}/s",
        format_duration(took),
        done.created,
        done.modified,
        done.deleted,
        bytes(copied),
        bytes(u64::try_from(average).unwrap_or(u64::MAX))
    )
}

/// A line of rsync's output that is a warning to pass on.
#[must_use]
pub fn is_notice(line: &str) -> bool {
    ["cannot delete", "skipping ", "IO error"]
        .iter()
        .any(|start| line.starts_with(start))
}

/// Runs rsync, keeping `line` of its tally up to date on standard output.
fn watch(
    command: &mut std::process::Command,
    line: impl Fn(&Tally, Duration) -> String,
) -> std::io::Result<(Ended, Tally, Duration)> {
    let terminal = std::io::stdout().is_terminal();
    let every = if terminal { REDRAW } else { LOG_EVERY };
    let started = Instant::now();
    let mut tally = Tally::default();
    // Nothing is drawn until rsync speaks: until then `ssh` may be asking for a password on this line.
    let mut connected = false;
    let draw = |text: String| {
        let mut out = std::io::stdout();
        let _ = if terminal {
            write!(out, "\r{text:<WIDTH$}")
        } else {
            writeln!(out, "{text}")
        };
        let _ = out.flush();
    };
    let clear = || {
        if terminal {
            print!("\r{:<WIDTH$}\r", "");
            let _ = std::io::stdout().flush();
        }
    };

    let ended = rsync::run_watched(command, every, |said| match said {
        Said::Line(text) => {
            connected = true;
            if is_notice(text) {
                clear();
                eprintln!("{text}");
            }
            tally.take(text);
        }
        Said::Complaint(text) => {
            clear();
            eprintln!("{text}");
        }
        Said::Tick => {
            if connected {
                draw(line(&tally, started.elapsed()));
            }
        }
    })?;

    clear();
    Ok((ended, tally, started.elapsed()))
}

fn failed(ended: &Ended) -> Box<dyn std::error::Error> {
    format!(
        "rsync exited with {} (what it complained of is above)",
        ended.status
    )
    .into()
}

/// The dry run of `job`, shown as it goes.
///
/// # Errors
/// If rsync cannot be started or fails.
pub fn scan(job: &Job) -> Result<Plan, Box<dyn std::error::Error>> {
    println!("Scanning for changes (dry run)");
    let (ended, tally, took) = watch(&mut rsync::scan_command(job), |tally, elapsed| {
        scan_line(&tally.changes, elapsed)
    })?;
    if !ended.status.success() {
        return Err(failed(&ended));
    }
    let plan = Plan {
        changes: tally.changes,
        bytes: tally.stats.bytes,
    };
    println!("{}", scan_summary(&plan, job.delete, took));
    Ok(plan)
}

/// The sync of `job`, which the dry run found to be `plan`, shown as it goes.
///
/// # Errors
/// If rsync cannot be started or fails.
pub fn sync(job: &Job, plan: &Plan) -> Result<(), Box<dyn std::error::Error>> {
    println!("Syncing");
    let (ended, tally, took) = watch(&mut rsync::update_command(job), |tally, elapsed| {
        sync_line(plan, tally, job.delete, elapsed)
    })?;
    if !ended.status.success() {
        println!("  stopped after {}", sync_summary(&tally, took));
        return Err(failed(&ended));
    }
    println!("  finished in {}", sync_summary(&tally, took));
    Ok(())
}
