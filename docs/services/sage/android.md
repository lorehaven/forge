---
title: Android app
parent: Sage
nav_order: 20
---

Sage's phone app is the same screens as the browser's (`sage-app`) drawn by the native renderer, with no `WebView`. The Rust program does everything; the Kotlin host (`services/sage/android`) only shows its frames and passes touches, keys and text.

## Layout

| Crate | Path | Role |
|---|---|---|
| `sage-client` | `services/sage/client` | The app's `Request`s as API calls and the answers as `Msg`s over a `Transport`. The browser, the phone and the tests each bring their own. |
| `sage-host` | `services/sage/host` | The session (`gatehouse-client`), the token store, the bearer `Transport`, the SSE reader. |
| `sage-surface` | `services/sage/surface` | The Android program (`sage_surface`), the Back button, the stylesheets. |
| `android/` | `services/sage/android` | The Gradle project (`dev.lorehaven.sage`, launcher `SurfaceActivity`). |

## How it differs from the browser

* **Frame.** `Setup.mobile` (`sage_app::Mobile`) replaces the side panel and top bar, which need the page's script, with a bar (chats, title, new chat), the chat list as a pane of its own, and a sign-in form. Only one of the list and the chat shows; choosing a chat (the address changing, in a `MemoryHistory`) hides the list.
* **Sign-in.** There is no login page. The program asks for the server, user name and password, signs in to Gatehouse as `sage-android` and keeps the refresh token in the app's files. Every request of the app before the session exists is dropped.
* **Streaming.** `GET /api/v1/turns/{id}/stream` is read with the async client (`send_streaming`) on a thread with its own runtime; `sse::Frames` splits the bytes into events at any chunk boundary. The service runs a turn only while this connection is open, so a connection lost mid-answer ends the turn (see the open items).
* **Back.** The Back button arrives as Escape: it closes the dialog, then the canvas, then shows the chats, and then the host leaves.
* **What the renderer lacks.** `<details>`, `white-space`, list markers and `<select>` do nothing there, so menus are signal-driven (`screens::menu`), code is drawn line by line with its indentation as padding, list markers are text, and the language is a row of buttons. The export menu (download, print) is left out.

## Building

```sh
cd services/sage
quench android build-native     # arm64-v8a and x86_64
quench build apk                # dist/sage-<version>-<code>.apk (debug)
anvil artifact release sage     # signed; needs services/sage/release.keystore
```

The release key is made with `quench android keystore` and, for Conveyor, stored as the secret `SAGE_KEYSTORE_B64` (see `scripts/ci-restore-keystores.sh`).

## Also built

* **Foreground service.** `AnswerService` (type `dataSync`, ongoing notification "Sage is answering") is started through the `answer` plugin when a turn starts and stopped when it ends, so an answer finishes while the app is in the background. Emulator-checked: the service is foreground mid-answer and the full answer is there on return.
* **Attachments.** `+` asks the `files` plugin to pick a file; the host uploads it as multipart to `/api/v1/files/staged` and the chip shows when it is ready. Emulator-checked against the stand-in (the file arrived with its name). The camera is not wired: pick a photo from the picker.
* **Copy.** The code *Share* button opens the share sheet with the code (which has *Copy*); there is no programmatic clipboard in the native renderer.
* **Share** of a chat is the bar's button, opening the link dialog (with nothing said yet it shows a notice instead). The dialog shows the link as plain text and a *Share* button that opens the system share sheet with the full address (`Request::ShareLink`, made whole by the host).

* **Pages and drawings (no WebView).** A drawing (SVG, or a Mermaid diagram made into SVG) is a picture with its bytes in a `data:` address, given the proportions of its `viewBox` at 340 px wide. A page is parsed (`quench-html`) and rebuilt as views: its `<style>` rules are applied to the elements they match, in source order and without the cascade's weighing of selectors (at-rules such as `@media` are left out), then the elements' own `style`. Scripts do not run, links are not followed, only `data:` pictures show, list items get a "•". Emulator-checked with a page (background, heading colour, bordered card, bold) and a drawing. The canvas takes the whole pane on the phone (the chat is back when it is closed or after *Use in chat*); its Copy button opens the share sheet.
* **Camera.** *Take a photo* asks the system camera app (`camera` plugin, a MediaStore entry as the output, no camera permission) and uploads the photo like a picked file. Emulator-checked (a 72 KB JPEG arrived and showed as ready).

## Open items

* A page that needs its scripts (an app, a chart) shows only its markup; the browser has the real preview.
* Run on a real phone (motorola edge 60 pro) against the real service on 2026-12-08: sign-in, chat, pickers, background answer, attaching a text file (the answer quoted it) and the camera (the photo uploaded; the service refused it because `SAGE_IMAGES_ENABLED=false`, so the camera icon is now shown only when the service's accepted types include `.jpg`).
* The service needs a Sage release for the `/api/v1/search` and `/api/v1/settings` auth fix (Bearer clients got 401 there).
* Phone UI after that test (emulator-checked, not yet on the phone): an error from a refused upload is a styled notice with a close button; menus (chat row ⋮, pickers, language) close when touching anywhere else (`sg-scrim`) and sit just under their button; the language is an icon with a list; dialogs (share, rename, delete…) are placed with explicit offsets because the native renderer ignores `inset`, `dvh` and flex-centering of a fixed overlay; a long chat title is cut with an ellipsis in the bar.
* Scrolling: each frame is rendered whole on the CPU and sent whole to the Kotlin host (emulator, 1080x2400: about 10 ms render + 9 ms send per frame). Smoother scrolling needs a change in `quench-android-surface` (send only what changed, or share memory), not in Sage.
* Fixes made after that test, not yet on the phone (a release needs the key passwords): the chat-row ⋮ buttons are flat, not grey boxes; the keyboard is closed when the app is left, so it does not reopen by itself.
* The first release: `release.keystore` is in place (the same as klaxon's, as everywhere here; alias `release`). Set the CI secret `SAGE_KEYSTORE_B64`, then `anvil artifact release sage`.
