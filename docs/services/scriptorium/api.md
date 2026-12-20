---
title: API
parent: Scriptorium
grand_parent: Services
nav_order: 1
---

The HTTP API of Scriptorium 0.1.0, described by [openapi.yaml](openapi.yaml) (OpenAPI 3.1.0; `anvil docs check` compares it with the routes in the service's source). Everything under `/api/v1` is behind the realm's `Auth` middleware: a bearer token or the session cookie, audience `scriptorium`. Paths are relative to `BASE_PATH`.

Errors are `{"error": "..."}` with the status: `400` for something the caller sent, `401` without a session, `403` without the grant, `404` for something that is not there (or is not the caller's), `503` when the service has no Postgres or the books folder cannot be read.

## Library

| Route | Needs | Answer |
|---|---|---|
| `GET /me` | read | The signed-in user. |
| `GET /books?q=&author=&series=&collection=&tag=&status=&page=&per_page=` | read | `{books, total}`; `status` is the caller's own; 48 a page, at most 200. |
| `PUT /books/{id}/cover` | write | The body is the picture itself (JPEG or PNG, up to 6 MB): it becomes the cover, wins over the book's own, and is kept through rescans. The book after the change; `400` for something that is not a picture. |
| `DELETE /books/{id}/cover` | write | Takes off a cover that was found online or chosen (the book's own cannot be): the book after; `400` for one that is its own. |
| `GET /books/{id}` | read | One book with its formats, tags and the caller's state. |
| `PUT /books/{id}/progress` | read | Body `{status?, percent?, locator?}`; the state after the change. `400` for a status that is not `unread`, `reading`, `read` or a percent outside 0 to 100. |
| `PUT /books/{id}/tags` | write | Body `{tags: [...]}` replaces the tags (shared by everyone). |
| `GET /authors?collection=` | read | `[{id, name, given, surname, count, has_photo}]` by surname; `name` is "Surname, Given names" (so it is for the authors of a book and of a series). |
| `PUT /authors/{id}` | write | Body `{given, surname}` puts the name right by hand (the given names may be empty, the surname may not): the `Author` after the change; `400` for no surname, `404` for no such author. A rescan does not undo it; an author with no photo is looked for again under the new name. |
| `GET /authors/{id}/photo` | read | The photo the metadata sync kept; `404` without one. |
| `GET /series?collection=` | read | `[{id, name, author, count, covers}]` by name: `author` is the main author of the first book (or `null`), `covers` are the ids of up to three books that have a cover. |
| `GET /collections` | read | `[{id, name, count}]` by name: the libraries. |
| `GET /tags?collection=` | read | `[{id, name, count}]` by name. |

`?collection=` on `/authors`, `/series` and `/tags` narrows the answer (and the counts) to the books of that collection; without it, or empty, it is all of them.
| `POST /jobs` | write | Body `{name: "metadata", retry?}` starts the [metadata sync](metadata.md): `{started: true}`, or `409 {started: false}` when one is running. |
| `GET /job?from=` | read | `{name, running, error, log, offset}`: the log from the offset (bytes) given; ask again from the `offset` returned. |
| `POST /scan` | write | Reads the books folder now: `{books, files, missing}`. |

## Files and reading

| Route | Needs | Answer |
|---|---|---|
| `GET /books/{id}/file/{format}` | read | The file as an attachment; `?inline=1` shows it in the browser. `format` is `epub`, `azw3`, `mobi` or `pdf`. |
| `GET /books/{id}/cover` | read | The cover image, from beside the book or taken out of the EPUB. |
| `GET /books/{id}/epub` | read | `{title, chapters, chapter, at}`: the chapters in reading order and where the caller stopped. |
| `GET /books/{id}/epub/{path}?at=` | read | A file inside the EPUB. A chapter comes with the position tracker added. See [Reading](reader.md). |

## Devices

| Route | Needs | Answer |
|---|---|---|
| `GET /devices`, `POST /devices` | read | The caller's devices; register one with `{name, kind}`. |
| `GET /devices/{id}`, `DELETE /devices/{id}` | read | A device with its books; forget it. |
| `POST /devices/{id}/books` | read | Queue a book for the device: `{book_id, format?}`. |
| `DELETE /devices/{id}/books/{book}` | read | Cancel a queued book, or mark a held one for removal. |
| `POST /devices/{id}/sync` | read | What the app on the device calls. See [Devices](devices.md). |
| `GET /books/{id}/devices` | read | Each of the caller's devices and whether it has the book. |

## Browser routes

`/ui`, `/ui/home`, `/ui/books`, `/ui/books/{id}`, `/ui/read/{id}`, `/ui/authors`, `/ui/series`, `/ui/tags`, `/ui/metadata`, `/ui/devices` and `/ui/devices/{id}` all serve the same page: the browser client draws the screen from the path. `/ui/assets/*` are the client, its style and scripts. The sign-in routes (`/ui/login`, `/ui/auth/callback`, `/ui/logout`, `/ui/status`, `/ui/refresh`) are the shared ones, see [Common service runtime](../common-runtime.md).
