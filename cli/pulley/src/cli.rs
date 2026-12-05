use quench_args::{Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(name = "pulley")]
#[command(version)]
#[command(
    about = "Pulley - rsync-backed backup/sync jobs, interactively or as a background service",
    long_about = None
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// List every configured job (merged from all config files) and exit -
    /// the REPL's `list`, without the REPL.
    List,

    /// Run the named job(s) once and exit - a non-interactive one-shot of
    /// the REPL's `run`, with no REPL prompt and no daemon loop. Pass `all`
    /// to run every configured job. Per-job `no-confirm` still applies.
    Run {
        /// Job id(s) to run, or `all` for every configured job
        #[arg(required = true, value_name = "JOB_ID")]
        jobs: Vec<String>,
    },

    /// Show what each job is doing now and how its last runs went: the run in progress with its
    /// progress and speed, the last run's scan and copy times, bytes and speed, and when the next
    /// is due. Fed by the daemon; with job ids, only those jobs.
    Status {
        /// Job id(s) to show; every job when left out
        #[arg(value_name = "JOB_ID")]
        jobs: Vec<String>,
        /// Print the state as JSON, for other tools
        #[arg(long)]
        json: bool,
    },

    /// Run continuous sync in the foreground, polling every job's `interval`
    Daemon,

    /// The agent, which lets Gantry see this device: `enroll` joins Gantry, `check` sends a report now, `report` prints
    /// one. The daemon runs it by itself once ~/.config/pulley/agent/agent.toml is there.
    Agent {
        #[command(subcommand)]
        action: AgentAction,
    },

    /// Manage the background service that runs `pulley daemon`
    /// (systemd --user or runit, auto-detected, on Linux; a logon
    /// Scheduled Task on Windows)
    Service {
        #[command(subcommand)]
        action: ServiceAction,
    },
}

#[derive(Subcommand, Debug)]
pub enum ServiceAction {
    /// Write the service definition and enable + start it now
    Install,
    /// Stop, disable and remove the service definition
    Uninstall,
    /// Show the service's status
    Status,
}

#[derive(Subcommand, Debug)]
pub enum AgentAction {
    /// Join Gantry with the one-time code its Pulley page shows: fetches this device's key, saves the agent's settings,
    /// sends a first report and installs (or restarts) pulley's service
    Enroll {
        /// Gantry's address, with its prefix, as the page shows it (`https://ennor.ddns.net/gantry`)
        server: String,
        /// The code, like K7QM-4XPR (works once, for 15 minutes)
        code: String,
        /// What Gantry may do here, comma-separated: run (run, dry-run, reload), config (edit configuration files),
        /// update (update pulley). Nothing when left out
        #[arg(long, value_name = "WHAT")]
        allow: Option<String>,
        /// A local path jobs written from Gantry may use (repeatable); anywhere when none is given
        #[arg(long = "root", value_name = "PATH")]
        roots: Vec<String>,
        /// Replace the agent settings this device has already
        #[arg(long)]
        force: bool,
        /// Do not install or restart pulley's service
        #[arg(long)]
        no_service: bool,
    },
    /// Send a report to Gantry now and say how it went: the way to try the agent's settings
    Check,
    /// Print the report the agent would send, as JSON, without sending it
    Report,
}
