---
title: Files commands
parent: warehouse-cli
grand_parent: Command-line tools
nav_order: 3
---

`warehouse files ...`: plain file storage on the Warehouse. Checked against the service's routes (`services/warehouse/service/src/routers/files/`, equal to its `openapi.yaml`) and by the crate's mock-server tests; not run against a live Warehouse. Since 2026-12-02 the commands use only routes the service has (the first version was written against a different file API; the change was made by `artificer`, see [Chat](../artificer/chat.md#the-first-real-run)).

Registry selection: `--registry <NAME>`, else the active **files** registry (`resolve_files_registry_name`). The `--help` texts of these options say "defaults to active docker registry"; the code uses the files one (see `docs/_reports/cli.md` in the repository). The service URL is `[files] url`, else `[docker] url`, else `[crates] url`, followed by the registry's `base_path`. **No Authorization header is sent** by any `files` command.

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

`--path` is the folder, sent as the `prefix`; default `""` (root). Output: `registry:`, `storage:`, `prefix: /<prefix>`, blank line, then `dir  `/`file` rows `<kind> <size right-aligned to 10> <path>` (size `-` for directories), or `(empty)`.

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

Downloads one file. The output name is `--output`, else the server's `Content-Disposition` file name, else `download.bin`. Prints `warehouse saved <file>`.

## delete

```text
warehouse files delete <STORAGE> <PATH> [--registry <NAME>]       -> file deleted: <path>
```
