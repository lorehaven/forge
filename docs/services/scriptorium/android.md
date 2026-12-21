---
title: Android app
parent: Scriptorium
nav_order: 20
---

The app for a phone or an e-ink reader is drawn by the native renderer, with no `WebView`. It keeps books on the device and works with no network.

## Layout

| Crate | Path | Role |
|---|---|---|
| `scriptorium-reader` | `services/scriptorium/reader` | EPUB to pages. |
| `scriptorium-mobile` | `services/scriptorium/mobile` | The screens. |
| `scriptorium-host` | `services/scriptorium/host` | Session, files on the device, downloads and sync. |
| `scriptorium-surface` | `services/scriptorium/surface` | The program the Android host runs. |
| `android/` | `services/scriptorium/android` | The Gradle project (`dev.lorehaven.scriptorium`). |

## What it does

- Signs in to Gatehouse as `scriptorium-android`.
- Lists the library: on the device, all, by author, by series, with search. Only books that have an EPUB are shown.
- Tapping a book downloads it; tapping it again opens it.
- A page turns by tapping the right side (the left goes back) or with the side buttons; the middle opens the menu (library, text size, mark read).
- Registers itself as a device (an Onyx as `eink`), syncs progress, and fetches what was queued for it on the web.

## Building

```sh
cd services/scriptorium
quench android build-native --release
(cd android && ./gradlew -q assembleDebug)   # android/app/build/outputs/apk/debug/
```

`quench build apk` also builds an APK but puts an unoptimised native library in it, which turns pages slowly.

## Not there yet

- PDF and MOBI cannot be read in the app.
- A book's fonts, colours, tables and footnote links are not followed (bold, italic, size, alignment, indent and spacing are).
- Tags and collections are not browsable.
- Syncing happens while the app is open, not in the background.
- No release key yet: `anvil artifact release scriptorium` needs `services/scriptorium/release.keystore` (alias `release`) and the passwords in `QUENCH_KEYSTORE_PASSWORD` and `QUENCH_KEY_PASSWORD`; Conveyor needs the secret `SCRIPTORIUM_KEYSTORE_B64`.
