---
title: Scriptorium
parent: Services
nav_order: 19
has_children: true
---

Scriptorium is the ebook library and reader of the estate. It reads a folder of books (EPUB, MOBI, AZW3, PDF), keeps what it knows about them in Postgres, and lets each person browse by author, series, collection and tag, read EPUBs in the browser, download files, mark books read or unread, and keep track of how far they got. It also manages the devices a person reads on (a phone, an e-ink reader) and what each of them holds. The folder is only ever read, never written to.

## Crates

| Crate | Path | Version | Role |
|---|---|---|---|
| `scriptorium-core` | `services/scriptorium/core` | 0.1.0 | Wire model, the rules that turn the paths of the books folder into books (`library`), the EPUB package reader (`opf`), reading positions (`reader`), device kinds and formats (`device`), and the on-device ledger that makes offline work (`offline`). No I/O; builds for the browser. |
| `scriptorium-app` | `services/scriptorium/app` | 0.1.0 | Screens and the `Request`/`Msg` protocol (`quench-ui`). Translations are `service/i18n/*.ftl`. |
| `scriptorium-web` | `services/scriptorium/web` | 0.1.0 | `wasm32` module: `fetch` transport, `Request` to URL mapping, `Msg` from the answer. |
| `scriptorium` | `services/scriptorium/service` | 0.1.0 | The server: scanner, store, API, EPUB reading routes, SSO and page routes. Binary `scriptorium-service`. |

The foundry catalog module `scriptorium` (schema `scriptorium`) owns the tables. The sample library the local run reads is in `services/scriptorium/testdata/books`.

## Facts

* Default port under foreman: HTTPS 20443, redirect 20080, `BASE_PATH=/scriptorium`; the client is at `/scriptorium/ui/home`.
* Dependencies: Gatehouse (JWKS, SSO, readiness), Postgres (required: with the in-memory database every call that touches data answers `503`), Redis for sessions (in-process store when `REDIS_URL` is unset), the books folder, and a folder for covers.
* Authentication: all of `/api/v1` is behind `Auth`. The service checks the grant `scriptorium:read` for everything a person does with the library, their own progress and their own devices, and `scriptorium:write` for what is shared: tags and rescanning. Gatehouse's `viewer` template carries `read`, `editor` carries both. See [Authentication and permissions](../../guides/authentication.md).
* Progress and devices belong to the person: nobody sees another person's state, and a device that is not yours answers `404`.
* Not in Scriptorium: getting books from Kindle or Amazon. That has its own namespace; Scriptorium only knows files in a folder.

## Pages

| Page | Content |
|---|---|
| [API](api.md), [openapi.yaml](openapi.yaml) | The routes of `/api/v1` and the browser routes. |
| [The library](library.md) | How the folder is read: paths, names, EPUB metadata, covers, rescans. |
| [Reading](reader.md) | The EPUB reading view and how progress is kept. |
| [Devices](devices.md) | The device manager, the sync, and working offline. |
| [Metadata](metadata.md) | The sync that finds author photos and missing covers. |
| [Configuration](configuration.md) | Environment, volumes. |
| [Data](data.md) | Tables of the `scriptorium` schema. |
| [Operations](operations.md) | Running, the cluster, health, failure modes. |
| [Client](client.md) | Screens, requests, i18n. |

Shared behaviour (health routes, SSO routes, cookies, platform environment variables): [Common service runtime](../common-runtime.md).
