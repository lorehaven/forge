# forge-appdir
The data directory of a forge app on a device.

## What it is
`forge-appdir` finds the directory the platform gives an app (`$XDG_DATA_HOME/<app>`, else `$HOME/.local/share/<app>`; on Android the host sets `HOME` to the app's files directory) and reads and writes whole files in it: written to a temporary name, synced, renamed into place, optionally readable by the user only. Each app's `Store` (session, settings, cache) is built on it. Not published to a registry.

## Use cases
- Keep an app's session token and settings without repeating the file handling in every app.
