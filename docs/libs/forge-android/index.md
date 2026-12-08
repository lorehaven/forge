---
title: forge-android
parent: Libraries
permalink: /libs/forge-android/
---

`forge-android` is a Gradle library (Kotlin, no Rust) with what forge's Android apps share beyond Quench's own `quench-shell` module. It lives in `libs/forge-android` and each app includes it from its `android/settings.gradle.kts`.

## How the Android apps are layered

| Layer | Where | Owner |
|---|---|---|
| `quench-shell` (`Bridge`, `Plugin`, `SurfaceHost`, `QuenchSurfaceView`, `QuenchSurfaceActivity`) | `services/<app>/android/quench-shell`, written by `quench android init`, refreshed by `quench plugin update` | Quench; do not edit |
| `forge-android` (`SessionKey`, `SignedOutNotice`, `ForgeSurfaceActivity`) | `libs/forge-android` | forge |
| The app's `SurfaceActivity` and plugins | `services/<app>/android/app` | the app |

## Contents

* `SessionKey.hex(context)`: a random 32-byte data key kept in `files/session_key`, wrapped by a non-exportable Android Keystore key. The activity hands it to the Rust program as `FORGE_SESSION_KEY` so the Gatehouse session file is sealed.
* `SignedOutNotice.show(context)` / `clear(context)`: the "you are signed out" notification, said once until the app is opened. The text under the title comes from the app's manifest: `<meta-data android:name="dev.lorehaven.forge.signed_out_text" android:value="..."/>`.
* `ForgeSurfaceActivity`: `QuenchSurfaceActivity` plus the session key in the program's environment, the notice taken back in `onResume`, and `askToNotifyOnce()` for the Android 13 notification permission (request code 4101, answered here, not by the bridge).

An app's activity is then a few lines:

```kotlin
class SurfaceActivity : ForgeSurfaceActivity() {
    override fun offered() = plugins(this)
}
```

Hooks to override: `beforeStart()`, `configure(environment)` (the program's own variables), `goBack()`, and the lifecycle methods (call `super`).

Used by Daybook, Forklift, Hoist, Songbook and Sage. Klaxon has no Gatehouse session and extends `QuenchSurfaceActivity` directly.
