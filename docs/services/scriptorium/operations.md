---
title: Operations
parent: Scriptorium
grand_parent: Services
nav_order: 7
---

## Run locally

`foreman start scriptorium` (`foreman.toml`) starts Postgres, Redis and Gatehouse as needed, installs the schema, builds the browser client (`scripts/web.sh`) and serves `https://localhost:20443/scriptorium/ui/home` over the sample library. See [Running the estate locally](../../guides/running-locally.md).

Without a realm, against a Postgres that has the schema (`foundry apply --catalog services/foundry/service/migrations --database-url <url> --install scriptorium`), from `services/scriptorium/service`:

```bash
SERVICE_AUTH_ENABLED=false GATEHOUSE_URL=http://127.0.0.1:1 DATABASE_URL=<url> BOOKS_DIR=../testdata/books \
SERVER_ADDR=127.0.0.1:20443 BASE_PATH=/scriptorium ../../../target/debug/scriptorium-service
```

The user `dev` must exist in the realm (`auth.users`) for progress and devices to be stored: they refer to it.

## Tests

`cargo test -p scriptorium-core -p scriptorium-app -p scriptorium-web -p scriptorium`. The database tests of the service need `SCRIPTORIUM_TEST_DATABASE_URL`, a throwaway Postgres with the module installed (every test empties scriptorium's tables first); without it they print "skipping" and pass. Conveyor sets it in the `test` stage. See [Testing](../../guides/testing.md).

## In the cluster

Image `scriptorium`, built from `images/Dockerfile.alpine` with `RESOURCE_DIR=web` and `WASM_PACKAGE=scriptorium-web` (`.anvil/docker.toml`; registries `ossiriand.arda:8080/forge` and `ennor.ddns.net/forge`). The `config` directory of the service is empty (`.gitkeep`) but must exist: the Dockerfile copies it. Deployed by the homecloud package `forge`:

* one replica, `Recreate`: the service is the only writer of the covers folder, and a rescan must not run twice at once;
* the books folder mounted **read-only** (`/mnt/media/books` on ossiriand, the folder Kavita and LazyLibrarian use) at `/books`;
* a data folder (`/mnt/tools/forge/scriptorium`) at `/data`, of which `/data/covers` is `COVERS_DIR`: back it up if re-extracting covers is slow, it can be rebuilt otherwise;
* the container runs as root because kubelet creates the host folder as `root:root`; the books cannot be written anyway.

Release order: Foundry first (its image carries the migrations), then Gatehouse (the client, the permission block and the home card), then Scriptorium.

## Outbound traffic

Only the [metadata sync](metadata.md) goes out: to `openlibrary.org`, `covers.openlibrary.org`, `en.wikipedia.org` and `upload.wikimedia.org` over HTTPS. A cluster that allows no outbound traffic only loses that job; everything else works from the folder and the database.

## Health

`/health`, `/health/live`, `/health/ready` ([Common service runtime](../common-runtime.md)). The service is ready after Gatehouse's `/health/ready` answers 2xx. A scan error does not affect readiness.

## Logs

`quench_log` via `quench_starter::logging::init()`. Messages worth knowing: `Scriptorium service starting`, `scanned the books folder: N books, N files, N missing`, `scanning the books folder failed: <error>`.

## Failure modes

| Symptom | Cause |
|---|---|
| Every data call answers `503` "needs Postgres" | `DATABASE_URL` unset or the in-memory database in use. |
| `503` "the books folder cannot be read" | `BOOKS_DIR` missing or not mounted. The service stays up and rescans at the next interval. |
| Library empty after the first start | The first scan is still running (it reads every EPUB once), or `BOOKS_DIR` holds no readable formats. See the log line. |
| A progress or device write answers `400` "that person or book does not exist" | The caller is not in the realm's users (with authentication off: no `dev` user), or the book is gone. |
| The metadata sync says "do not answer" and stops | Ten requests in a row failed: no network, or the sites refuse the service. What was not answered is not marked as looked for, so the next run tries it again. |
| An author or book has no picture although it exists online | The sync is strict (the name or title must match, and an author's Wikipedia page must describe a writer); a wrong picture is worse than none. Look again with **Look again for those not found**. |
| The sync's log says "pdftoppm is not installed" | The image was built without poppler (`RUNTIME_PACKAGES = "poppler-utils"` for `scriptorium` in `.anvil/docker.toml`): PDFs' first pages are skipped. |
| Covers missing after a restart | `COVERS_DIR` is not persistent; they are taken out again at the next scan. |
| A book disappeared from lists | Its files are gone from the folder: it is marked missing, its progress is kept. |
| `404` "the browser client is not installed on this server" | `app.wasm` not in `WEB_DIR`. |
