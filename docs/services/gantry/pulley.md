---
title: Pulley
parent: Gantry
grand_parent: Services
nav_order: 11
---

Devices that run a [pulley agent](../../cli/pulley/agent.md): machines that run pulley's backups where Gantry cannot reach them. They call Gantry, and the Pulley section shows whether each one is up and what it last said about its jobs; on a device that allows it, it runs jobs and edits the configuration there. Sources: `service/src/domain/{pulley,pulley_commands}.rs`, `service/src/routers/api/pulley.rs`, `service/src/routers/agent.rs`, `core/src/pulley.rs`, `app/src/screens/pulley.rs`. The report's format is the [pulley-wire](../../libs/pulley-wire/index.md) library.

## The pages

- **`/ui/pulley`:** one card per device, showing:
  - online (green), offline (red) or never seen (grey)
  - host, OS and pulley version
  - how many jobs it has and how many are failing
  - when it was last seen
  - its worst note

  People with `deploy` also get the form to add a device. The page asks again every 10 seconds.
- **`/ui/pulley/{id}`:** the device's notes, worst first, then:
  - the device: last contact, host, system, version, when the agent and the device started, last report, who added it
  - every job: from and to, interval, source, what it is doing now, and its last run with its error
  - the configuration files, each opening to its text

  - the commands given to the device, newest first: what, who, when, how it went, its output (the last 4 KiB), and why it failed

  People with `deploy` also get **New key** and **Remove**, each asking first. On a device that allows it (its `[allow]`, as reported) they also get **Run** and **Dry run** per job, **Run all**, **Reload** and **Update pulley** (asks first), and per configuration file **Edit** and **Delete** (asks first), plus **New file**. What the device does not allow is said, with the setting that would allow it. The editor is apart from the rest of the page, so what is typed survives the page asking again; it sends the file with the hash of the version that was opened. A waiting command can be cancelled. The device page asks for the commands every 2 seconds.

After **Add device** or **New key**, the page shows the command to run on the device, `pulley agent enroll <server> <code>`, with a one-time code that works for 15 minutes. Folded under it is the agent's settings file with the key, for setting up by hand. Whichever is used first counts. Both are shown once: leaving the page, or **I saved it**, hides them. Until the device enrolls, its page says how long the code still works.

### Notes

Notes are worked out in `gantry_core::pulley::notes`, from the device as the API gives it.

| Note | When | Level |
|---|---|---|
| Waiting for the device to enroll: the code works for X more | Never seen, and its code still works. | info |
| Not heard from yet | The device was never seen (and has no working code). | info |
| Offline: not heard from for X | Nothing for 90 s or more. | error |
| Its configuration does not load | The report carries a parse error; the daemon runs no jobs. | error |
| It could not reach Gantry for X, until Y ago | The agent reported contact trouble that ended less than a day ago. | warning |
| The device started X ago / Pulley restarted X ago | Within the last 15 minutes. A boot is shown instead of the agent's start when it is known. | info |
| `job`: its source has not been there for X | The daemon last found the source unreachable or not ready. | warning |
| `job`: the last run failed X ago | The newest run failed (and the source is there). | warning |

## API

The pages use these routes, under `/api/v1`, behind the realm's login:

| Route | Permission | What it does |
|---|---|---|
| `GET /api/v1/pulley/devices` | `read` | Every device (`PulleyDevice`). Configuration files have their hashes but not their text. |
| `GET /api/v1/pulley/devices/{id}` | `read` | One device, with the files' text. `404` when there is no such device. |
| `POST /api/v1/pulley/devices` `{"id":"nas"}` | `deploy` | Adds a device and answers `201` with `{id, key, server, code}`. `code` is the one-time enrollment code (`K7QM-4XPR`). `server` is Gantry's address as the caller reached it (from `X-Forwarded-Proto` and `Host`, plus `BASE_PATH`). `400` for a name that is not 1–63 of `a-z0-9-`; `409` when the name is taken. |
| `POST /api/v1/pulley/devices/{id}/key` | `deploy` | A new key, answered like the add. The old one stops working. |
| `DELETE /api/v1/pulley/devices/{id}` | `deploy` | `204`; the key stops working, and its commands go. The device keeps its own files. |
| `GET /api/v1/pulley/devices/{id}/commands` | `read` | The last 20 commands (`PulleyCommand`), newest first; each output cut to its last 4 KiB (`truncated`). |
| `GET /api/v1/pulley/commands/{id}` | `read` | One command with all the output kept (the last 256 KiB). |
| `POST /api/v1/pulley/devices/{id}/commands` | `deploy` | Gives a command, `201`: `{"kind":"run","job":"docs"}` (`job` may be `all`), `{"kind":"dry_run","job":"docs"}`, `{"kind":"reload"}`, `{"kind":"update"}`, `{"kind":"write_config","name":"jobs.toml","content":"...","base_sha256":"..."}` (no `content` deletes; empty `base_sha256` for a new file). `400` when the device has not reported, does not allow it, has no such job, or the name or size is wrong. A device waiting at `next` gets it at once. |
| `POST /api/v1/pulley/commands/{id}/cancel` | `deploy` | `204` while the device has not taken it; `409` after. |

`PulleyDevice` has these fields:
- `id`
- `online`: heard from within 90 s
- `silent_secs`: since the last call; `null` if never
- `reported_secs`: since the last report
- `created_by`
- `created_at`
- `report`: the latest report, as sent
- `enroll_secs`: how long its enrollment code still works; `null` when it has none

The agents use these routes, outside `/api/v1`, so the realm's login does not apply. Each carries `Authorization: Bearer pdk_...`, and the key alone says which device is calling.

| Route | What it does |
|---|---|
| `POST /agent/v1/pulley/enroll` `{"code":"K7QM-4XPR"}` | No key: trades a working enrollment code for a new key, `200` `{device, key}`. The key replaces the one shown, and the code is spent. `404` for a code that is wrong, used or expired; `429` after 20 wrong codes in a minute, from anyone. |
| `POST /agent/v1/pulley/report` | Keeps the report as the device's latest. `204`. |
| `GET /agent/v1/pulley/next?wait=25` | The device's oldest waiting command (`200`, pulley-wire `Command`), or `204` after up to 25 s with none (`wait` cannot make it longer). A command given meanwhile ends the wait at once. |
| `POST /agent/v1/pulley/commands/{id}` | Output to add and maybe a state (`running`, `succeeded`, `failed`), as pulley-wire `CommandUpdate`. `204`; `410` when the command is over or not this device's. |

All but `enroll` answer `401` for a missing, unknown, rotated or removed key, and both mark the device seen. The ingress's 60-second proxy timeout leaves room for the wait.

### How a command goes

`queued` → `sent` (handed out by `next`) → `running` (the device says it took it, at once) → `succeeded` or `failed`. Also:

- `cancelled`: cancelled while `queued`.
- Back to `queued`: handed out but never said taken within 30 s. The answer went to a wait whose agent was gone; a killed agent's wait stays open here until it times out. The agent remembers the last 100 commands it ran, so one handed out twice is answered, not run twice.
- `lost`: `running` but no longer in the device's report a minute after it was handed out (pulley restarted, the device went down).

## Data

These are Foundry module `gantry`, migrations `0006-pulley-devices`, `0007-pulley-commands` and `0008-pulley-enroll`: `pulley_devices`, and `pulley_commands` (id, device with `ON DELETE CASCADE`, kind, job, name, the command as sent in `body` JSONB, state, output, error, who asked, created/sent/finished times).

| Column | |
|---|---|
| `id` | The device's name; primary key. |
| `key_hash` | Hex SHA-256 of the key, unique. The key itself is never stored. |
| `created_by`, `created_at` | Who added it. |
| `last_seen` | Gantry's clock at the device's last call of any kind: what "online" is judged by. |
| `enroll_hash`, `enroll_until` | SHA-256 of the one-time enrollment code (unique), and until when it works. Cleared when it is traded, and on the device's first call with its key. |
| `report`, `reported_at` | The latest report (JSONB, as sent) and when it came. A report this Gantry cannot read is treated as none. |

## Not yet

- The page shows the last 4 KiB of a command's output; the whole (last 256 KiB) is only in the API.
- A configuration file larger than 64 KiB or not UTF-8 is shown by hash only, so it cannot be edited here.
- An update builds pulley on the device with cargo, so the device needs Rust. Gantry does not say whether a newer version exists; the command finds out.
- There is no alert when a device goes offline, by design: the note on the page is the signal.
