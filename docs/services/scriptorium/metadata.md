---
title: Metadata
parent: Scriptorium
grand_parent: Services
nav_order: 9
---

The folder says little about an author and nothing about what a book looks like. The metadata sync looks for the two things a library shows as pictures: a **photo of each author** and a **cover for each book that has none** (no image beside it and none inside its EPUB). It never changes what the folder and the books say, and never writes to the books folder.

## Running it

The **Metadata** page (`/ui/metadata`) starts it and shows its log while it runs; it is the same as `POST /api/v1/jobs` with `{"name": "metadata"}` and needs `write`. One job runs at a time; asking for a second one answers `409`. The log is kept in memory (up to 1 MiB) and read with `GET /api/v1/job?from=`, by an offset, so a page that was closed and opened again sees the whole run. `METADATA_SYNC_INTERVAL_SECS` runs it on a schedule; by default it does not.

## What it looks up

| Picture | Where, in this order |
|---|---|
| Author photo | Open Library (an author whose name matches, the `-L.jpg` of their key); then Wikipedia (the page of that name, only if it is a standard page whose description is of a writer and the name matches), its thumbnail. |
| Book cover | The ISBN the EPUB names, at Open Library; then a search by title and author surname, accepted only when the title (a subtitle after `:`, a bracket or a dash is allowed) and the author both match, by the cover id of the hit. |

A picture is accepted if it is a JPEG or PNG between 2 KB and 6 MB (Open Library answers a 1-pixel placeholder for a cover it does not have; the size and `default=false` keep that out). Wikipedia pictures are only taken from `upload.wikimedia.org` or the configured Wikipedia address. Files are kept in `COVERS_DIR` under `authors/{id}` and `fetched/{id}` and the database records the source.

The matching is strict on purpose: a wrong photo is worse than none.

## What it does not ask twice

What is not found is noted (`photo_checked_at`, `cover_checked_at`) and not asked about again for 30 days. **Look again for those not found** (`retry: true`) ignores the note. If ten requests in a row fail the run stops with an error and notes nothing for what it did not get an answer to, so the next run tries it again. A pause of `METADATA_DELAY_MS` separates the requests.

## Working offline

The library never depends on it: without network the job stops and the pictures it has found stay. The device apps read covers from the service like any other.
