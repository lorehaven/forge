use forge_tui::console::{Tone, print_status};
use pulley::cli::{AgentAction, Cli, Command, ServiceAction};
use pulley::config::Config;
use pulley::repl::Repl;
use pulley::{daemon, service};
use quench_args::Parser;
use quench_cli::prelude::require_binary;

#[cfg(unix)]
const RSYNC_HINT: &str = "pulley shells out to it for every sync job; install it (e.g. `apt install rsync` / `pacman -S rsync`)";
#[cfg(windows)]
const RSYNC_HINT: &str = "pulley shells out to it for every sync job; install it via WSL, MSYS2 (`pacman -S rsync`), or cwRsync, and make sure it's on PATH";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    match cli.command {
        Some(Command::Service { action }) => {
            return match action {
                ServiceAction::Install => service::install(),
                ServiceAction::Uninstall => service::uninstall(),
                ServiceAction::Status => service::status(),
            };
        }
        Some(Command::Agent { action }) => {
            return match action {
                AgentAction::Enroll {
                    server,
                    code,
                    allow,
                    roots,
                    force,
                    no_service,
                } => pulley::enroll::enroll(&pulley::enroll::Request {
                    server,
                    code,
                    allow: pulley::enroll::parse_allow(allow.as_deref(), &roots)?,
                    force,
                    service: !no_service,
                }),
                AgentAction::Check => pulley::agent::check(),
                AgentAction::Report => pulley::agent::print_report(),
            };
        }
        Some(Command::Daemon) => {
            require_binary("rsync", RSYNC_HINT)?;
            let agent = match pulley::agent::load() {
                Ok(agent) => agent,
                // A device that never shows up in Gantry is worse than a daemon that says why at once.
                Err(e) => {
                    print_status(Tone::Error, "agent", &e);
                    std::process::exit(1);
                }
            };
            // With an agent, a configuration that does not load is reported to Gantry instead of ending the daemon: the
            // device stays in sight, and says why it runs nothing.
            let loaded = Config::load_merged();
            if let Some(agent) = agent {
                return daemon::run_with_agent(agent, loaded.map_err(|e| e.to_string()));
            }
            let config = config_or_exit(loaded);
            return daemon::run(&config);
        }
        Some(Command::List) => {
            let config = load_config_or_exit();
            Repl::new(config).list_jobs();
            return Ok(());
        }
        Some(Command::Status { jobs, json }) => return pulley::status::command(&jobs, json),
        Some(Command::Run { jobs }) => {
            require_binary("rsync", RSYNC_HINT)?;
            let config = load_config_or_exit();
            let repl = Repl::new(config);
            let ids: Vec<&str> = jobs.iter().map(String::as_str).collect();
            return repl.run_jobs(&ids);
        }
        None => {}
    }

    require_binary("rsync", RSYNC_HINT)?;
    let config = load_config_or_exit();
    let mut repl = Repl::new(config);
    repl.run()?;

    Ok(())
}

fn load_config_or_exit() -> Config {
    config_or_exit(Config::load_merged())
}

fn config_or_exit(loaded: Result<Config, pulley::config::ConfigError>) -> Config {
    match loaded {
        Ok(config) => {
            print_status(
                Tone::Success,
                "config",
                &format!("loaded successfully. {} job(s) found.", config.jobs.len()),
            );
            println!();
            config
        }
        Err(e) => {
            print_status(Tone::Error, "config", &format!("failed to load: {e}"));
            eprintln!("\nPulley loads configuration from:");
            if let Some(global_dir) = Config::global_config_dir() {
                eprintln!("  Global: {}/*.toml", global_dir.display());
            }
            eprintln!("  Local:  *.pulley.toml (in current directory)");
            eprintln!("\nMultiple config files are supported.");
            eprintln!("Local jobs override global jobs with matching IDs.");
            eprintln!("\nExample configuration (personal.pulley.toml):");
            eprintln!("[[jobs]]");
            eprintln!("id = \"job1\"");
            eprintln!("desc = \"Backup documents\"");
            eprintln!("src = \"/path/to/source\"");
            eprintln!("dest = \"/path/to/destination\"");
            eprintln!("delete = true");
            eprintln!("skip = [\"temp\", \"logs\"]");
            eprintln!("no-confirm = false");
            std::process::exit(1);
        }
    }
}
