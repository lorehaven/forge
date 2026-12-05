//! The Pulley section: devices that run a pulley agent, as the API gives them, and the notes the page puts on them.

use pulley_wire::Report;
use quench_serde::{Deserialize, Serialize};

/// A device (`GET /api/v1/pulley/devices`, `/devices/{id}`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PulleyDevice {
    pub id: String,
    /// Heard from within the last 90 seconds, by Gantry's clock.
    pub online: bool,
    /// Seconds since its last call; `None` if it has never called.
    #[serde(default)]
    pub silent_secs: Option<i64>,
    /// Seconds since its last report.
    #[serde(default)]
    pub reported_secs: Option<i64>,
    #[serde(default)]
    pub created_by: String,
    /// RFC 3339.
    #[serde(default)]
    pub created_at: String,
    /// The latest report. In a list, the configuration files are there without their text.
    #[serde(default)]
    pub report: Option<Report>,
    /// Seconds its enrollment code still works; `None` when it has none (used, expired, or the key was used instead).
    #[serde(default)]
    pub enroll_secs: Option<i64>,
}

/// A device that was added: the key, which is never shown again (`POST /api/v1/pulley/devices`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewDevice {
    pub id: String,
    pub key: String,
    /// Gantry's address as the caller reached it (`https://host/gantry`): what the agent is told to call.
    #[serde(default)]
    pub server: String,
    /// The one-time enrollment code, as shown (`K7QM-4XPR`): the device trades it for a key of its own.
    #[serde(default)]
    pub code: String,
}

impl NewDevice {
    /// What to type on the device: enrolls it, writes its settings and (re)starts the service.
    #[must_use]
    pub fn enroll_command(&self) -> String {
        format!("pulley agent enroll {} {}", self.server, self.code)
    }

    /// The agent's settings for this device, as the file it reads (`~/.config/pulley/agent/agent.toml`).
    #[must_use]
    pub fn agent_toml(&self) -> String {
        format!(
            "server = \"{}\"\ndevice = \"{}\"\nkey = \"{}\"\n",
            self.server, self.id, self.key
        )
    }
}

/// A command given to a device (`GET /api/v1/pulley/devices/{id}/commands`, `/commands/{id}`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PulleyCommand {
    pub id: String,
    pub device: String,
    /// One of `pulley_wire::kinds`.
    pub kind: String,
    #[serde(default)]
    pub job: String,
    /// The configuration file, for `write_config`.
    #[serde(default)]
    pub name: String,
    /// For `write_config`: whether it deletes the file.
    #[serde(default)]
    pub deletes: bool,
    /// `queued`, `sent`, `running`, `succeeded`, `failed`, `lost` or `cancelled`.
    pub state: String,
    /// In a list, the last part only (see `truncated`).
    #[serde(default)]
    pub output: String,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub requested_by: String,
    /// RFC 3339.
    #[serde(default)]
    pub created_at: String,
    /// Seconds since it was asked for.
    #[serde(default)]
    pub age_secs: i64,
}

impl PulleyCommand {
    /// Whether it may still change: waiting for the device, handed to it, or running.
    #[must_use]
    pub fn is_active(&self) -> bool {
        matches!(self.state.as_str(), "queued" | "sent" | "running")
    }
}

/// What a person asks a device to do (`POST /api/v1/pulley/devices/{id}/commands`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PulleyGive {
    /// One of `pulley_wire::kinds`.
    pub kind: String,
    #[serde(default)]
    pub job: String,
    #[serde(default)]
    pub name: String,
    /// The file's new text, for `write_config`; `None` deletes it.
    #[serde(default)]
    pub content: Option<String>,
    /// The file's hash as it was shown, for `write_config`; empty for a new file.
    #[serde(default)]
    pub base_sha256: String,
}

impl PulleyGive {
    /// A command about a job (`run`, `dry_run`), or none (`reload`).
    #[must_use]
    pub fn job(kind: &str, job: &str) -> Self {
        Self {
            kind: kind.to_string(),
            job: job.to_string(),
            ..Self::default()
        }
    }

    /// Write `name` (or delete it, without `content`), from the version with `base_sha256`.
    #[must_use]
    pub fn write(name: &str, content: Option<String>, base_sha256: &str) -> Self {
        Self {
            kind: pulley_wire::kinds::WRITE_CONFIG.to_string(),
            name: name.to_string(),
            content,
            base_sha256: base_sha256.to_string(),
            ..Self::default()
        }
    }
}

/// How much a note matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Error,
    Warn,
    Info,
}

impl Level {
    /// The notice class of the forge UI.
    #[must_use]
    pub const fn class(self) -> &'static str {
        match self {
            Self::Error => "fui-notice fui-notice-error",
            Self::Warn => "fui-notice fui-notice-warning",
            Self::Info => "fui-notice fui-notice-info",
        }
    }
}

/// Something the page says about a device: a translation key and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub level: Level,
    pub key: &'static str,
    pub args: Vec<(&'static str, String)>,
}

/// How recently counts as "just" restarted or started.
const RECENT_SECS: i64 = 15 * 60;

/// How long after it ended a contact problem is still worth a note.
const CONTACT_NOTE_SECS: i64 = 24 * 3600;

/// What there is to say about a device, the worst first: whether it is offline, what it last had trouble with, whether it
/// restarted, and which jobs are failing or have no source.
#[must_use]
pub fn notes(device: &PulleyDevice) -> Vec<Note> {
    let mut out = Vec::new();
    match device.silent_secs {
        None => out.push(device.enroll_secs.map_or_else(
            || Note {
                level: Level::Info,
                key: "ui_pulley_note_never",
                args: vec![],
            },
            |secs| Note {
                level: Level::Info,
                key: "ui_pulley_note_enrolling",
                args: vec![("for", span(secs))],
            },
        )),
        Some(secs) if !device.online => out.push(Note {
            level: Level::Error,
            key: "ui_pulley_note_offline",
            args: vec![("for", span(secs))],
        }),
        Some(_) => {}
    }
    let Some(report) = &device.report else {
        return out;
    };
    let now = report.agent.sent;
    if let Some(error) = &report.config_error {
        out.push(Note {
            level: Level::Error,
            key: "ui_pulley_note_config",
            args: vec![("error", error.clone())],
        });
    }
    if let Some(trouble) = &report.contact_error
        && now - trouble.last < CONTACT_NOTE_SECS
    {
        out.push(Note {
            level: Level::Warn,
            key: "ui_pulley_note_contact",
            args: vec![
                ("for", span(trouble.last - trouble.since)),
                ("ago", span(now - trouble.last)),
                ("failures", trouble.failures.to_string()),
                ("error", trouble.message.clone()),
            ],
        });
    }
    if let Some(booted) = report.agent.booted
        && now - booted < RECENT_SECS
    {
        out.push(Note {
            level: Level::Info,
            key: "ui_pulley_note_booted",
            args: vec![("ago", span(now - booted))],
        });
    } else if now - report.agent.started < RECENT_SECS {
        out.push(Note {
            level: Level::Info,
            key: "ui_pulley_note_restarted",
            args: vec![("ago", span(now - report.agent.started))],
        });
    }
    for job in &report.jobs {
        if let Some(source) = job.source.as_ref().filter(|s| !s.is_ready()) {
            out.push(Note {
                level: Level::Warn,
                key: "ui_pulley_note_source",
                args: vec![
                    ("job", job.id.clone()),
                    ("for", span(now - source.since)),
                    ("reason", source.reason.clone()),
                ],
            });
        } else if let Some(run) = job.runs.first().filter(|run| run.failed()) {
            out.push(Note {
                level: Level::Warn,
                key: "ui_pulley_note_failed",
                args: vec![
                    ("job", job.id.clone()),
                    ("ago", span(now - run.finished)),
                    ("error", run.error.clone()),
                ],
            });
        }
    }
    out.sort_by_key(|note| note.level as u8);
    out
}

/// How bad the worst note is, for the badge on a device card; `None` when there is nothing to say.
#[must_use]
pub fn worst(device: &PulleyDevice) -> Option<Level> {
    notes(device).first().map(|note| note.level)
}

/// `45s`, `12m`, `3h 05m`, `2d 4h`: a length of time, in the two units that matter.
#[must_use]
pub fn span(secs: i64) -> String {
    let secs = secs.max(0);
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m", secs / 60),
        3600..86_400 => format!("{}h {:02}m", secs / 3600, secs % 3600 / 60),
        _ => format!("{}d {}h", secs / 86_400, secs % 86_400 / 3600),
    }
}

/// `1.4 GB`: bytes in 1024s, one decimal.
#[must_use]
pub fn bytes(count: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    #[allow(clippy::cast_precision_loss, reason = "a size shown to one decimal")]
    let mut value = count as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{count} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
