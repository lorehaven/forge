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
| Book cover | The ISBN the EPUB names, at Open Library; then a search by title and author surname, accepted only when the title (a subtitle after `:`, a bracket or a dash is allowed) and the author both match, by the cover id of the hit; then, for a long title only, the title alone (see below). |

| Book cover, last resort | For a book still without one that has a PDF: **page one of the PDF**, drawn by `pdftoppm` (poppler, about 600 pixels wide), which for most books is the cover. |

A picture is accepted if it is a JPEG or PNG between 2 KB and 6 MB (Open Library answers a 1-pixel placeholder for a cover it does not have; the size and `default=false` keep that out). Wikipedia pictures are only taken from `upload.wikimedia.org` or the configured Wikipedia address. Files are kept in `COVERS_DIR` under `authors/{id}` and `fetched/{id}` and the database records the source.

The matching is strict on purpose: a wrong photo is worse than none. What it makes allowances for:

* **Editions.** "Człowiek istota społeczna. Wydanie nowe" is looked up without the edition. A volume ("Tom 2", "t. 1") is not dropped: each volume of a work has a cover of its own, and a catalogue rarely has them.
* **Filing form.** A catalogue's "Duty, The" is "The Duty"; an accent it wrote apart ("Ne ·cka") does not split a name.
* **A book named only for its series.** The EPUBs of a series often carry the series' name as their title. Such a book (title the same as the series, with a number) is matched by its number: "Condemned" number 1 is "Condemned Book 1", "Condemned: Book #1" or "Condemned 1", and no other number.
* **The title alone.** Translations are often filed at Open Library under another author or under an editor, so when the title and the surname together find nothing, a title of **four words or more** is looked up without the author and accepted if exactly one cover answers to it. Two covers, or a short title ("Psychologia kliniczna" is the title of a dozen books) are not accepted. Such a cover is marked `cover_source = 'openlibrary-title'`, and the log says `cover from openlibrary-title`, so these can be looked over (and taken off, see below).

## First pages of PDFs

After the catalogues, every book that is still without a cover and has a PDF gets the first page of it (`pdftoppm -f 1 -l 1`, a minute at most per file). It is the last resort: it is marked `cover_source = 'pdf'` (the log says "the first page of the PDF used"), is kept in `COVERS_DIR/pdf/`, and a catalogue cover found later does not replace it unless the first page is taken off. Many first pages are real covers; some are a title page or a text page, and **Remove this cover** takes such a one off for good (the sync does not make it again; `cover_source` becomes `removed`). The image installs poppler (`poppler-utils`, `RUNTIME_PACKAGES` in `.anvil/docker.toml`); without `pdftoppm` the step says so in the log and is skipped. Only PDFs: an EPUB or a MOBI has no page that stands for a cover.

## Choosing a cover by hand

Where nothing is found, or what was found is wrong, a person can choose the picture: **Choose a cover** on the book's page picks a JPEG or PNG from the device (`PUT /api/v1/books/{id}/cover`, the picture as the body, 200 bytes to 6 MB, `write`). It becomes the cover whatever the book already had (the one in the EPUB, or beside it, comes back if it is taken off), is kept in `COVERS_DIR/manual/`, is not looked for again by the sync, and a rescan leaves it. **Remove this cover** (`DELETE`) takes off a cover that was chosen or found online; the sync does not look again for 30 days (or until **Look again**). The book's own cover (beside it, or in its EPUB) cannot be taken off, only covered. A URL is not accepted: the service would have to fetch an address a client names.

## What it does not ask twice

What is not found is noted (`photo_checked_at`, `cover_checked_at`) and not asked about again for 30 days. **Look again for those not found** (`retry: true`) ignores the note. If ten requests in a row fail the run stops with an error and notes nothing for what it did not get an answer to, so the next run tries it again. A pause of `METADATA_DELAY_MS` separates the requests.

## Working offline

The library never depends on it: without network the job stops and the pictures it has found stay. The device apps read covers from the service like any other.
