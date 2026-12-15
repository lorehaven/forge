//! The programs foreman calls, and whether they are here.

use std::ffi::OsStr;
use std::path::PathBuf;

use quench_core::{Result, bail};

use crate::estate::Estate;
use crate::{process, ui};

/// Every program foreman runs itself, and what for.
pub const PROGRAMS: [(&str, &str); 5] = [
    ("docker", "the containers under the services"),
    ("curl", "the health checks a start waits for"),
    ("sh", "tasks and hooks"),
    ("pgrep", "finding what a stop left running"),
    ("tail", "following a log"),
];

/// The file `program` is in `path` (the form of `PATH`), if it is there and may be executed.
#[must_use]
pub fn find(program: &str, path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .map(|dir| dir.join(program))
        .find(|file| {
            let Ok(found) = std::fs::metadata(file) else {
                return false;
            };
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                found.is_file() && found.permissions().mode() & 0o111 != 0
            }
            #[cfg(not(unix))]
            {
                found.is_file()
            }
        })
}

/// Which of `needed` are not in `path`, each with what it is for.
#[must_use]
pub fn missing<'a>(needed: &[&'a str], path: &OsStr) -> Vec<(&'a str, &'static str)> {
    needed
        .iter()
        .filter(|program| find(program, path).is_none())
        .map(|program| {
            let purpose = PROGRAMS
                .iter()
                .find(|(name, _)| name == program)
                .map_or("", |(_, purpose)| purpose);
            (*program, purpose)
        })
        .collect()
}

/// What a start cannot do without, checked before it starts anything.
///
/// # Errors
/// Names every program that is missing.
pub fn require_for_start(estate: &Estate) -> Result<()> {
    let mut needed = vec!["curl", "sh"];
    if !estate.config.containers.is_empty() {
        needed.push("docker");
    }
    let gone = missing(&needed, &std::env::var_os("PATH").unwrap_or_default());
    if gone.is_empty() {
        return Ok(());
    }
    let list: Vec<String> = gone
        .iter()
        .map(|(program, purpose)| format!("{program} (for {purpose})"))
        .collect();
    bail!(
        "not on PATH: {}; `foreman doctor` shows the rest",
        list.join(", ")
    )
}

/// `foreman doctor`: one line per program, and whether the docker daemon answers. Exit code 1 when something is wrong.
#[must_use]
pub fn doctor() -> u8 {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut wrong = false;
    for (program, purpose) in PROGRAMS {
        if let Some(found) = find(program, &path) {
            ui::ok(program, found.display().to_string());
        } else {
            ui::error(program, format!("not on PATH, needed for {purpose}"));
            wrong = true;
        }
    }
    if find("docker", &path).is_some() {
        if let Ok((true, version)) =
            process::capture("docker", &["version", "--format", "{{.Server.Version}}"])
        {
            ui::ok("docker daemon", version);
        } else {
            ui::error(
                "docker daemon",
                "does not answer (is it running, and may you use it?)",
            );
            wrong = true;
        }
    }
    u8::from(wrong)
}
