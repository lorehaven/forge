# scriptorium-core
What Scriptorium's API says, how the books folder is read, and what a device does offline.

## What it is
`scriptorium-core` has the model (books, facets, progress, devices, the sync) and the rules: how the relative paths of the library tree become books (`library`), what an EPUB's package file says (`opf`), reading positions and percentages (`reader`), which formats a kind of device takes (`device`) and the ledger a device keeps while it has no network (`offline`). It does no I/O and builds for the browser, so the service, the client and the device apps share it and its tests run natively and fast.

## Use cases
- Share one model between the service and the clients.
- Read author, series, number, title, year and formats out of a path.
- Read a chapter list and a book's series out of an EPUB.
- Keep a device's changes, dated, until the next sync (`offline::Shelf`).
