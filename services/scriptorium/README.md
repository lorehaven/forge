# Scriptorium

The ebook library and reader. It reads a folder of books (EPUB, MOBI, AZW3, PDF) and never writes to it, keeps the metadata and each person's progress in Postgres (the schema `scriptorium`, Foundry module `scriptorium`), reads EPUBs in the browser, and manages the devices a person reads on. A Quench service in the shape of Gauge and Workbench. Docs: [`docs/services/scriptorium`](../../docs/services/scriptorium/index.md).

| Crate | Path | Role |
|---|---|---|
| `scriptorium-core` | [`core/`](./core/) | Wire model, how paths become books, the EPUB package reader, reading positions, device rules and the offline ledger. No I/O. |
| `scriptorium-reader` | [`reader/`](./reader/) | An EPUB opened on a device and cut into pages. |
| `scriptorium-mobile` | [`mobile/`](./mobile/) | The screens of the phone and e-ink app. |
| `scriptorium-host` | [`host/`](./host/) | The app's session, files on the device, downloads and sync. |
| `scriptorium-surface` | [`surface/`](./surface/) | The program the Android host (`android/`) runs. |
| `scriptorium-app` | [`app/`](./app/) | Screens (`quench-ui`) over `Request`/`Msg`. |
| `scriptorium-web` | [`web/`](./web/) | The browser client (WebAssembly), at `/ui/home`. |
| `scriptorium` | [`service/`](./service/) | The server: scanner, store, API, EPUB routes, SSO. Binary `scriptorium-service`. |

`testdata/books` is a small sample library (made-up books) that foreman reads, so the service can be tried without a real collection; see [`testdata/README.md`](./testdata/README.md).

```text
foreman start scriptorium   postgres, the schema (foundry), the service on https://localhost:20443/scriptorium/ui/home
foreman run web             build the browser client into service/web/app.wasm (before the first start)
```

Access is `scriptorium:read` (browse, read, download, one's own progress and devices) and `scriptorium:write` (shared tags, rescanning). Not here: getting books from Kindle or Amazon, which has its own namespace.
