---
title: forge-appdir
parent: Libraries
permalink: /libs/forge-appdir/
---

`forge-appdir` (library `forge_appdir`, not published) is the data directory of a forge app on a device, with the whole-file reads and writes every app's `Store` builds on. No dependencies.

* `AppDir::standard(app)`: `$XDG_DATA_HOME/<app>`, else `$HOME/.local/share/<app>`, else the temporary directory. On Android the host sets `HOME` to the app's files directory.
* `AppDir::new(dir)`, `path()`, `file(name)`.
* `write(name, text, private)`: written to `<name>.tmp`, synced, renamed into place; `private` makes it `0600` on Unix. A failure leaves the old file.
* `read(name)`, `remove(name)`.

Used by the `Store` of Sage (`sage-host`), Daybook (`daybook-net`) and Forklift (`forklift-net`), which add their own files (session token, outbox, cache, manifest, run lock) on top.
