---
title: Reading
parent: Scriptorium
grand_parent: Services
nav_order: 3
---

The browser client reads EPUBs itself: **Read** (or **Continue reading**) on a book opens `/ui/read/{id}`. A PDF opens in the browser's own viewer from `/api/v1/books/{id}/file/pdf?inline=1`; MOBI and AZW3 are downloaded.

## How a chapter is shown

An EPUB is a zip of web pages. The service opens it, lists the chapters in reading order (the spine of its package file) and serves each file of it from `/api/v1/books/{id}/epub/{path}`, so the images and styles a chapter names by relative path resolve on their own. The screen shows one chapter at a time in a frame, with a chapter menu.

What a book holds is not trusted:

* Every file goes out with a `Content-Security-Policy` that lets **only the position tracker** run (`script-src` is the one script) and loads nothing from another site; scripts inside a book never run.
* `.js`, `.mjs`, `.php` and `.swf` files are not served at all, and neither is a path that climbs out of the book.
* A file over 64 MB is not served.

## Progress

The tracker (`/ui/assets/reader.js`) is added to each chapter. It saves the place **a moment after scrolling stops**, and when the page is hidden or closed: `PUT /api/v1/books/{id}/progress` with `percent` and a `locator` `c:<chapter>:<0..1>` (the chapter and how far down it). The percentage weights every chapter by its size. Reaching the end of the last chapter marks the book **read**. `GET /api/v1/books/{id}/epub` returns the chapter and position to open: the one the caller was at, from any device or from the web.

The tracker also adds Previous and Next links at the end of a chapter. If the connection is lost while reading, the next scroll saves again; a position lost by closing the page offline is not queued (the device apps keep their own ledger, see [Devices](devices.md)).
