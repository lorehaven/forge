---
title: Files commands
parent: warehouse-cli
grand_parent: Command-line tools
nav_order: 3
---

`warehouse files ...`: plain file storage on the Warehouse. Since 2026-12-02 the commands use only routes the service has (the first version was written against a different file API; the change was made by `artificer`, see [Chat](../artificer/chat.md#the-first-real-run)). Checked against the service's routes (`services/warehouse/service/src/routers/files/`, equal to its `openapi.yaml`), by the crate's mock-server tests, and **run against that service itself** (built from this repository, started locally with scratch storages, 2026-12-03): every command below, nested folders, names with spaces and non-ASCII characters, a 300 KB file (the download's hash equals the upload's), a folder of 250 entries, and the errors. With the service's authentication on, the same run showed what it protects: listing the storages is open, every other route answers `403` without a token (hence [Signing in](#signing-in)). Not run: a signed-in request against a Gatehouse; that path is covered by the crate's tests against a mock one.

Registry selection: `--registry <NAME>`, else the active **files** registry (`resolve_files_registry_name`). The service URL is `[files] url`, else `[docker] url`, else `[crates] url`, followed by the registry's `base_path`.

## Signing in

A Warehouse with `SERVICE_AUTH_ENABLED=true` (the estate's) accepts the files routes only with a Gatehouse access token. The commands send `Authorization: Bearer <token>` whenever they have credentials, and nothing otherwise (a service with authentication off needs none). The credentials are the ones `anvil` uses, kept apart (`gatehouse-auth`):

```text
warehouse login [--gatehouse-url <URL>] [--username <NAME>] [--name <TOKEN NAME>] [--scope <service:action>]... [--days <N>]
```

Asks for the password (not echoed), signs in to Gatehouse with it, mints an **application token** (long-lived, revocable, named `warehouse on <host>` unless `--name`) and stores it in `.warehouse/secret.toml` of the current directory, or `.warehouse.secret.toml` when there is no `.warehouse/` there; the file is readable by its owner only and git-ignored. `--gatehouse-url` is Gatehouse with its base path (`https://host/gatehouse`) and may be left out once a login has stored it. `--scope warehouse:write` limits the token to what files need (the default is all of the owner's grants). The password is used for that one call.

Every later `files` command looks for the secret file in the current directory and each folder above it (so one `warehouse login` in your home folder serves everything below it), exchanges the application token for a short-lived access token, and sends it. A job with no secret file sets `WAREHOUSE_APP_TOKEN` and `WAREHOUSE_GATEHOUSE_URL`, which win over a stored file. A refusal (`401`/`403`) says so: `the service wants a sign-in for this: warehouse login`. Gatehouse refusing the application token (revoked, expired) says to log in again; Gatehouse being unreachable is an error, not a silent anonymous request.

Endpoints are under `/api/v1/files`; paths are percent-encoded.

| Command | Request |
|---|---|
| `storages` | `GET /api/v1/files` (a JSON array of `{name, owner?, quota_bytes?, used_bytes?, sync_enabled?}`; only the storages the caller may see) |
| `ls` | `GET /api/v1/files/<storage>?prefix=<folder>` (`{storage, prefix, entries: [{name, path, kind: "file" or "directory", size?}]}`, one level) |
| `upload` | `PUT /api/v1/files/<storage>/file?path=<remote path>` (`application/octet-stream`) |
| `preview` | `GET /api/v1/files/<storage>/file?path=<path>&disposition=inline` |
| `download` | `GET /api/v1/files/<storage>/file?path=<path>` (one file) |
| `delete` | `DELETE /api/v1/files/<storage>/file?path=<path>` |

The service has no routes for folders, bulk operations or zip downloads, so the commands `mkdir`, `rmdir`, `bulk-delete` and `bulk-download` of the first version were removed: a folder exists while a file is under it.

## storages

```text
warehouse files storages [--registry <NAME>]
```

Prints `registry: <name>` and one storage name per line, or `warehouse no storages configured`.

## ls

```text
warehouse files ls <STORAGE> [--path <PATH>] [--registry <NAME>]
```

`--path` is the folder, sent as the `prefix`; default `""` (root). The service answers in pages of 500 entries (`Link: ...; rel="next"`); the pages are followed, so a long folder is listed whole. Output: `registry:`, `storage:`, `prefix: /<prefix>`, blank line, then `dir  `/`file` rows `<kind> <size right-aligned to 10> <path>` (size `-` for directories), or `(empty)`.

## upload

```text
warehouse files upload <STORAGE> <LOCAL_FILE>... [--remote-dir <DIR>] [--registry <NAME>]
```

At least one file (`at least one local file is required`). Each file is read whole into memory and uploaded to `<remote-dir>/<file name>` (the directory is trimmed of `/`; without it the file name alone). Prints `warehouse uploaded <local> -> <remote path>` per file.

## preview

```text
warehouse files preview <STORAGE> <PATH> [--registry <NAME>]
```

Prints `storage:`, `path:`, a blank line and the file's content (as text, invalid UTF-8 replaced).

## download

```text
warehouse files download <STORAGE> <PATH> [--output <FILE>] [--registry <NAME>]
```

Downloads one file. The output name is `--output`, else the server's `Content-Disposition` file name, else `download.bin`. Prints `warehouse saved <file>`. The folder of `--output` must exist (`could not write <file> (does its folder exist?)`).

## delete

```text
warehouse files delete <STORAGE> <PATH> [--registry <NAME>]       -> file deleted: <path>
```

## files storage

Provisioning dynamic storages needs `warehouse:write` (see `warehouse login`). Sizes are bytes or `K`, `M`, `G`, `T` (1024-based).

```text
warehouse files storage create <STORAGE> --owner <USER> [--quota <SIZE>] [--max-file-size <SIZE>] [--sync]
warehouse files storage update <STORAGE> [--quota <SIZE>] [--max-file-size <SIZE> | --default-max-file-size] [--sync true|false]
warehouse files storage delete <STORAGE> --yes
```

`create` is `POST /api/v1/files`, `update` is `PATCH /api/v1/files/{storage}` with only what was given, `delete` is `DELETE /api/v1/files/{storage}`, which removes every file in the storage and so asks for `--yes`. Storages configured in the service's `FILE_STORAGES` cannot be changed this way. The service's reason is printed when it refuses.

## files sync

```text
warehouse files sync <STORAGE> [--since <ID>]
```

`GET /api/v1/files/{storage}/sync?since=<ID>`: one line per change after `ID` (id, operation, size, path), for a storage with sync turned on. Pass the last id printed to a later run to get only what is new.

## artifact

Application builds (`/api/v1/artifacts`), on the same registry and sign-in as the files commands. A target is `<program>/<platform>/<version_code>`; platforms are `android`, `linux`, `windows`, `macos`.

```text
warehouse artifact list [<PROGRAM>[/<PLATFORM>]]
warehouse artifact latest <PROGRAM>/<PLATFORM> [--format <FORMAT>]
warehouse artifact publish <TARGET> <FILE> [--format <FORMAT>] [--arch <ARCH>] [--version-name <NAME>] [--label <TEXT>] [--filename <NAME>]
warehouse artifact yank <TARGET> [--format <FORMAT>]
warehouse artifact unyank <TARGET> [--format <FORMAT>]
```

`list` alone shows the newest offered build of each program, platform and format. `--format` is required to publish anything but an android APK, whose version name and label the service reads from the file. A yanked version is no longer offered as latest but can still be downloaded.
