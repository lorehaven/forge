---
title: Agent
parent: pulley
grand_parent: Command-line tools
nav_order: 5
---

The agent lets Gantry see and run a device nobody can reach: a machine with no SSH, behind someone else's router. It only calls out, to Gantry's [Pulley section](../../services/gantry/pulley.md). It sends a report of the device whenever the report changes, and between reports it waits at Gantry for work: run or dry-run a job, reload, write or delete a configuration file, update pulley. Every call counts as contact, so Gantry can say whether the device is up. Sources: `cli/pulley/src/agent.rs`, `cli/pulley/src/remote.rs`; the format is the [pulley-wire](../../libs/pulley-wire/index.md) library.

There is no separate service. `pulley daemon`, and the background service that runs it, starts the agent next to the job workers once the agent's settings file exists.

## Set it up

1. In Gantry, open **Pulley**, type a name for the device (`nas`, `office-pc`: lowercase letters, digits and dashes), and press **Add device**. It needs Gantry's `deploy` permission.
2. Gantry shows one command with a one-time code. Run it on the device within 15 minutes:

   ```sh
   pulley agent enroll https://ennor.ddns.net/gantry K7QM-4XPR --allow run,config,update
   ```

   It:
   - trades the code for the device's own key;
   - writes the settings to `~/.config/pulley/agent/agent.toml` (`%USERPROFILE%\.config\pulley\agent\agent.toml` on Windows), readable by you alone on Unix;
   - sends a first report;
   - installs or restarts pulley's service (`pulley service install`), so the daemon runs the agent.

   The device shows as online in Gantry at once.

   | Option | |
   |---|---|
   | `--allow run,config,update` | What Gantry may do: see [What Gantry may do](#what-gantry-may-do). Any of the three; nothing when left out. |
   | `--root PATH` | A local path jobs written from Gantry may use (repeatable). |
   | `--force` | Replace the settings the device has already. Without it, a device that has settings refuses before the code is spent. |
   | `--no-service` | Leave pulley's service alone; restart the daemon yourself. |

   The code works once and for 15 minutes. If it expires, press **New key** on the device's page for a fresh one.
3. Check it any time: `pulley agent check` sends one report and prints `reported to <server> as <device>: N job(s), M configuration file(s)`, or the reason it could not.

**By hand instead.** Gantry also shows the settings file itself, under **Or save the settings file by hand**. Save it in the same place (on Linux, `chmod 600` it), add an `[allow]` section if you want one, and restart the daemon (`pulley service install`). The file and the code are two ways in: whichever is used first counts. Enrolling replaces the key in the file, and the file's first use spends the code.

The file sits in `agent/` so that the job configuration loader, which reads every `*.toml` directly in `~/.config/pulley/`, never reads it.

## Commands

| Command | What it does |
|---|---|
| `pulley agent enroll <server> <code>` | Joins Gantry with the code its page shows, and sets the agent up (see [Set it up](#set-it-up)). |
| `pulley agent check` | Sends a report now and says how it went. Warns when the settings file can be read by other users (Unix). |
| `pulley agent report` | Prints the report it would send, as JSON, and sends nothing. |
| `pulley daemon` | Runs the jobs and, with settings, the agent. |

With settings in place, `pulley daemon`:

- Exits at once, saying why, when the settings file is wrong (bad `server`, `device` or `key`). A device that silently never shows up would be worse.
- Keeps running with the agent alone when the job configuration does not load. The report then carries the parse error, and Gantry shows "its configuration does not load".
- Keeps running with the agent alone when no job has an `interval`.

## What Gantry may do

Nothing, unless the device's owner says so in `agent.toml`. Gantry is told (its page offers only what is allowed), and the agent checks every command again whatever Gantry sends.

```toml
[allow]
run = true                          # run, dry-run, reload
config = true                       # write and delete configuration files
update = true                       # install a newer pulley with cargo and restart
roots = ["/home/me/data", "D:/"]    # local paths a job written from Gantry may use; none = anywhere
```

| Command | What the device does |
|---|---|
| Run (a job, or `all`) | Syncs it now, as the daemon would (it shows up in the job's runs and log). The output is the job's log lines. Not started while another sync to the same destination runs. |
| Dry run (a job) | Lists what a sync would create (`+`), update (`~`) and delete (`-`), and changes nothing. Deletions only when the job deletes. |
| Reload | Reads the configuration again. The job workers restart once a sync in progress is over; the agent and running commands carry on. |
| Write / delete a file | Only a plain `*.toml` directly in `~/.config/pulley/`. Written only if the file is still the version the person opened (its SHA-256 matches); an edit made on the device meanwhile is never overwritten. The new text must parse as a pulley configuration, and every local `src` and `dest` must be under one of `roots` (a remote `host:path` is always allowed). The replaced version is kept in `~/.config/pulley/agent/backups/` (last 10 per file). Then it reloads. |

| Update pulley | Asks the registry (`cargo search pulley --index sparse+https://ennor.ddns.net/warehouse/index/`) for the newest version. If it is newer than this one, runs `cargo install pulley --version <it> --force` with the same index, checks that the new program says that version, and answers. Then the job workers stop once a sync in progress is over and pulley restarts as the new program. The output is cargo's. See [Updates](#updates). |

Each command runs on a thread of its own, so a long sync does not stop the agent calling Gantry. Its output reaches Gantry about once a second, and how it ended is retried a few times if Gantry cannot be reached.

## Updates

The device builds the new version itself, so it needs Rust (rustup; on Windows also the MSVC build tools). It needs no registry entry in cargo's settings: the index is given on the command line. A build takes a few minutes.

Only a pulley installed by cargo updates: the running program must be in cargo's bin directory (`CARGO_INSTALL_ROOT/bin`, else `CARGO_HOME/bin`, else `~/.cargo/bin`). Install it that way first:

```sh
cargo install pulley --index sparse+https://ennor.ddns.net/warehouse/index/
pulley service install
```

The service's command line must point at that program (`pulley service install` writes the path of the pulley that runs it). The cargo used is the one in cargo's home, since a service's `PATH` often lacks it.

The restart:
- **Linux:** the process becomes the new program in place (`exec`), with the same process id and arguments, so systemd and runit see nothing.
- **Windows:** a running program cannot be overwritten, but it can be renamed. Before cargo writes the new one, the running `pulley.exe` is moved to `pulley.old.exe`; it is put back if the install fails. After the install, the new one is started, detached, and the old one ends. The next start deletes `pulley.old.exe`.

If the restart cannot be done, the daemon says so and carries on as the old version. A command that finds pulley already the newest succeeds and changes nothing.

## What it reports

- **The agent:** pulley version, host name, OS and architecture, when the device booted (Linux, from `/proc/stat`; Windows does not say), when the agent started, and when the report was put together.
- **Configuration files:** every file the daemon merges, each with its SHA-256 and size, and its text when it is UTF-8 and no larger than 64 KiB.
- **Jobs:** source and destination, whether the job deletes, the interval, whether it is running now (with progress), the last 5 runs (outcome, files, bytes, error), and what the daemon last found at the source. That last value is `ready`, `unreachable` or `not_ready`, with the reason and since when.
- **What Gantry may do:** the `[allow]` section, and which commands are running now.
- **Contact trouble:** the agent's last trouble reaching Gantry: when it started, when it ended, how many calls failed, and the last error. Gantry shows it for a day after it ended. That is how a device that was away says why, as it saw it.

The source state is kept in `~/.config/pulley/state/<job>.source.json`. The daemon writes it when a source goes away or comes back, and when a job runs.

## Timing

| | |
|---|---|
| A wait at Gantry | Up to 25 s (`POLL_WAIT_SECS`), then a new one at once. |
| Offline after | 90 s without any call (`OFFLINE_AFTER_SECS`), by Gantry's own clock. |
| Report | Sent when anything in it but its own timestamp changed, and at least every 5 minutes. |
| After a failed call | 5 s, doubling to at most 60 s. The terminal gets one line when contact is lost and one when it is back. |

Times inside a report come from the device's clock and are only compared with the report's own `sent`, so a device whose clock is wrong still shows "10m ago" correctly.

## Security

- The key is the device's credential. Gantry keeps only its SHA-256. With `enroll`, the key never appears on any screen: the device fetches it.
- An enrollment code works once, for 15 minutes, and stops working once the key shown with it is used. Gantry keeps only its SHA-256, and takes 20 wrong codes a minute at most. A code is 8 of 32 letters and digits (40 bits), so guessing one in its 15 minutes is hopeless. **New key** in Gantry replaces it and **Remove** revokes it; either way the old key stops working at once.
- A key lets a machine report as the device and nothing else: it is not a login, and Gantry's own API refuses it.
- The agent sends configuration file text to Gantry. Keep secrets out of job files; SSH keys live in `~/.ssh`, which is never read.
- Without `[allow]`, Gantry can only look. With it, whoever has Gantry's `deploy` permission can run the device's jobs and, with `config`, change them; with `update`, install whatever the registry publishes as `pulley`; `roots` limits which local paths such a job can read or overwrite. `agent.toml` itself can never be written from Gantry (it is not in the directory Gantry writes to).

## Errors

| Message | Meaning |
|---|---|
| `this enrollment code is wrong, used or expired` | The code was mistyped, used already, older than 15 minutes, or the settings file was used first. **New key** gives a fresh one. |
| `too many wrong enrollment codes: wait a minute` | Gantry takes 20 wrong codes a minute, from anyone. |
| `... already holds agent settings (device ...)` | The device is set up already. `--force` replaces the settings; the code is still unspent. |
| `Gantry refused the key of '<device>'` | The device was removed, or given a new key. Copy the new file from Gantry. |
| `<server> has no pulley agent API (404)` | `server` is wrong (it includes Gantry's prefix, such as `/gantry`), or the Gantry there is older than the Pulley section. |
| `cannot reach Gantry at <server>: ...` | No network, DNS, TLS, or Gantry is down. The agent keeps trying. |
