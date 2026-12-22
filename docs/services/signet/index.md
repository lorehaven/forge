---
title: Signet (phone app)
parent: Services
nav_order: 30
has_children: false
---

The Android app that approves a sign-in from the phone: the other half of [phone sign-in](../gatehouse/phone-signin.md). The label on the phone is "Signet"; the package is `dev.lorehaven.signet`. It is drawn by the native renderer (no WebView).

## Crates

| Crate | Path | Role |
|---|---|---|
| `signet-core` | `services/signet/core` | The rules: one server per phone, links for another server refused, the number checked (2 digits, empty on deny), the challenge must match the link, the seed never printed, the public key must match the stored one. |
| `signet-app` | `services/signet/app` | The screens: set up, *Add this phone?*, *Someone is signing in*, outcome. English only. |
| `signet-surface` | `services/signet/surface` | The program: storage (`device.json`, private), network on worker threads, the link from the system camera. |
| `android/` | `services/signet/android` | Kotlin: `SignetPlugin` (the Keystore key and the system fingerprint/screen-lock prompt) and the activity with the `forge-phone://` link scheme. |

## The key

A fresh Ed25519 seed per phone, encrypted by an Android Keystore AES-GCM key (alias `signet-seed`) that can only be used right after a fingerprint or screen-lock confirmation, once per use (`setUserAuthenticationRequired`, timeout 0, biometric-strong or device credential; `setInvalidatedByBiometricEnrollment`). Only the encrypted seed is stored. Needs Android 11 (API 30) or later and a screen lock. Adding a fingerprint or removing the lock destroys the key; the phone is added again.

## Using it

Add: in the browser, Account, Phones, give a name and the password; scan the QR code with the camera app (it opens a page of Gatehouse with an **Open Signet** button); the app opens, names the server and asks. Sign in: on the sign-in page choose **Sign in with your phone**; scan the QR code (or, on the phone itself, open the app and the sign-in waiting), type the number shown on the screen, confirm with the fingerprint.

## Authenticator codes

The app is also an authenticator app (time-based one-time codes, RFC 6238), so the same phone covers sign-in by approval and the second factor of services that ask for a code. It works without a phone set up for sign-in.

- **Adding an account.** Gatehouse's *Set up two-factor authentication* page shows a QR code and an **Open in an authenticator app on this device** link; the camera app or that link opens this app (`otpauth://totp/...`), which shows the service and account and asks before adding. Or **Add by hand**: service, account name and the secret key.
- **What is accepted.** Only `totp` links; SHA-1, SHA-256 or SHA-512, 6 to 8 digits, a period of 1 to 300 seconds, a secret of 10 to 64 bytes (spaces, dashes, lower case and `=` forgiven). Counter-based (`hotp`) and anything unusual is refused, not guessed at. At most 50 accounts.
- **How the secrets are kept.** All accounts are one JSON text, sealed by a hardware-backed Android Keystore key that cannot leave the phone. Only the sealed text is on the phone (`vault.sealed`, private to the app). Opening it (**Authenticator codes**) asks for the fingerprint or screen lock; adding or removing an account asks again, to seal the change.
- **Deliberately not lost.** This key is a different one from the sign-in key and does **not** demand a confirmation itself, because Android deletes such keys when fingerprints are added or the screen lock is changed or removed, and that would lock people out of their services. So the accounts survive all of that (tried on the emulator: a changed PIN, then no lock at all). The price: the fingerprint prompt is enforced by the app, not by the key, so someone who can run code inside the app's own process (a rooted or compromised phone) could open the accounts without it. Other authenticator apps keep their secrets with the same or less protection. A phone with no screen lock cannot ask at all.
- **While the codes are shown.** The window is marked secure (no screenshots, screen recording or recent-apps preview). The codes lock again when you press **Lock** or Back, or after two minutes without touching them. A removal needs a second tap.
- **What can still be lost.** The accounts are lost with the app's data (uninstalling, "clear data") or the phone. There is no backup or export; the screen says to keep each service's recovery codes. (The *sign-in* key is different and is lost when fingerprints or the screen lock change: the phone is then added to the account again.)
- **Not done:** Google's `otpauth-migration://` export links (left out on purpose), `hotp`, reading a QR code inside the app (the camera app opens the link), a backup.

## Languages

The app speaks en-US, pl-PL, de-DE, fr-FR and es-ES, chosen from the phone's language (the Android host passes it as `QUENCH_LANGUAGE`; English for any other). The words are in `app/i18n/*.ftl`; the host says what happened with a key (`Say`), and the screens put it in words. The fingerprint prompt's title and subtitle are translated on the Rust side and sent to `SignetPlugin.kt`. A test checks that all five languages have every message.

## Build

`quench android build-native --abi <abi>` then `quench build apk --abi <abi>` in `services/signet`. A release needs `release.keystore` (not created yet) and the CI secret `SIGNET_KEYSTORE_B64`, as Klaxon does.

## Tested

Rust tests for the three crates and a Gatehouse test that runs `signet-core` against the real handlers. On an emulator against a stand-in server that checks the signatures: link opens the app, adding, the Keystore prompt, approving, a link for another server refused. Then against a real Gatehouse (foreman's Postgres and Redis, the real migrations and rate limits): the phone was enrolled by a real enrolment link, Forklift's "Sign in with your phone" showed its number, "Open the phone app" opened the ask screen, and the approval signed Forklift in as the right user; the browser page (headless Chromium) signed in by cookie and its MFA page offered the otpauth link.

Two scripts repeat the server side of that against a running Gatehouse (they use `curl`, so nothing is bundled):

```sh
cargo run -p signet-surface --example live -- https://localhost:5443 <user> <password> [--limits]
cargo run -p signet-surface --example mfa  -- https://localhost:5443 <user> <password>
```

`live` covers enrolment, the number check, replay, wrong keys and the removed phone; `--limits` also provokes the rate limit (it uses up the per-address allowance for ten minutes). `mfa` makes a throw-away user, turns on MFA with codes from the phone app's own code, signs in with one and deletes the user. Use a local test Gatehouse (`foreman start gatehouse`), not the real one.

**Not tried:** a real fingerprint, a real phone, a real camera scan.
