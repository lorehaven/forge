//! `pulley agent enroll <server> <code>`: joins Gantry with the one-time code its Pulley page showed.
//!
//! The code is traded for a key of the device's own (Gantry's `POST /agent/v1/pulley/enroll`), the agent's settings are
//! written to `~/.config/pulley/agent/agent.toml` (readable by the owner only, on Unix), a first report is sent, and
//! pulley's service is installed or restarted so the daemon runs the agent. Nobody has to carry the key to the device.

use crate::agent::{AgentConfig, config_path};
use forge_tui::console::{Tone, print_status};
use pulley_wire::{Allow, ENROLL_PATH, Enroll, Enrolled};
use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

/// What `--allow` takes, comma-separated.
pub const ALLOW_WORDS: [&str; 3] = ["run", "config", "update"];

/// Reads `--allow run,config,update` and the `--root` paths into the `[allow]` section.
///
/// # Errors
/// A word that is not one of [`ALLOW_WORDS`].
pub fn parse_allow(words: Option<&str>, roots: &[String]) -> Result<Allow, String> {
    let mut allow = Allow {
        roots: roots.iter().map(|root| root.trim().to_string()).collect(),
        ..Allow::default()
    };
    for word in words
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|word| !word.is_empty())
    {
        match word {
            "run" => allow.run = true,
            "config" => allow.config = true,
            "update" => allow.update = true,
            other => {
                return Err(format!(
                    "--allow takes {} (got `{other}`)",
                    ALLOW_WORDS.join(", ")
                ));
            }
        }
    }
    Ok(allow)
}

/// A TOML basic string: quoted, with `\` and `"` escaped (Windows paths have backslashes).
fn quoted(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04X}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The agent's settings file, as `pulley agent enroll` writes it.
#[must_use]
pub fn settings_toml(server: &str, enrolled: &Enrolled, allow: &Allow) -> String {
    let mut text = format!(
        "# Written by `pulley agent enroll`. The key is this device's credential: keep this file to yourself.\n\
         server = {}\ndevice = {}\nkey = {}\n",
        quoted(server),
        quoted(&enrolled.device),
        quoted(&enrolled.key)
    );
    let _ = write!(
        text,
        "\n# What Gantry may do here (see docs/cli/pulley/agent.md).\n[allow]\nrun = {}\nconfig = {}\nupdate = {}\n",
        allow.run, allow.config, allow.update
    );
    if !allow.roots.is_empty() {
        let roots: Vec<String> = allow.roots.iter().map(|root| quoted(root)).collect();
        let _ = writeln!(text, "roots = [{}]", roots.join(", "));
    }
    text
}

/// Writes the settings to `path`, readable by the owner only (Unix), through a temporary file, so that a half-written
/// file is never read. Checks the result reads as agent settings.
///
/// # Errors
/// There are settings there already and `force` is not set, or the file cannot be written, or it does not read back.
pub fn write_settings(path: &Path, text: &str, force: bool) -> Result<AgentConfig, String> {
    if !force {
        nothing_there(path)?;
    }
    let dir = path.parent().ok_or("the settings file has no directory")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let temp = path.with_extension("toml.new");
    let _ = std::fs::remove_file(&temp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options.open(&temp).and_then(|mut file| {
        use std::io::Write as _;
        file.write_all(text.as_bytes())?;
        file.sync_all()
    });
    if let Err(e) = written.and_then(|()| std::fs::rename(&temp, path)) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("cannot write {}: {e}", path.display()));
    }
    AgentConfig::from_file(path)
}

/// Fails when there are agent settings at `path` already, naming their device.
///
/// # Errors
/// There are.
pub fn nothing_there(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let device = AgentConfig::from_file(path)
        .map_or_else(|_| String::new(), |c| format!(" (device `{}`)", c.device));
    Err(format!(
        "{} already holds agent settings{device}: pass --force to replace them",
        path.display()
    ))
}

/// What `pulley agent enroll` was given.
#[derive(Debug, Clone, Default)]
pub struct Request {
    pub server: String,
    pub code: String,
    pub allow: Allow,
    pub force: bool,
    /// Install or restart pulley's service afterwards.
    pub service: bool,
}

/// Trades the code for the device's key at `server`.
///
/// # Errors
/// Gantry cannot be reached, or refused the code (wrong, used or expired: its own words are passed on).
pub fn trade(server: &str, code: &str) -> Result<Enrolled, String> {
    let client = quench_client::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(format!("pulley/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("cannot set up HTTPS: {e}"))?;
    let response = client
        .post(format!("{server}{ENROLL_PATH}"))
        .json(&Enroll {
            code: code.to_string(),
        })
        .send()
        .map_err(|e| format!("cannot reach Gantry at {server}: {e}"))?;
    let status = response.status().as_u16();
    if status == 200 {
        return response
            .json::<Enrolled>()
            .map_err(|e| format!("Gantry's answer cannot be read: {e}"));
    }
    let said = response
        .json::<quench_serde::Value>()
        .ok()
        .and_then(|body| {
            body.get("error")
                .and_then(|e| e.as_str())
                .map(str::to_string)
        });
    Err(match (status, said) {
        (404 | 429, Some(said)) => said,
        (404, None) => format!(
            "{server} has no pulley enrollment (404): check the address (it includes Gantry's prefix, e.g. /gantry), and that Gantry is new enough"
        ),
        (_, said) => format!(
            "Gantry answered HTTP {status}{}",
            said.map(|s| format!(": {s}")).unwrap_or_default()
        ),
    })
}

/// `pulley agent enroll`.
///
/// # Errors
/// The address or code cannot be right, there are settings already (without `--force`), Gantry refused, or the settings
/// cannot be written. A failed first report or service install is said, but the device is enrolled by then.
pub fn enroll(request: &Request) -> Result<(), Box<dyn std::error::Error>> {
    let server = request.server.trim().trim_end_matches('/').to_string();
    if !(server.starts_with("https://") || server.starts_with("http://")) {
        return Err(format!(
            "the server is Gantry's address, starting with https:// (got `{server}`)"
        )
        .into());
    }
    let code = pulley_wire::normalize_code(&request.code).ok_or_else(|| {
        format!(
            "`{}` is not an enrollment code: it is the 8 letters and digits Gantry shows, like K7QM-4XPR",
            request.code
        )
    })?;
    let path = config_path().ok_or("there is no home directory to keep the agent's settings in")?;
    if !request.force {
        // Said before the code is spent, so it can still be used once the old settings are dealt with.
        nothing_there(&path)?;
    }
    let enrolled = trade(&server, &code)?;
    let config = write_settings(
        &path,
        &settings_toml(&server, &enrolled, &request.allow),
        true,
    )?;
    print_status(
        Tone::Success,
        "agent",
        &format!(
            "enrolled as `{}`; settings saved in {}",
            config.device,
            path.display()
        ),
    );
    if let Err(e) = crate::agent::check() {
        print_status(
            Tone::Warn,
            "agent",
            &format!("the first report failed: {e}"),
        );
    }
    if request.service {
        crate::service::install()?;
    } else {
        print_status(
            Tone::Info,
            "agent",
            "restart pulley's daemon to start the agent (`pulley service install` does it)",
        );
    }
    Ok(())
}
