use forge_tui::console::{Tone, print_status};
use quench_cli::prelude::require_binary;
use std::process::Command;

const TASK_NAME: &str = "Pulley";
const SCHTASKS_HINT: &str =
    "pulley service management needs schtasks.exe, which ships with Windows";

pub fn install() -> Result<(), Box<dyn std::error::Error>> {
    require_binary("schtasks", SCHTASKS_HINT)?;
    let exe = std::env::current_exe()?;
    let task_run = super::task_command(&exe);

    register(&exe, &task_run)?;
    print_status(
        Tone::Success,
        "service",
        &format!("registered scheduled task `{TASK_NAME}` to run `pulley daemon` at logon"),
    );

    // A daemon already running keeps its old program and settings until it is restarted: end it first (nothing to end
    // is fine).
    let _ = Command::new("schtasks")
        .args(["/End", "/TN", TASK_NAME])
        .status();
    let started = Command::new("schtasks")
        .args(["/Run", "/TN", TASK_NAME])
        .status()?
        .success();
    if started {
        print_status(
            Tone::Success,
            "service",
            "(re)started now via `schtasks /End` + `/Run`",
        );
    } else {
        print_status(
            Tone::Warn,
            "service",
            "task registered but could not be started immediately; it will start at next logon",
        );
    }

    Ok(())
}

/// Creates the task from XML, with the settings a daemon needs (see [`super::task_xml`]); where that is refused, the
/// plain `schtasks /Create`, whose task Windows ends on battery and after 72 hours.
fn register(exe: &std::path::Path, task_run: &str) -> Result<(), Box<dyn std::error::Error>> {
    let user = match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
        (Ok(domain), Ok(name)) => format!("{domain}\\{name}"),
        (_, Ok(name)) => name,
        _ => String::new(),
    };
    let xml = std::env::temp_dir().join("pulley-task.xml");
    let created = !user.is_empty()
        && std::fs::write(&xml, super::utf16_file(&super::task_xml(exe, &user))).is_ok()
        && Command::new("schtasks")
            .args(["/Create", "/TN", TASK_NAME, "/XML"])
            .arg(&xml)
            .arg("/F")
            .status()
            .is_ok_and(|status| status.success());
    let _ = std::fs::remove_file(&xml);
    if created {
        return Ok(());
    }
    print_status(
        Tone::Warn,
        "service",
        "could not create the task with its full settings; using the plain one, which Windows ends when the PC goes onto \
         battery and after 72 hours",
    );
    run_schtasks(&[
        "/Create", "/TN", TASK_NAME, "/TR", task_run, "/SC", "ONLOGON", "/RL", "LIMITED", "/F",
    ])
}

pub fn uninstall() -> Result<(), Box<dyn std::error::Error>> {
    require_binary("schtasks", SCHTASKS_HINT)?;
    let _ = Command::new("schtasks")
        .args(["/End", "/TN", TASK_NAME])
        .status();

    let removed = Command::new("schtasks")
        .args(["/Delete", "/TN", TASK_NAME, "/F"])
        .status()?
        .success();
    if removed {
        print_status(
            Tone::Success,
            "service",
            &format!("removed scheduled task `{TASK_NAME}`"),
        );
    } else {
        print_status(
            Tone::Warn,
            "service",
            &format!("`{TASK_NAME}` was not registered"),
        );
    }

    Ok(())
}

pub fn status() -> Result<(), Box<dyn std::error::Error>> {
    require_binary("schtasks", SCHTASKS_HINT)?;
    let _ = Command::new("schtasks")
        .args(["/Query", "/TN", TASK_NAME, "/V", "/FO", "LIST"])
        .status()?;
    Ok(())
}

fn run_schtasks(args: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    let status = Command::new("schtasks").args(args).status()?;
    if !status.success() {
        return Err(format!("schtasks {} failed", args.join(" ")).into());
    }
    Ok(())
}
