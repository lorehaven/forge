---
title: Client
parent: Scriptorium
grand_parent: Services
nav_order: 8
---

The browser client is a `quench-ui` program compiled to WebAssembly (`scriptorium-web`): the service serves it at `/ui/assets/app.wasm` and the client calls the API with `fetch` and the session cookie. The screens are in `scriptorium-app`, a function of the state; the app does no I/O: it asks its host for data and for every change (`Request`) and is told what came (`Msg`), so the same screens run in the browser and in tests. For the layout of such a client see [Browser client](../../guides/browser-client.md).

## Screens

| Route | Screen |
|---|---|
| `/ui/home`, `/ui/books` | The library: a grid of covers with search, status chips (all, reading, unread, read) and pages. The address holds the query (`?author=&series=&collection=&tag=&status=&q=&page=`). |
| `/ui/books/{id}` | One book: facts, the caller's state with the buttons that change it, downloads, **Read** and **Open PDF**, and the devices to send it to. |
| `/ui/read/{id}` | The EPUB reading view ([Reading](reader.md)). |
| `/ui/authors`, `/series`, `/collections`, `/tags` | Lists of names with counts; each links to its books. |
| `/ui/devices`, `/ui/devices/{id}` | The device manager ([Devices](devices.md)). |

## Requests

`Startup`, `Books(query)`, `Book(id)`, `Reader(id)`, `Facets(kind)`, `Progress{book, body}`, `Devices`, `Device(id)`, `BookDevices(id)`, `AddDevice`, `RemoveDevice`, `Queue{device, book}`, `Unqueue{device, book}` and `Language`. The web module maps each to the routes of the [API](api.md); after a change it asks again for what the change touched, so the screen shows the service's state, not a guess.

## Translations

`service/i18n/en-US.ftl` and `pl-PL.ftl` hold every text of the client (keys `ui_*`); the app compiles them in. A key missing from a language falls back to `en-US`. The language is chosen in the top bar and kept by the browser.
