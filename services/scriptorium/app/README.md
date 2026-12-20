# scriptorium-app
Scriptorium's screens.

## What it is
`scriptorium-app` draws the library, author and series cards (with a filter), the lists of collections and tags, the metadata sync page, one book, the EPUB reading view, and the device manager. It does no I/O: it asks its host for data (`Request`) and is told what came (`Msg`), so the same screens run in the browser and in tests. Texts are in `service/i18n` (en-US, pl-PL).

## Use cases
- Browse the library and open a book.
- Read an EPUB, mark a book read or unread, download it.
- Register devices, send a book to one and see what each holds and how far it is read.
