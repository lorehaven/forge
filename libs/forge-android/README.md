# forge-android
What forge's Android apps share beyond Quench's shell.

## What it is
`forge-android` is a Gradle library (not a Rust crate): `SessionKey` (the Keystore-wrapped key the program seals its Gatehouse session with), `SignedOutNotice` ("you are signed out", worded by the app's manifest `<meta-data android:name="dev.lorehaven.forge.signed_out_text">`) and `ForgeSurfaceActivity`, the base activity of the apps that sign in to Gatehouse. It builds on `quench-shell`, which `quench android init` writes into each app.

## Use cases
- In an app's `android/settings.gradle.kts`: `include(":forge-android")` and `project(":forge-android").projectDir = file("../../../libs/forge-android")`; in `app/build.gradle.kts`: `implementation(project(":forge-android"))`.
