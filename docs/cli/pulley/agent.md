---
title: Agent
parent: pulley
grand_parent: Command-line tools
nav_order: 5
---

The agent lets Gantry see and run a device nobody can reach: a machine with no SSH, behind someone else's router. It only calls out, to Gantry's [Pulley section](../../services/gantry/pulley.md). It sends a report of the device whenever the report changes, and between reports it waits at Gantry for work: run or dry-run a job, reload, write or delete a configuration file. Every call counts as contact, so Gantry can say whether the device is up. Sources: `cli/pulley/src/agent.rs`, `cli/pulley/src/remote.rs`; the format is the [pulley-wire](../../libs/pulley-wire/index.md) library.

There is no separate service. `pulley daemon`, and the background service that runs it, starts the agent next to the job workers once the agent's settings file exists.

## Set it up

1. In Gantry, open **Pulley**, type a name for the device (`nas`, `office-pc`: lowercase letters, digits and dashes), and press **Add device**. It needs Gantry's `deploy` permission.
2. Gantry shows the device's key once, as the whole settings file. Save it on the device as:
   - Linux: `~/.config/pulley/agent/agent.toml`, then `chmod 600` it.
   - Windows: `%USERPROFILE%\.config\pulley\agent\agent.toml`.

   ```toml
   server = "https://ennor.ddns.net/gantry"
   device = "nas"
   key = "pdk_..."
   ```
3. Optionally, let Gantry do more than look (see [What Gantry may do](#what-gantry-may-do)): add an `[allow]` section.
4. Check it: `pulley agent check` sends one report and prints `reported to <server> as <device>: N job(s), M configuration file(s)`, or the reason it could not.
5. Restart the daemon so it picks the agent up: `pulley service install` (it replaces the service and starts it again), or restart the systemd user unit or the scheduled task. The device shows as online in Gantry within a minute.

The file sits in `agent/` so that the job configuration loader, which reads every `*.toml` directly in `~/.config/pulley/`, never reads it.

## Commands

| Command | What it does |
|---|---|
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
roots = ["/home/me/data", "D:/"]    # local paths a job written from Gantry may use; none = anywhere
```

| Command | What the device does |
|---|---|
| Run (a job, or `all`) | Syncs it now, as the daemon would (it shows up in the job's runs and log). The output is the job's log lines. Not started while another sync to the same destination runs. |
| Dry run (a job) | Lists what a sync would create (`+`), update (`~`) and delete (`-`), and changes nothing. Deletions only when the job deletes. |
| Reload | Reads the configuration again. The job workers restart once a sync in progress is over; the agent and running commands carry on. |
| Write / delete a file | Only a plain `*.toml` directly in `~/.config/pulley/`. Written only if the file is still the version the person opened (its SHA-256 matches); an edit made on the device meanwhile is never overwritten. The new text must parse as a pulley configuration, and every local `src` and `dest` must be under one of `roots` (a remote `host:path` is always allowed). The replaced version is kept in `~/.config/pulley/agent/backups/` (last 10 per file). Then it reloads. |

Each command runs on a thread of its own, so a long sync does not stop the agent calling Gantry. Its output reaches Gantry about once a second, and how it ended is retried a few times if Gantry cannot be reached.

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

- The key is the device's credential. Gantry keeps only its SHA-256. **New key** in Gantry replaces it and **Remove** revokes it; either way the old key stops working at once.
- A key lets a machine report as the device and nothing else: it is not a login, and Gantry's own API refuses it.
- The agent sends configuration file text to Gantry. Keep secrets out of job files; SSH keys live in `~/.ssh`, which is never read.
- Without `[allow]`, Gantry can only look. With it, whoever has Gantry's `deploy` permission can run the device's jobs and, with `config`, change them; `roots` limits which local paths such a job can read or overwrite. `agent.toml` itself can never be written from Gantry (it is not in the directory Gantry writes to).

## Errors

| Message | Meaning |
|---|---|
| `Gantry refused the key of '<device>'` | The device was removed, or given a new key. Copy the new file from Gantry. |
| `<server> has no pulley agent API (404)` | `server` is wrong (it includes Gantry's prefix, such as `/gantry`), or the Gantry there is older than the Pulley section. |
| `cannot reach Gantry at <server>: ...` | No network, DNS, TLS, or Gantry is down. The agent keeps trying. |
