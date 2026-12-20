---
title: The library
parent: Scriptorium
grand_parent: Services
nav_order: 2
---

Scriptorium turns a folder into books. The folder is `BOOKS_DIR` and is only read. The scan runs at start, every `SCAN_INTERVAL_SECS` (900 by default; 0 means only at start) and on `POST /api/v1/scan`.

## Paths

The first folder under `BOOKS_DIR` is the **collection** (`ebooks`, `psychology`, ...). How deep a file sits under it tells which of three shapes the collection has:

| Shape | Example | Read as |
|---|---|---|
| `collection/file` | `psychology/Aronson E. - The Social Animal.pdf` | a flat shelf: the file name is "Surname I. - Title". |
| `collection/Author/Book/file` | `ebooks/Hosseini, Khaled/The Kite Runner (2009)/…` | one book; `(2009)` at the end of the folder is the year. |
| `collection/Author/Series/NN - Title (Year)/file` | `ebooks/Mahanenko, Vasily/Solo/01 - Solo (2025)/…` | a numbered book in a series. |

Files of one book share a name and differ in their extension: `epub`, `mobi`, `azw3` and `pdf` of one title are **one book with several formats**. Anything else in the folder is ignored, except a cover image beside a book, which is its cover, and an `.opf` file, whose path is kept with the book (its contents are not read yet; the EPUB's own package file is).

Names are read as people: `Cheek, Jason`, `J.R.R. Tolkien` and `Aronson E.` all become an author with a display name and a sort name ("Surname, Given"). A file named `Title - Author` (how LazyLibrarian writes them) gives the title and the author. Co-authors written `A & B` in a file name become several authors of the book. A book is listed under its main author, then by series and number.

## What an EPUB says

An EPUB's own package file is read as well, and laid over what the path says: the series (`calibre:series`, or an EPUB 3 collection) where the path did not name one, and the title where the folder only repeats the series name. The book's size is remembered, so an EPUB is opened again only when the file changed. What it said is applied at every scan, so a rescan does not undo it.

## Names and ISBNs

An author's name is kept in parts as well: `Mahanenko, Vasily` and `Vasily Mahanenko` give the given name `Vasily` and the surname `Mahanenko`; a name of one word is a surname only, and trailing initials (`Tolkien J. R. R.`) are the given name. The authors are listed by surname and shown as "Surname, Given names". The split is a guess from what the folders say: a name that was guessed wrong (a double surname, a particle) is put right by hand on the Authors page (**Edit names**), and a rescan does not undo it. Particles (`van`, `de`) are not split off: they stay in the surname the way the folder wrote it. The ISBN an EPUB names (`dc:identifier`, as `urn:isbn:...`, `ISBN ...` or plain) is kept when its check digit is right; it is what the [metadata sync](metadata.md) asks a cover by.

## Covers

A cover image beside the book wins. Otherwise the cover of the EPUB is taken out and kept in `COVERS_DIR` (the books folder is never written to). A book with neither gets one from the [metadata sync](metadata.md) when it can: from a catalogue, or failing that the first page of its PDF. Without a persistent `COVERS_DIR` the covers are taken out again after every restart.

## Rescans

A book is identified by its folder and file name (`books.key`), so a rescan finds the same row and everyone's progress stays with it. A book whose files are gone is marked **missing** (hidden from lists, progress kept) and comes back when the files do. A book whose details were edited by hand is **locked**: a rescan leaves its fields alone.
