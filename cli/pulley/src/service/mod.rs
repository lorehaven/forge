use std::path::Path;

#[cfg(unix)]
pub mod unix;
#[cfg(unix)]
pub use unix::{install, status, uninstall};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{install, status, uninstall};

/// What the Windows scheduled task runs: the daemon of the pulley at `exe`, under a console host without a window.
///
/// Started by itself, a console program opens a window at every logon.
#[must_use]
pub fn task_command(exe: &Path) -> String {
    let (command, arguments) = task_exec(exe);
    format!("{command} {arguments}")
}

/// The program and arguments the Windows task runs: [`task_command`] in two parts.
#[must_use]
pub fn task_exec(exe: &Path) -> (&'static str, String) {
    (
        "conhost.exe",
        format!("--headless \"{}\" daemon", exe.display()),
    )
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The Windows task as Task Scheduler's XML, for `schtasks /Create /XML`, run at `user`'s logon (`DOMAIN\name`).
///
/// `schtasks /Create` with flags cannot set what matters for a daemon, and the defaults it uses end the task when the
/// PC goes onto battery and after 72 hours. This keeps it running on battery with no time limit, and starts it again a
/// minute after it fails (up to 5 times). It still runs only as `user`, without elevation.
#[must_use]
pub fn task_xml(exe: &Path, user: &str) -> String {
    let (command, arguments) = task_exec(exe);
    let user = xml_escape(user);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Pulley: rsync jobs and the Gantry agent</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
    <RestartOnFailure>
      <Interval>PT1M</Interval>
      <Count>5</Count>
    </RestartOnFailure>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{command}</Command>
      <Arguments>{arguments}</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        arguments = xml_escape(&arguments)
    )
}

/// `text` as the file `schtasks /XML` reads: UTF-16 little-endian with a byte order mark.
#[must_use]
pub fn utf16_file(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}
