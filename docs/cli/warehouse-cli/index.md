---
title: warehouse-cli
parent: Command-line tools
nav_order: 3
has_children: true
permalink: /cli/warehouse-cli/
---

The command-line client of the Warehouse service (Docker registry, Cargo registry, file storage, admin). Package `warehouse-cli`, binary **`warehouse`**.

Version: `warehouse 0.1.16` (`forge/cli/warehouse-cli/Cargo.toml`). Library crate `warehouse_cli` (modules `application`, `cli`, `config`, `domain`, `ui`, `api::{admin_api,crates_api,docker_api,files_api}`).

## Install

```bash
cd forge/cli/warehouse-cli
cargo install --path .       # installs the binary `warehouse`
```

No external tools are needed. The commands are async (tokio) and use `quench-client`.

## Command tree

```text
warehouse docker   registry <add|list|use|remove>   login   catalog   tags
warehouse crates   registry <add|list|use|remove>   login   search   versions   yank   unyank
warehouse files    registry <add|list|use|remove>   storages  ls  upload  preview  download  delete  sync  storage <create|update|delete>
warehouse artifact list  latest  publish  yank  unyank
warehouse login    (Gatehouse sign-in for the files commands)
warehouse admin    gc
```

There are no global options besides `-h/--help` and `-V/--version`. The tool has no `rivet` commands: rivets are handled by `riveter publish|pull|remote`. `anvil artifact release` builds and publishes app artifacts; `warehouse artifact` handles files that are already built.

Every run prints a boxed banner (`Warehouse CLI` / `docker crates files artifact admin`) first, then status lines of the form `warehouse <message>` (colour: green ok, yellow warn, red error).

## Registries and configuration (summary)

A *registry* is a named TOML file holding the URLs (and credentials) of one Warehouse for the three kinds at once. Which registry a command uses is chosen with `--registry <name>` or the *active* registry of that kind. Files live under `.warehouse/` (local, default) or `~/.config/warehouse/` (`--global`). Details and the file schema are on the [Configuration](configuration.md) page.

## Exit codes

| Code | When |
|---|---|
| `0` | Success (also `registry list` with nothing configured: a warning only). |
| `1` | Any error: printed as `Error: <message>` (for example `Error: registry 'nope' does not exist`). |
| `2` | Argument parse error. |

## Verification status

Run against the Warehouse service built from this repository and started locally (scratch storages, authentication off; 2026-12-03): every `files` command, `docker catalog|tags` (an image put with `curl`), `crates search|versions|yank|unyank` (a scratch crate published with `cargo publish`, in a scratch cargo home), `admin gc`, and the registry commands with a scratch `.warehouse/` and a scratch `HOME`. With authentication on (same service) the refusals of the files routes were seen, and the sign-in is tested against a mock Gatehouse. **Not run:** a signed-in request against a real Gatehouse and a Warehouse with authentication on; the Bearer-token flow of `docker` against a real client (`docker push`); the `crates` commands with authentication on.

## Where to go next

* [Registry commands](commands-registry.md): `registry add|list|use|remove` for docker, crates and files.
* [Docker, crates and admin commands](commands-docker-crates.md).
* [Files commands](commands-files.md), with storage provisioning, `files sync` and the `artifact` commands.
* [Configuration](configuration.md) and [Recipes](recipes.md).
