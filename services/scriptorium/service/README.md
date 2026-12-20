# Scriptorium Service
The estate's ebook library and reader.

## What it is
`scriptorium-service` reads the books folder (read-only), keeps the library's metadata and each person's reading progress in Postgres, serves the API and the browser client that draws them, serves the chapters of an EPUB so the browser can read it, and manages the devices books are read on.

## Use cases
- Browse books by author, series, collection and tag.
- Read an EPUB in the browser, or open a PDF; keep read state and progress, and pick up where you stopped on another device.
- Download a book, or send it to a registered device from the web.

## Configuration
Platform variables are the shared ones (see the common service runtime in the docs). The service's own:

| Variable | Default | Meaning |
|---|---|---|
| `BOOKS_DIR` | `/mnt/media/books` | The folder the library is read from; only read. |
| `COVERS_DIR` | `covers` | Where covers taken out of EPUBs are kept; writable, best persistent. |
| `SCAN_INTERVAL_SECS` | `900` | Seconds between rescans; `0`: at start and on request only. |
| `METADATA_SYNC_INTERVAL_SECS` | `0` | Seconds between runs of the metadata sync (author photos, missing covers); `0`: only on request. |
| `OPENLIBRARY_URL`, `OPENLIBRARY_COVERS_URL`, `WIKIPEDIA_URL` | the public sites | Where the sync looks; `METADATA_DELAY_MS` (300) paces it. |
| `DB_SCHEMA` | `scriptorium` | Postgres schema. |

Postgres is required: without it every call that touches data answers `503`. Tests of the database layer need `SCRIPTORIUM_TEST_DATABASE_URL`. Under foreman the sample library in `../testdata/books` is read.

## Devices and working offline


A device is a phone, a tablet or an e-ink reader the person reads on. The app on it registers itself once
(`POST /api/v1/devices`) and then syncs (`POST /api/v1/devices/{id}/sync`) whenever it has a network. Scriptorium knows
nothing about other ways of getting books onto a device (Kindle, Amazon): those live in their own namespace.

The app must keep working with no network for weeks, and must never sign the person out because of it. What that asks of
each side:

- **Signed in.** Native apps log in with their own client name (`scriptorium-android`, `scriptorium-desktop`, through
  `gatehouse_client::login_as`), so their session is long-lived and sealed on the device, like Daybook's and Forklift's. A
  network error or a 5xx is never a reason to sign out: only Gatehouse saying the credentials are wrong or the user is
  blocked is.
- **Reading offline.** The app keeps a `scriptorium_core::offline::Shelf`: the books it holds and every change not yet sent,
  each dated. It is plain JSON, saved by the app after every change. Recording a change never touches the network.
- **Syncing later.** `Shelf::begin_sync` makes the request and `Shelf::finish_sync` takes the reply. A sync that fails
  changes nothing, so the next one carries everything, however long after. A change the person made while a sync was in
  flight stays waiting.
- **Order does not matter.** The service merges per book by the time on each change (`at`): the newer one wins, even
  backwards; an undated report only moves the person forward. So a phone and an e-ink reader that were both offline end up
  with whichever was read last. A time in the future counts as now.
- **The device's clock.** Every reply carries the service's clock (`now`); the shelf keeps the difference and dates later
  changes with it, so a reader whose clock is wrong still orders its changes right.
- **Retrying is safe.** A sync can be sent twice. A book the library does not have is skipped, not an error.
- **What is fetched and removed** is decided at the sync: `download` lists books queued from the web (fetch each from
  `/api/v1/books/{id}/file/{format}`), `remove` lists books the person took off the device.
