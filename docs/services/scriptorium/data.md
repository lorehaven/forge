---
title: Data
parent: Scriptorium
grand_parent: Services
nav_order: 6
---

Scriptorium owns the schema `scriptorium` (foundry module `scriptorium` 0.1.0, requires `auth@^0.2` and `quench-core@^0.1`; default schema `scriptorium`). Migrations are in `services/foundry/service/migrations/scriptorium`, in order. The service has no migrations of its own. Nothing is kept in memory between requests. Files: the covers folder, and the books folder (read only).

## Migrations

| Id | Creates |
|---|---|
| `0001-library` | `authors`, `series`, `books`, `book_authors`, `book_files`, `tags`, `book_tags`, `progress` and their indexes |
| `0002-epub-metadata` | `books.cover_cache`, `meta_size`, `meta_title`, `meta_series`, `meta_series_index` |
| `0003-devices` | `devices`, `device_books` and an index |
| `0004-metadata` | `authors.given_name`, `surname`, `photo`, `photo_source`, `photo_checked_at`, `ol_key`; `series.author_id`; `books.isbn`, `cover_fetched`, `cover_source`, `cover_checked_at`; the index `authors_sort_idx`. Fills the name parts and the series authors of what is there |

## Library

| Table | Holds |
|---|---|
| `authors` | `id`, `key` (unique, from the name), `name` (display), `sort` ("Surname, Given"), `given_name` and `surname` (the parts of the name; the surname alone for a name of one word), `photo` (file under `COVERS_DIR`), `photo_source` (`openlibrary` or `wikipedia`), `photo_checked_at` (when the sync last looked), `ol_key` (the Open Library key). |
| `series` | `id`, `key`, `name`, `author_id` (the main author of its first book). A series belongs to its main author, so two authors can both have a "Solo". |
| `books` | One row per book, whatever formats it comes in: `id`, `key` (unique: its folder and file name under the books folder; what stays the same, so progress stays with it), `title`, `sort_key`, `collection`, `series_id`, `series_index`, `year`, `cover_path`, `cover_cache`, `isbn` (from the EPUB), `cover_fetched` (a file under the covers folder: `fetched/`, `pdf/`, or `manual/` for one chosen), `cover_source` (`openlibrary`, `openlibrary-title`, `pdf` for the first page of a PDF, `manual`; `removed` once a person took it off, so it is not made again), `cover_checked_at` (when it was set or looked for; see [Metadata](metadata.md)), `opf_path`, `locked` (edited by hand: a rescan leaves it), `missing` (the files are gone), `scan_id`, `meta_*` (what the EPUB said, see [The library](library.md)), `added_at`, `updated_at`. |
| `book_authors` | `(book_id, author_id)` and `position` (0 is the main author). This is what gives a book its author or authors: a book has no `author_id` of its own, so a book of two authors is in both their lists. |
| `book_files` | One row per format: `(book_id, format)`, `path` under the books folder, `size`. |
| `tags`, `book_tags` | Shared tags: `name` is unique. |

## Per person

| Table | Holds |
|---|---|
| `progress` | `(username, book_id)`, `status` (`unread`, `reading`, `read`), `percent`, `locator` (where the reader stopped, in the words of the format; the web reader writes `c:<chapter>:<0..1>`), `updated_at`. No row means unread. `username` refers to the realm's `auth.users` and cascades. |
| `devices` | `id`, `username`, `name` (unique per person), `kind` (`phone`, `tablet`, `eink`), `created_at`, `last_seen_at` (the last sync). |
| `device_books` | `(device_id, book_id)`, `format`, `state` (`queued`, `present`, `remove`), and what the device last reported: `percent`, `status`; `updated_at`. The person's own state is in `progress`, not here. |

Deleting a device deletes its rows in `device_books`; deleting a book (never done by the scanner, which marks it missing) deletes the progress and device rows for it.
