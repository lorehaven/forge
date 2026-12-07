---
title: Commands
parent: pulley
grand_parent: Command-line tools
nav_order: 1
---

Verified locally with a scratch `HOME` and the example config: `--version`, `--help`, `list`, the REPL's non-sync commands, the missing-config failure, argument errors. Not run (they run rsync, a daemon, or change system service state): `run` (past job selection), `daemon`, `service install|uninstall|status`.

Every command except `service` first loads the merged configuration and prints, on stdout:

```text
pulley loaded configuration from:
  - ./a.pulley.toml
config loaded successfully. 3 job(s) found.

```

(the `loaded configuration from` block lists every file that parsed; a file that fails to parse prints `pulley failed to load <file>: <error>` as a warning and is skipped). If no jobs result, it prints `config failed to load: Config file not found: Global: <dir>/*.toml, Local: *.pulley.toml` on stdout, a help text with an example job on stderr, and exits 1.

## pulley (no command)

Starts the [REPL](repl.md). Requires `rsync`.

## list

```text
pulley list
```

Prints the configured jobs and exits (the REPL's `list`):

```text
Configured jobs:
  documents - Backup documents folder
    src: /home/user/Documents
    dest: /tmp/documents
    delete: true
    skip: temp, cache
    interval: 300s (daemon-eligible)

  remote-photos - Backup photos from remote server
    src: user@server.com:/home/user/photos
    dest: /mnt/backup/photos
    skip: thumbnails
    no-confirm: true
```

Only non-default fields are shown (`delete`, `skip`, `no-confirm`, `interval`). `No jobs configured` cannot normally occur.

## run

```text
pulley run <JOB_ID>...
pulley run all
```

At least one id is required (parse error otherwise). `all` (as the first id) selects every job. Otherwise the jobs named are selected, **in configuration order, not argument order**, and unknown ids are silently ignored (`No matching jobs found` only if none match). Then:

```text
Jobs to be run: documents, projects

Starting job: `Backup documents folder`
Scanning for changes (dry run)
  scan took 2m05s: 474262 new, 3 changed, 1 to delete; 1.2 TB to copy
Continue? (y/n): y
Syncing
  run 5m12s | left 2h13m | 4% | new 12345/474262 mod 1/3 del 1/1 | 42.1 MB/s
```

A finished sync replaces the last line with `finished in <time>: <n> new, <n> changed, <n> deleted; copied <size> at <speed>`.

No file is listed. While rsync works, **one line** is rewritten every second: during the dry run, the time running and what has been found; during the sync, the time running, the **time left**, how far it is, the files done out of what the dry run found (`new`, `mod` for changed, `del` only for a job with `delete = true`) and the current speed. The line is at most 79 columns: counts too long for it are shortened (`474k`, `4.0M`) and the speed is the first thing left out. Where standard output is not a terminal, a line is written every 30 s instead. Nothing is drawn until rsync has connected, so a password prompt of `ssh` is not overwritten. rsync's complaints, and its warnings (`cannot delete ...`, `skipping ...`, `IO error ...`), are printed as they come.

The time left is judged from bytes: what the dry run found to copy, against the average speed so far. It reads `?` for the first 5 s, and it is an estimate: many small files go slower per byte than a few large ones.

*Unverified on Windows:* the sample figures are illustrative.

For each job: a dry run (see [Sync behaviour](#sync-behaviour)); if there are changes, then unless the job has `no-confirm = true` it asks `Continue? (y/n): ` and proceeds only on `y`/`Y` (anything else prints `Skipped`); `no-confirm = true` proceeds directly; no changes prints `**Nothing to do**`. Before each job the source is checked (see [Sources that are sometimes absent](configuration.md#sources-that-are-sometimes-absent)): a job whose source is not there prints `skipped: job <id>: source not available (<why>)` and nothing is synced or deleted for it; the other jobs still run, and at the end the command fails (exit 1) naming the skipped jobs. Finally `Done job: <desc>`. An rsync failure aborts the whole run with `Error: rsync exited with <status> (what it complained of is above)` (exit 1), after saying how far the sync got (`stopped after ...`), and skips later jobs. `run` reads confirmations from standard input, so a job without `no-confirm` blocks in a non-interactive script.

## status

```text
pulley status [JOB_ID...] [--json]
```

What each job is doing now and how its last runs went, read from what the daemon recorded (see [Run state](configuration.md#run-state)); it needs no `rsync` and touches no source or destination. With job ids, only those jobs; otherwise every configured job.

```text
lorien  Backup lorien
  running for 1h10m: copying for 1h08m
  copied 94.0 GB so far: 23.5 MB/s on average, 18.0 MB/s right now, 62% of what rsync has found yet
  last run 14:58 (3h20m ago): copied 1.2 GB in 2m00s at 10.0 MB/s; scan 30s; 4 new, 1 changed, 0 deleted
  typical copy speed 13.8 MB/s over the last 10 copies (slowest 10.0 MB/s, fastest 60.0 MB/s)
```

Per job: the run in progress (its phase, how long, bytes copied so far with the average and the current rate, how much of what the dry run found that is, and about how long is left), the last run (when, scan time, copy time, bytes, speed, what the dry run found, or why it failed), the typical copy speed over the last ten copies, and when the next run is due (`next run: in 30m00s`, or `due now`; a job without `interval` has none). A run whose process is gone prints `interrupted: pulley stopped while copying`. Reading the two times is how a slow job is told apart: a long scan is a tree with many files, a slow copy is the link or the disks.

`--json` prints the same as a JSON array (`id`, `desc`, `interval`, `state` of `running`, `interrupted` or `idle`, `live`, and the last runs oldest first) with nothing else on standard output, for another tool to read. Only `pulley daemon` records runs; a job run by hand with `pulley run` shows no history.

## daemon

```text
pulley daemon
```

Foreground loop. Requires `rsync`. Only jobs with `interval` are watched; with none: `daemon no jobs have interval set; nothing to watch. add interval = <seconds> to a job to include it.` and exit 0. Otherwise prints `daemon watching N job(s)` and `  <id> - every <N>s`, then runs the jobs as follows. It never exits on its own (stop with Ctrl-C or the service manager); it does exit, with an error, if a worker dies, so a service manager restarts it rather than leaving jobs unwatched.

**Jobs run at the same time.** Each job has a worker of its own, so a copy that takes hours (the first sync of a big drive) does not hold up the others. Jobs that share a **destination** share a worker and run one after another, in the order of the files, because two rsyncs must not write to one destination at once; the daemon says so when it starts. Give jobs distinct destinations if they should run side by side.

**Each pass** (every 1 s, per worker) finds the jobs that are due (never run, or `interval` seconds since the last start). For each it first checks the source (see [Sources that are sometimes absent](configuration.md#sources-that-are-sometimes-absent)). If the source is not there the job is **not run**; a single `daemon job <id>: source not available (<why>)` line is printed and logged, the source is looked at again about a minute later, and when it is back `daemon job <id>: source is available again` is printed and the job runs at once. A source that is there is synced: dry run; if there are changes, **sync without asking** (`no-confirm` is irrelevant in the daemon).

**Quiet output.** The daemon prints and logs counts, never a line per file, and shows no progress: copying millions of files writes a handful of lines, so a journal does not drop the lines that matter. Per job and run: `daemon running job <id>`, then, if something changed, `daemon job <id>: 6000 new, 12 changed, 3 deleted; synced in 4m12s`. The job's log has the same (see [Configuration](configuration.md#job-logs)).

**A host that goes away mid-sync.** If a sync fails and the source cannot be reached right after, it is treated as a source that is not there, not as a failed job: it is reported once, stays due, and resumes within a minute of the host coming back, not after its whole `interval`. A sync that fails with the source still there prints `daemon job <id> failed: <error>`, counts as an attempt (tried again at its `interval`), and the loop continues.

## service

```text
pulley service install
pulley service uninstall
pulley service status
```

Manages a background service that runs `pulley daemon`. The backend is detected at call time (Unix): systemd if `/run/systemd/system` exists, else runit if PID 1 is `runit`; otherwise `no supported init system detected (looked for systemd at /run/systemd/system, runit as PID 1); pulley service management currently supports systemd and runit`. On Windows it uses a scheduled task.

| Backend | install | uninstall | status |
|---|---|---|---|
| systemd (user) | Writes `~/.config/systemd/user/pulley.service`, `systemctl --user daemon-reload`, `systemctl --user enable pulley.service` and `restart pulley.service` (a daemon already running is restarted, so it picks up new settings); warns `user services only start at login by default; to start pulley at boot run: loginctl enable-linger <user>` if linger is off | `systemctl --user disable --now pulley.service`, removes the unit, `daemon-reload` | `systemctl --user status pulley.service` |
| runit | **Needs root** (`re-run as: sudo <exe> service install`): writes `/etc/sv/pulley/run` (`#!/bin/sh` / `exec chpst -u <user> <exe> daemon`, mode 0755, `<user>` = `$SUDO_USER`, else `$USER`, else `root`), symlinks it into the first existing of `/var/service`, `/etc/service`, `/run/runit/service`, runs `sv restart` | `sv down`, removes the link and `/etc/sv/pulley` (root) | `sv status <link>` |
| Windows | `schtasks /Create /TN Pulley /XML <file> /F`, a definition that runs `conhost.exe --headless <exe> daemon` at the user's logon without elevation, keeps running on battery, has no 72-hour limit, and restarts a minute after a failure (up to 5 times). Where that is refused, it falls back to `schtasks /Create /TN Pulley /TR ... /SC ONLOGON /RL LIMITED /F`, whose task Windows ends on battery and after 72 hours. Then `/End` and `/Run` | `/End` then `/Delete /TN Pulley /F` | `schtasks /Query /TN Pulley /V /FO LIST` |

The systemd unit (`unit_file_contents`):

```ini
[Unit]
Description=Pulley continuous sync daemon
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
ExecStart=<path of the pulley binary> daemon
Restart=on-failure
RestartSec=5

[Install]
WantedBy=default.target
```

On Windows `conhost.exe --headless` keeps the task from opening a console window; `pulley daemon` started by hand stays in its terminal. A task registered by an earlier pulley keeps its old command until `pulley service install` is run again.

The unit records the absolute path of the binary that ran `install`; reinstall after moving or upgrading it. Requires `systemctl` (`pulley service management needs a systemd user session`), `sv` and `chpst` for runit, `schtasks` on Windows.

## Sync behaviour

Both the dry run and the update run `rsync` with the job's **source directory as working directory** and the paths `"<src>/"` and `"<dest>/"` (a trailing slash is always appended, so the contents of `src` are synced into `dest`).

| Step | rsync arguments |
|---|---|
| Dry run | `-azuv --itemize-changes --stats --no-human-readable --outbuf=L --dry-run --delete`, plus `--chmod` if the job sets it and one `--exclude=<skip>` per `skip` entry. Its lines are counted as they arrive and never kept |
| Update | The same without `--dry-run`, with `--info=progress2`, and with `--delete` only if the job sets `delete = true` |

The dry run **always** includes `--delete`, so it reports deletions even for a job with `delete = false` that will not perform them (the summary says they are kept). It counts lines starting `*deleting`, new files (`>f+++++++++`, `<f+++++++++`) and changed files (`>f...`, `<f...`: `<` is a file sent to the other side); directories and changes of permissions or times alone are not counted. `-u` skips files newer on the destination, in the dry run as in the update.

For a local source the working directory is set to `src`; a remote source (`user@host:/path`, `host:/path`, `rsync://host/module`) has no directory to enter, so none is set. Transfers that involve a remote host get an `ssh` with timeouts and keepalives (see [Configuration](configuration.md#sources-that-are-sometimes-absent)).
