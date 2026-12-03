---
title: Recipes
parent: warehouse-cli
grand_parent: Command-line tools
nav_order: 5
---

The commands were run against a Warehouse started locally with its authentication off (see the [overview](index.md#verification-status)); the sign-in recipe is tested against a mock Gatehouse only.

## Point the CLI at a Warehouse

```bash
warehouse docker registry add main --url https://host --base-path /warehouse --use
warehouse crates registry add main --url https://host --base-path /warehouse --use
warehouse files  registry add main --url https://host --base-path /warehouse --use
```

Repeat `--base-path` on every `add` of the same name (see the gotcha on [Registry commands](commands-registry.md#add)). Add `--global` to keep it outside the project directory.

## Browse images

```bash
warehouse docker login --username me --password '...'
warehouse docker catalog --n 200
warehouse docker tags forge/hoist-service
```

## Yank a bad release

```bash
warehouse crates login --token '...'
warehouse crates versions quench-args --all
warehouse crates yank quench-args 0.1.4
warehouse admin gc --crates              # remove yanked tarballs
```

## Sign in to a Warehouse that wants a token

```bash
warehouse login --gatehouse-url https://host/gatehouse --username me --scope warehouse:write
warehouse files storages          # now sends the access token
```

For a CI job: set `WAREHOUSE_APP_TOKEN` and `WAREHOUSE_GATEHOUSE_URL` instead.

## Move files

```bash
warehouse files storages
warehouse files upload backups db.sql.gz --remote-dir 2026/10
warehouse files ls backups --path 2026/10
warehouse files download backups 2026/10/report.pdf --output report.pdf   # one file
```
