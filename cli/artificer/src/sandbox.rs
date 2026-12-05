//! Where code a model wrote runs. Every build, test and program run goes through [`confined`]:
//!
//! * **bubblewrap**: the process sees the system and the toolchain read-only, can write only to the directories it is
//!   given (the project, the build directory) and a private `/tmp`, has an empty home directory, no network and only the
//!   environment variables a build needs;
//! * **a systemd scope**: one memory limit for everything it starts, together;
//! * **prlimit**: a memory limit per process, so that the usual runaway allocation fails with a message instead.
//!
//! Dependencies are downloaded *outside* the sandbox by `cargo fetch`, which runs none of their code. It is started in
//! `/`, so that a `.cargo/config.toml` or toolchain file inside the project (which a model may have written) is not read
//! by anything that runs unconfined.

use crate::config::{Gate, Sandbox};
use quench_core::bail;
use quench_core::error::Result;
use quench_serde::Value;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use tokio::process::Command;

/// What this machine offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Available {
    pub bwrap: bool,
    /// A memory limit for a whole tree needs the user's systemd.
    pub scope: bool,
}

fn succeeds(program: &str, args: &[&str]) -> bool {
    std::process::Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Probed once per process by actually trying both.
pub fn available() -> Available {
    static FOUND: OnceLock<Available> = OnceLock::new();
    *FOUND.get_or_init(|| Available {
        bwrap: succeeds(
            "bwrap",
            &[
                "--unshare-all",
                "--ro-bind",
                "/",
                "/",
                "--proc",
                "/proc",
                "--dev",
                "/dev",
                "true",
            ],
        ),
        scope: succeeds(
            "systemd-run",
            &["--user", "--scope", "--quiet", "--collect", "--", "true"],
        ),
    })
}

/// Whether commands of this configuration run confined. `sandbox = "on"` on a machine that cannot do it is an error.
pub fn active(gate: &Gate) -> Result<bool> {
    match gate.sandbox {
        Sandbox::Off => Ok(false),
        Sandbox::Auto => Ok(available().bwrap),
        Sandbox::On if available().bwrap => Ok(true),
        Sandbox::On => {
            bail!("[gate] sandbox = \"on\", but bubblewrap (`bwrap`) cannot create a sandbox here")
        }
    }
}

/// What to tell about a run whose code was meant to be confined and cannot be.
#[must_use]
pub fn missing(gate: &Gate) -> Option<String> {
    (gate.sandbox == Sandbox::Auto && !available().bwrap).then(|| {
        "generated code ran WITHOUT a sandbox: bubblewrap (`bwrap`) cannot create one on this machine".to_string()
    })
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/root"), PathBuf::from)
}

fn cargo_home() -> PathBuf {
    std::env::var_os("CARGO_HOME").map_or_else(|| home().join(".cargo"), PathBuf::from)
}

fn rustup_home() -> PathBuf {
    std::env::var_os("RUSTUP_HOME").map_or_else(|| home().join(".rustup"), PathBuf::from)
}

/// `path` as the sandbox needs it: absolute, with symlinks resolved where it exists.
fn absolute(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| {
        std::env::current_dir().map_or_else(|_| path.to_path_buf(), |d| d.join(path))
    })
}

/// One command to confine.
#[derive(Debug)]
pub struct Confined<'a> {
    /// The working directory; writable.
    pub dir: &'a Path,
    /// Further writable directories (they are created).
    pub write: Vec<PathBuf>,
    /// Further readable paths.
    pub read: Vec<PathBuf>,
    pub env: Vec<(&'a str, OsString)>,
}

impl<'a> Confined<'a> {
    #[must_use]
    pub const fn new(dir: &'a Path) -> Self {
        Self {
            dir,
            write: Vec::new(),
            read: Vec::new(),
            env: Vec::new(),
        }
    }
}

/// The arguments of `bwrap` for a command; the program and its arguments follow them.
fn bwrap_args(gate: &Gate, spec: &Confined<'_>) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    let mut push = |parts: &[&OsStr]| args.extend(parts.iter().map(|p| p.to_os_string()));
    let s = |x: &'static str| OsStr::new(x);
    push(&[s("--unshare-all"), s("--die-with-parent"), s("--clearenv")]);
    push(&[s("--ro-bind"), s("/usr"), s("/usr")]);
    for (target, link) in [
        ("usr/bin", "/bin"),
        ("usr/lib", "/lib"),
        ("usr/lib", "/lib64"),
        ("usr/bin", "/sbin"),
    ] {
        match std::fs::read_link(link) {
            Ok(_) => push(&[s("--symlink"), s(target), s(link)]),
            // a system that keeps real directories there
            Err(_) => push(&[s("--ro-bind-try"), s(link), s(link)]),
        }
    }
    for path in ["/etc", "/opt"] {
        push(&[s("--ro-bind-try"), s(path), s(path)]);
    }
    push(&[
        s("--proc"),
        s("/proc"),
        s("--dev"),
        s("/dev"),
        s("--tmpfs"),
        s("/tmp"),
    ]);
    let (home, cargo, rustup) = (home(), cargo_home(), rustup_home());
    push(&[s("--tmpfs"), home.as_os_str()]);
    for path in [&cargo, &rustup] {
        push(&[s("--ro-bind-try"), path.as_os_str(), path.as_os_str()]);
    }
    // registry tokens are for fetching, which happens outside
    for secret in ["credentials.toml", "credentials"] {
        let path = cargo.join(secret);
        if path.exists() {
            push(&[s("--ro-bind"), s("/dev/null"), path.as_os_str()]);
        }
    }
    for path in gate
        .sandbox_read
        .iter()
        .map(PathBuf::from)
        .chain(spec.read.iter().cloned())
    {
        let path = absolute(&path);
        push(&[s("--ro-bind-try"), path.as_os_str(), path.as_os_str()]);
    }
    for path in spec.write.iter().map(PathBuf::as_path).chain([spec.dir]) {
        let _ = std::fs::create_dir_all(path);
        let path = absolute(path);
        push(&[s("--bind"), path.as_os_str(), path.as_os_str()]);
    }
    push(&[s("--chdir"), absolute(spec.dir).as_os_str()]);
    let path = format!("{}:/usr/bin:/bin", cargo.join("bin").display());
    let mut env: Vec<(&str, OsString)> = vec![
        ("PATH", path.into()),
        ("HOME", home.clone().into()),
        ("CARGO_HOME", cargo.clone().into()),
        ("RUSTUP_HOME", rustup.clone().into()),
        ("CARGO_NET_OFFLINE", "true".into()),
        ("CARGO_TERM_COLOR", "never".into()),
    ];
    for kept in ["LANG", "RUSTUP_TOOLCHAIN"] {
        if let Some(value) = std::env::var_os(kept) {
            env.push((kept, value));
        }
    }
    env.extend(spec.env.iter().cloned());
    for (name, value) in env {
        push(&[s("--setenv"), OsStr::new(name), &value]);
    }
    args
}

/// A command that runs `program` under the limits of `gate`: confined when the sandbox is [`active`], and in any case
/// with the memory limit per process.
///
/// Core dumps are off, so an abort does not write gigabytes to disk.
#[allow(clippy::needless_pass_by_value)] // the spec is built for the call and not used again
pub fn confined(gate: &Gate, program: impl AsRef<OsStr>, spec: Confined<'_>) -> Result<Command> {
    let confine = active(gate)?;
    let mut words: Vec<OsString> = Vec::new();
    if confine && gate.tree_memory_mb > 0 && available().scope {
        words.extend(
            [
                "systemd-run",
                "--user",
                "--scope",
                "--quiet",
                "--collect",
                "-p",
            ]
            .map(OsString::from),
        );
        words.push(format!("MemoryMax={}M", gate.tree_memory_mb).into());
        words.extend(["-p", "MemorySwapMax=0", "--"].map(OsString::from));
    }
    if confine {
        words.push("bwrap".into());
        words.extend(bwrap_args(gate, &spec));
        words.push("--".into());
    }
    if gate.memory_mb > 0 {
        words.push("prlimit".into());
        words.push(format!("--data={}", gate.memory_mb.saturating_mul(1 << 20)).into());
        words.extend(["--core=0", "--"].map(OsString::from));
    }
    words.push(program.as_ref().to_os_string());
    let mut cmd = Command::new(&words[0]);
    cmd.args(&words[1..]);
    cmd.current_dir(spec.dir);
    if !confine {
        forget_coverage(&mut cmd);
        for (name, value) in &spec.env {
            cmd.env(name, value);
        }
    }
    Ok(cmd)
}

/// Environment that `cargo llvm-cov` sets for the build it measures. A command started without the sandbox (which clears
/// the environment) would inherit it: generated code would be built through llvm-cov's rustc wrapper (which adds its
/// own error lines to cargo's output), instrumented, and write profiles into the measured workspace.
const COVERAGE_ENV: [&str; 3] = ["LLVM_PROFILE_FILE", "CARGO_LLVM_COV", "__CARGO_LLVM_COV"];

/// Drop `cargo llvm-cov`'s environment from an unconfined command, putting back the rustc wrapper it replaced.
fn forget_coverage(cmd: &mut Command) {
    let wrapped = std::env::var_os("__CARGO_LLVM_COV_RUSTC_WRAPPER").is_some();
    for (name, _) in std::env::vars_os() {
        if name
            .to_str()
            .is_some_and(|n| COVERAGE_ENV.iter().any(|p| n.starts_with(p)))
        {
            cmd.env_remove(&name);
        }
    }
    if wrapped {
        match std::env::var_os("__CARGO_LLVM_COV_RUSTC_WRAPPER_PRE_EXISTING") {
            Some(earlier) if !earlier.is_empty() => cmd.env("RUSTC_WRAPPER", earlier),
            _ => cmd.env_remove("RUSTC_WRAPPER"),
        };
    }
}

/// The directories of the packages a project is built from that live outside it: its workspace and path dependencies.
/// Read from `cargo metadata`, run in `/`.
pub fn local_sources(metadata: &Value) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = metadata["workspace_root"]
        .as_str()
        .map(PathBuf::from)
        .into_iter()
        .collect();
    for package in metadata["packages"].as_array().into_iter().flatten() {
        if package["source"].is_null()
            && let Some(dir) = package["manifest_path"]
                .as_str()
                .and_then(|m| Path::new(m).parent())
        {
            found.push(dir.to_path_buf());
        }
    }
    found.sort();
    found.dedup();
    found
}

async fn unconfined_cargo(args: &[&str], manifest: &Path, secs: u64) -> Option<Vec<u8>> {
    let mut cmd = Command::new("cargo");
    cmd.args(args)
        .arg("--manifest-path")
        .arg(manifest)
        .current_dir("/")
        .env("CARGO_TERM_COLOR", "never");
    let output = crate::gate::output_within(cmd, secs).await.ok()??;
    output.status.success().then_some(output.stdout)
}

/// A `cargo` command (`args` without the program) in the project `dir`, ready to run under the limits of `gate`.
pub async fn cargo(gate: &Gate, dir: &Path, args: &[String]) -> Result<Command> {
    let mut spec = Confined::new(dir);
    let target = gate.target_dir.as_ref().map(PathBuf::from);
    if let Some(target) = &target {
        spec.env.push(("CARGO_TARGET_DIR", target.clone().into()));
    }
    if active(gate)? {
        let manifest = absolute(&dir.join("Cargo.toml"));
        let builds = args
            .first()
            .is_some_and(|a| ["check", "test", "build", "run", "clippy"].contains(&a.as_str()));
        let mut root = None;
        if builds && manifest.exists() {
            // a failure here shows up again in the command itself, with a message the caller can read
            let _ = unconfined_cargo(&["fetch", "--quiet"], &manifest, gate.timeout_secs).await;
        }
        if manifest.exists() {
            let metadata = unconfined_cargo(
                &["metadata", "--format-version", "1", "--offline"],
                &manifest,
                120,
            )
            .await
            .and_then(|out| quench_serde::json::from_slice::<Value>(&out).ok());
            if let Some(metadata) = metadata {
                spec.read = local_sources(&metadata);
                root = metadata["workspace_root"].as_str().map(PathBuf::from);
            }
        }
        // without a shared build directory cargo writes to the workspace's own
        spec.write.push(
            target.unwrap_or_else(|| root.unwrap_or_else(|| dir.to_path_buf()).join("target")),
        );
    }
    let mut cmd = confined(gate, "cargo", spec)?;
    cmd.args(args);
    Ok(cmd)
}
