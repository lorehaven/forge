---
title: pulley-wire
parent: Libraries
has_children: false
permalink: /libs/pulley-wire/
---

`pulley-wire` (library `pulley_wire`) is what a [pulley agent](../../cli/pulley/agent.md) and Gantry's [Pulley section](../../services/gantry/pulley.md) say to each other: the report of a device, the commands it is given and what it says of them, and the agent API's paths and timings. Both sides use it, so they cannot disagree. Only `quench-serde`, no I/O; it builds for the browser, so Gantry's page reads the same types.

## Facts

| | |
|---|---|
| Crate | `pulley-wire` 0.1.0, `libs/pulley-wire` |
| Used by | `pulley` (builds reports), `gantry` (stores them), `gantry-core` (shows them; re-exported as `gantry_core::wire`) |

## What is in it

| Item | |
|---|---|
| `Report` | `agent`, `contact_error`, `config_error`, `configs`, `jobs`, `allow`, `running` (command ids). Every field but the agent's basics has a default, so an older agent's report still reads. |
| `Agent` | `version`, `hostname`, `os`, `arch`, `booted` (optional), `started`, `sent`. Times are seconds since the epoch by the device's clock; compare them with `sent`. |
| `ContactError` | `since`, `last`, `failures`, `message`: the agent's last run of failed calls. |
| `ConfigFile` | `path`, `sha256`, `bytes`, `content` (up to `MAX_CONFIG_BYTES`, 64 KiB, UTF-8 only), `error`, `name` (when Gantry may edit it). |
| `Allow` | `run`, `config`, `update`, `roots`: the agent's `[allow]`. |
| `Command` | `id`, `kind` (one of `kinds::{RUN, DRY_RUN, RELOAD, WRITE_CONFIG, UPDATE}`), `job`, `name`, `content` (none deletes), `base_sha256`. |
| `CommandUpdate` | `output` (to add), `state`, `error`. Gantry keeps the last `MAX_OUTPUT_BYTES` (256 KiB). |
| `ENROLL_PATH`, `ENROLL_VALID_SECS`, `Enroll`, `Enrolled`, `normalize_code`, `show_code` | Enrollment: the route, how long a code works (15 min), what is sent and answered, and how a code is read (case, dashes and spaces ignored; 8 of `CODE_ALPHABET`, which has no `0`, `O`, `1` or `I`) and shown (`K7QM-4XPR`). |
| `command_path(id)`, `is_config_name` | `/agent/v1/pulley/commands/{id}`; a plain `*.toml` file name. |
| `JobReport` | `id`, `desc`, `src`, `dest`, `delete`, `interval`, `state`, `source` (`Source`), `live` (`Progress`), `runs` (`RunReport`, newest first, up to `RECENT_RUNS` = 5). |
| `REPORT_PATH`, `NEXT_PATH` | `/agent/v1/pulley/report`, `/agent/v1/pulley/next`, under Gantry's prefix. |
| `POLL_WAIT_SECS`, `OFFLINE_AFTER_SECS` | 25 and 90. |
| `KEY_PREFIX`, `is_key`, `is_device_id` | `pdk_` plus at least 32 characters; device names are 1–63 of `a-z0-9-`. |
