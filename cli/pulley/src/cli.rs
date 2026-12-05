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

    /// The agent, which lets Gantry see this device: `check` sends a report now, `report` prints one. The daemon runs it
    /// by itself once ~/.config/pulley/agent/agent.toml is there.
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
    /// Send a report to Gantry now and say how it went: the way to try the agent's settings
    Check,
    /// Print the report the agent would send, as JSON, without sending it
    Report,
}
