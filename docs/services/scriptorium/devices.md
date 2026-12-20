---
title: Devices
parent: Scriptorium
grand_parent: Services
nav_order: 4
---

A **device** is a phone, a tablet or an e-ink reader (`kind` is `phone`, `tablet` or `eink`) a person reads on. The person registers it once (the app on the device does it the first time it runs, or the web can) and then sees on the web which books it holds, how far each is read, and what waits to be fetched. Devices are per person, at most 20 each, and the name is unique among a person's devices.

Scriptorium knows nothing about other ways of getting books onto a device (Kindle, Amazon): those have their own namespace.

## What is shown

On the **Devices** page: each device with its kind, its last sync and how many books it holds and has waiting. A device's page lists its books with the state of each: **waiting for sync** (`queued`), **on the device** (`present`) or **being removed** (`remove`), and the progress the device reported. A book's page lists each device with **Send** or **Remove from device**.

The format put on a device is the best the book has for its kind: phones and tablets prefer EPUB, PDF, AZW3, MOBI in that order; e-ink readers EPUB, MOBI, AZW3, PDF. A format can be named; if the book has no file in a format the device can have, the request is refused.

## The sync

The app calls `POST /api/v1/devices/{id}/sync` whenever it has a network, with **everything it holds**:

```json
{"holdings": [{"book_id": "…", "format": "epub", "status": "reading", "percent": 35, "locator": "c:1:0.2", "at": 1766230000}]}
```

and gets back what to do:

```json
{"download": [{"book_id": "…", "title": "…", "format": "epub"}], "remove": ["…"], "now": 1766230012}
```

* A book the device lists becomes `present`; a queued book it lists is no longer waiting. A book it no longer lists is forgotten. A book queued from the web and not listed yet is in `download`; one marked for removal that is still listed is in `remove`.
* A book the library does not have, or has no file of, is skipped, not an error. At most 5000 holdings are read.
* Progress is **merged by time**. Each holding may carry `at`, when the person last changed it on the device, in seconds since 1970. If it is newer than the person's last change, the device wins, even if it goes backwards; with no `at`, the device only moves the person forward (a higher percent, or read). A time in the future counts as now, so a device with a wrong clock cannot win every later conflict. So a phone and an e-ink reader that were both offline end up with whichever was read last.
* `status` left out is worked out from `percent` (0 keeps it, below 100 is reading, 100 is read).
* A sync can be sent twice with the same result.

## Working offline

The app must work for weeks with no network and **never sign the person out because of it**:

* **Signed in.** Native apps log in with their own client name (`scriptorium-android`, `scriptorium-desktop`) through `gatehouse_client::login_as`, so the session is long-lived and sealed on the device, like Daybook's and Forklift's. A network error or a 5xx is never a reason to sign out; only Gatehouse saying the credentials are wrong or the user is blocked is.
* **Reading offline.** `scriptorium_core::offline::Shelf` is the device's ledger: the books it holds and every change not yet sent, each dated. It is plain JSON, saved by the app after each change; recording a change never touches the network.
* **Syncing later.** `Shelf::begin_sync` makes the request and `Shelf::finish_sync` takes the reply. A failed sync changes nothing, so the next one carries everything, however long after. A change made while a sync was under way stays waiting.
* **The device's clock.** Each reply carries the service's `now`; the shelf keeps the difference and dates later changes with it.
