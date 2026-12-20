---
title: Configuration
parent: Scriptorium
grand_parent: Services
nav_order: 5
---

## Service environment

Read in `services/scriptorium/service/src` (file in parentheses). Platform variables (`BASE_PATH`, `SERVER_ADDR`, `SERVICE_NAME`, `GATEHOUSE_*`, `REDIS_URL`, `RUST_LOG`, ...) are in [Common service runtime](../common-runtime.md).

| Variable | Default | Where | Meaning |
|---|---|---|---|
| `BOOKS_DIR` | `/mnt/media/books` | `domain/db.rs` | The folder the library is read from. Only ever read; mount it read-only. A folder that cannot be read answers the scan with an error (`503` on `POST /api/v1/scan`, a logged error at start). |
| `COVERS_DIR` | `covers` | `domain/db.rs` | Where covers taken out of EPUBs, and the covers and author photos found online or chosen (`fetched/`, `authors/`, `pdf/`, `manual/`), are kept (relative to the working directory). Must be writable and, to avoid taking them out again after every restart, persistent. |
| `SCAN_INTERVAL_SECS` | `900` | `main.rs` | Seconds between rescans. `0`: only at start and on request. An unparsable value gives 900. |
| `OPENLIBRARY_URL` | `https://openlibrary.org` | `domain/metadata.rs` | Where authors and books are searched by the [metadata sync](metadata.md). |
| `OPENLIBRARY_COVERS_URL` | `https://covers.openlibrary.org` | `domain/metadata.rs` | Where the covers and author photos are fetched from. |
| `WIKIPEDIA_URL` | `https://en.wikipedia.org` | `domain/metadata.rs` | Where the summary of an author is read (the portrait is taken from there, or from `upload.wikimedia.org`). |
| `METADATA_DELAY_MS` | `300` | `domain/metadata.rs` | Pause between two requests to these sites. |
| `METADATA_SYNC_INTERVAL_SECS` | `0` | `main.rs` | Seconds between sync runs. `0`: only when started from the Metadata page or `POST /api/v1/jobs`. |
| `DB_SCHEMA` | `scriptorium` | `domain/db.rs` | Schema the queries address. Not validated: it is interpolated into SQL. |
| `DATABASE_URL` | | platform | Postgres. Required: with the in-memory database the service starts, but every call that touches data answers `503`, because progress and devices would be lost on restart. |
| `WEB_DIR` | `web` | `forge-web` | Directory holding `app.wasm`. |
| `SERVICE_AUTH_ENABLED` etc. | | `JwtConfig::init` | See common runtime. With authentication off, every caller is the user `dev` with every grant; that user must exist in the realm for progress and devices to be stored. |

## Secrets

`GATEHOUSE_CLIENT_SECRET` (the OAuth client `scriptorium`, shared with Gatehouse's `CLIENT_SECRET_SCRIPTORIUM`) and `DATABASE_URL`. Names only.

## Under foreman

`foreman start scriptorium` (`foreman.toml`) builds `scriptorium-service`, waits for Gatehouse, serves HTTPS on `0.0.0.0:20443` with `BASE_PATH=/scriptorium`, and sets `BOOKS_DIR=../testdata/books`: the sample library in `services/scriptorium/testdata/books`. To read another folder set `BOOKS_DIR` in the environment of `foreman start`. Covers go to `services/scriptorium/service/covers` (ignored by git). Foundry installs the module `scriptorium` (`services/foundry/service/config/install.toml`).

## In the cluster

Image `scriptorium` (see [Operations](operations.md)). The homecloud package `forge` mounts the books folder read-only at `/books` and a data folder at `/data`, and sets `BOOKS_DIR=/books`, `COVERS_DIR=/data/covers`; see the Scriptorium page of the Forge deployment in the homecloud book.
