//! Updating pulley from the crate registry, when Gantry asks (`update`): `cargo install`, then a restart as the new one.
//!
//! The device builds the new version itself, so it needs Rust (and, on Windows, the MSVC build tools); nothing else is
//! needed, not even the registry in cargo's settings, since the index is given on the command line. Only a pulley that
//! runs from cargo's own bin directory updates: the one cargo replaces is then the one that is restarted.
//!
//! The restart waits until no sync is running. On Unix the process becomes the new program in place (`exec`: same process
//! id, so systemd and runit see nothing); on Windows the new one is started and the old one ends. Windows does not let a
//! running program be overwritten, but it lets it be renamed: the running `pulley.exe` is moved aside as `pulley.old.exe`
//! before cargo writes the new one, and put back if the install fails. The next start removes it.

use crate::rsync::{Said, run_watched};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// The registry pulley is published to, as cargo takes it with `--index`.
pub const REGISTRY_INDEX: &str = "sparse+https://ennor.ddns.net/warehouse/index/";

/// Whether version `a` is newer than `b` (`major.minor.patch`; anything after `-` or `+` is ignored). What does not read
/// as a version is never newer.
#[must_use]
pub fn is_newer(a: &str, b: &str) -> bool {
    match (version_parts(a), version_parts(b)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

fn version_parts(version: &str) -> Option<(u64, u64, u64)> {
    let core = version.trim().split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|part| part.parse::<u64>().ok());
    let parsed = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(parsed)
}

/// The version `cargo search` lists for `pulley`: from its line `pulley = "0.1.23"    # ...`.
#[must_use]
pub fn searched_version(output: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let rest = line
            .trim()
            .strip_prefix("pulley")?
            .trim_start()
            .strip_prefix('=')?;
        let quoted = rest.trim_start().strip_prefix('"')?;
        quoted.split('"').next().map(str::to_string)
    })
}

/// The version a `pulley --version` printed (`pulley 0.1.23`).
#[must_use]
pub fn printed_version(output: &str) -> Option<String> {
    output
        .split_whitespace()
        .skip_while(|word| *word != "pulley")
        .nth(1)
        .map(str::to_string)
}

/// Cargo's home: `CARGO_HOME`, else `~/.cargo`.
fn cargo_home() -> Option<PathBuf> {
    std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| crate::config::home_dir().map(|home| home.join(".cargo")))
}

/// Where `cargo install` puts programs: `CARGO_INSTALL_ROOT/bin`, else cargo's home's `bin`.
#[must_use]
pub fn install_dir() -> Option<PathBuf> {
    std::env::var_os("CARGO_INSTALL_ROOT")
        .map(|root| PathBuf::from(root).join("bin"))
        .or_else(|| cargo_home().map(|home| home.join("bin")))
}

/// The cargo to run: the one in cargo's home (a service's `PATH` often lacks it), else `cargo` from `PATH`.
#[must_use]
pub fn cargo() -> PathBuf {
    let name = if cfg!(windows) { "cargo.exe" } else { "cargo" };
    cargo_home()
        .map(|home| home.join("bin").join(name))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("cargo"))
}

/// The running program's path. On Linux a program replaced while it runs reads as `... (deleted)`: that is cut off.
///
/// # Errors
/// The system does not say.
pub fn running_program() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let shown = exe.to_string_lossy();
    Ok(shown
        .strip_suffix(" (deleted)")
        .map_or_else(|| exe.clone(), PathBuf::from))
}

/// Whether `program` is the one `cargo install` replaces, in `dir`.
#[must_use]
pub fn installed_by_cargo(program: &Path, dir: &Path) -> bool {
    let canonical =
        |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    program
        .parent()
        .is_some_and(|parent| canonical(parent) == canonical(dir))
}

/// Where the running `pulley.exe` is moved while cargo writes the new one (Windows).
#[must_use]
pub fn set_aside(program: &Path) -> PathBuf {
    program.with_file_name(if cfg!(windows) {
        "pulley.old.exe"
    } else {
        "pulley.old"
    })
}

/// Removes what an update on Windows left: the old program, moved aside. Called when the daemon starts.
pub fn tidy() {
    if let Ok(program) = running_program() {
        let _ = std::fs::remove_file(set_aside(&program));
    }
}

/// Runs `command`, giving every line it prints to `say`; fails with the last lines of its complaints.
fn run(command: &mut Command, say: &mut dyn FnMut(&str)) -> Result<(), String> {
    let ended = run_watched(command, Duration::from_secs(1), |said| match said {
        Said::Line(line) | Said::Complaint(line) => say(line),
        Said::Tick => {}
    })
    .map_err(|e| format!("cannot run {command:?}: {e}"))?;
    if ended.status.success() {
        Ok(())
    } else {
        Err(format!("{} ({})", ended.tail.join(" | "), ended.status))
    }
}

/// What came of an update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Updated {
    /// This is the newest: nothing was installed.
    Current(String),
    /// The new version is installed: the program at this path is to be restarted.
    Installed { version: String, program: PathBuf },
}

/// Installs the newest pulley, if it is newer than this one.
///
/// # Errors
/// Why not: cargo is missing, the registry cannot be reached, the install failed, pulley does not run from cargo's bin
/// directory, or the program installed is not the version expected.
pub fn install(say: &mut dyn FnMut(&str)) -> Result<Updated, String> {
    let current = env!("CARGO_PKG_VERSION");
    let program =
        running_program().map_err(|e| format!("cannot tell where pulley runs from: {e}"))?;
    let dir = install_dir().ok_or("there is no home directory, so no cargo bin directory")?;
    if !installed_by_cargo(&program, &dir) {
        return Err(format!(
            "pulley runs from {}, but cargo installs to {}: install it with `cargo install pulley --index {REGISTRY_INDEX}` so it can update itself",
            program.display(),
            dir.display()
        ));
    }
    let cargo = cargo();
    say(&format!("this is pulley {current}; asking the registry"));
    let searched = Command::new(&cargo)
        .args([
            "search",
            "pulley",
            "--limit",
            "1",
            "--index",
            REGISTRY_INDEX,
        ])
        .output()
        .map_err(|e| {
            format!(
                "cannot run cargo ({}): {e}; is Rust installed?",
                cargo.display()
            )
        })?;
    if !searched.status.success() {
        return Err(format!(
            "cargo search failed: {}",
            String::from_utf8_lossy(&searched.stderr).trim()
        ));
    }
    let latest = searched_version(&String::from_utf8_lossy(&searched.stdout))
        .ok_or("the registry has no pulley")?;
    if !is_newer(&latest, current) {
        say(&format!(
            "pulley {current} is the newest (the registry has {latest})"
        ));
        return Ok(Updated::Current(current.to_string()));
    }

    say(&format!(
        "installing pulley {latest}; cargo builds it, which takes a few minutes"
    ));
    let aside = set_aside(&program);
    if cfg!(windows) {
        let _ = std::fs::remove_file(&aside);
        std::fs::rename(&program, &aside)
            .map_err(|e| format!("cannot move {} aside: {e}", program.display()))?;
    }
    let installed = run(
        Command::new(&cargo).args([
            "install",
            "pulley",
            "--version",
            &latest,
            "--index",
            REGISTRY_INDEX,
            "--force",
        ]),
        say,
    );
    if let Err(e) = installed {
        if cfg!(windows) && !program.exists() {
            let _ = std::fs::rename(&aside, &program);
        }
        return Err(format!("cargo install failed: {e}"));
    }

    let printed = Command::new(&program)
        .arg("--version")
        .output()
        .map_err(|e| format!("the new pulley does not start: {e}"))?;
    let version = printed_version(&String::from_utf8_lossy(&printed.stdout)).unwrap_or_default();
    if version != latest {
        return Err(format!(
            "{} says it is `{version}`, not {latest}: not restarting",
            program.display()
        ));
    }
    say(&format!(
        "installed pulley {latest}; restarting once no sync is running"
    ));
    Ok(Updated::Installed { version, program })
}

/// Becomes `program`, with the arguments this one was started with: the restart after an update. Returns only if it
/// could not.
#[must_use]
pub fn relaunch(program: &Path) -> std::io::Error {
    let mut command = Command::new(program);
    command.args(std::env::args_os().skip(1));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.exec()
    }
    #[cfg(not(unix))]
    {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP: it outlives this one, and its console.
            command.creation_flags(0x0000_0008 | 0x0000_0200);
        }
        match command.spawn() {
            Ok(_) => std::process::exit(0),
            Err(e) => e,
        }
    }
}
