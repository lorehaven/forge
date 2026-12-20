---
title: Client
parent: Scriptorium
grand_parent: Services
nav_order: 8
---

The browser client is a `quench-ui` program compiled to WebAssembly (`scriptorium-web`): the service serves it at `/ui/assets/app.wasm` and the client calls the API with `fetch` and the session cookie. The screens are in `scriptorium-app`, a function of the state; the app does no I/O: it asks its host for data and for every change (`Request`) and is told what came (`Msg`), so the same screens run in the browser and in tests. For the layout of such a client see [Browser client](../../guides/browser-client.md).

## The library chosen

A select box at the top of the side panel holds **All libraries** and one entry per collection (a top-level folder of the books folder, with its book count). What is chosen is the context of the app: the library screen, the authors, the series and the tags show only what is in it (the books and the lists are asked with `?collection=`), and so do the counts. It replaces the old tab of collections. The choice is kept by the host: the browser keeps it in its storage under `library`, so it holds after a reload and a restart; a library that is gone from the folder is dropped from the choice. A link such as `/ui/books?collection=x` still works and wins over the choice for that page.

## Screens

| Route | Screen |
|---|---|
| `/ui/home`, `/ui/books` | The books of the library chosen: a grid of covers with search, status chips (all, reading, unread, read) and pages. The address holds the query (`?author=&series=&collection=&tag=&status=&q=&page=`). |
| `/ui/books/{id}` | One book: facts, the caller's state with the buttons that change it, downloads, **Choose a cover** (a picture from the device) and **Remove this cover** (for one found online or chosen), **Read** and **Open PDF**, and the devices to send it to. |
| `/ui/read/{id}` | The EPUB reading view ([Reading](reader.md)). |
| `/ui/authors` | Author cards (photo, or the initials where there is none; the name as "Surname, Given names"; the book count) by surname, with a filter that narrows them as you type. A card links to the author's books. **Edit names** turns the cards into forms (surname, given names) that save one author at a time. |
| `/ui/series` | Series cards: up to three covers laid over each other, the name, the author (linking to their books) and the book count, with a filter on the name or the author. |
| `/ui/tags` | The tags with counts; each links to its books. |
| `/ui/metadata` | Runs the [metadata sync](metadata.md) and shows its log while it runs. |
| `/ui/devices`, `/ui/devices/{id}` | The device manager ([Devices](devices.md)). |

## Requests

`Startup`, `Books(query)`, `Book(id)`, `Reader(id)`, `Facets(kind, library)`, `Library(name)` (kept by the host, never sent), `SetCover{book, bytes}`, `RemoveCover(id)`, `RenameAuthor{id, given, surname}`, `Job{from}`, `StartJob`, `Progress{book, body}`, `Devices`, `Device(id)`, `BookDevices(id)`, `AddDevice`, `RemoveDevice`, `Queue{device, book}`, `Unqueue{device, book}` and `Language`. The web module maps each to the routes of the [API](api.md); after a change it asks again for what the change touched, so the screen shows the service's state, not a guess.

## Translations

`service/i18n/en-US.ftl` and `pl-PL.ftl` hold every text of the client (keys `ui_*`); the app compiles them in. A key missing from a language falls back to `en-US`. The language is chosen in the top bar and kept by the browser.
