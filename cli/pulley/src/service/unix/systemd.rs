use super::Backend;
use forge_tui::console::{Tone, print_status};
use quench_cli::prelude::require_binary;
use std::path::PathBuf;
use std::process::Command;

const UNIT_NAME: &str = "pulley.service";
const SYSTEMCTL_HINT: &str = "pulley service management needs a systemd user session";

#[derive(Debug)]
pub struct Systemd;

impl Backend for Systemd {
    fn install(&self) -> Result<(), Box<dyn std::error::Error>> {
        require_binary("systemctl", SYSTEMCTL_HINT)?;
        let exe = std::env::current_exe()?;
        let unit_dir = user_unit_dir()?;
        std::fs::create_dir_all(&unit_dir)?;
        let unit_path = unit_dir.join(UNIT_NAME);

        std::fs::write(&unit_path, unit_file_contents(&exe))?;
        print_status(
            Tone::Success,
            "service",
            &format!("wrote {}", unit_path.display()),
        );

        run_systemctl(&["daemon-reload"])?;
        run_systemctl(&["enable", UNIT_NAME])?;
        // `restart`, not `start`: a daemon already running keeps its old program and settings (an agent enrolled since,
        // a new pulley) until it is restarted. `restart` starts one that is not running.
        run_systemctl(&["restart", UNIT_NAME])?;
        print_status(
            Tone::Success,
            "service",
            "enabled and (re)started pulley.service",
        );

        if !linger_enabled().unwrap_or(false) {
            print_status(
                Tone::Warn,
                "service",
                &format!(
                    "user services only start at login by default; to start pulley at boot run: loginctl enable-linger {}",
                    whoami()
                ),
            );
        }

        Ok(())
    }

    fn uninstall(&self) -> Result<(), Box<dyn std::error::Error>> {
        require_binary("systemctl", SYSTEMCTL_HINT)?;
        let _ = run_systemctl(&["disable", "--now", UNIT_NAME]);

        let unit_path = user_unit_dir()?.join(UNIT_NAME);
        if unit_path.exists() {
            std::fs::remove_file(&unit_path)?;
            print_status(
                Tone::Success,
                "service",
                &format!("removed {}", unit_path.display()),
            );
        }

        run_systemctl(&["daemon-reload"])?;
        Ok(())
    }

    fn status(&self) -> Result<(), Box<dyn std::error::Error>> {
        require_binary("systemctl", SYSTEMCTL_HINT)?;
        let _ = Command::new("systemctl")
            .args(["--user", "status", UNIT_NAME])
            .status()?;
        Ok(())
    }
}

/// The systemd unit file's contents - pulled out of `install` so it can be
/// checked without actually writing a file or touching a real systemd
/// session.
#[must_use]
pub fn unit_file_contents(exe: &std::path::Path) -> String {
    format!(
        "[Unit]\n\
         Description=Pulley continuous sync daemon\n\
         After=network-online.target\n\
         Wants=network-online.target\n\
         \n\
         [Service]\n\
         Type=simple\n\
         ExecStart={} daemon\n\
         Restart=on-failure\n\
         RestartSec=5\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        exe.display()
    )
}

pub fn run_systemctl(args: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    let mut full_args = vec!["--user"];
    full_args.extend_from_slice(args);
    let status = Command::new("systemctl").args(&full_args).status()?;
    if !status.success() {
        return Err(format!("systemctl {} failed", args.join(" ")).into());
    }
    Ok(())
}

pub fn user_unit_dir() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let home = std::env::var("HOME")?;
    Ok(PathBuf::from(home).join(".config/systemd/user"))
}

pub fn linger_enabled() -> Result<bool, Box<dyn std::error::Error>> {
    let user = whoami();
    let output = Command::new("loginctl")
        .args(["show-user", &user, "--property=Linger"])
        .output()?;
    Ok(String::from_utf8_lossy(&output.stdout).trim() == "Linger=yes")
}

#[must_use]
pub fn whoami() -> String {
    std::env::var("USER").unwrap_or_else(|_| "$USER".to_string())
}
