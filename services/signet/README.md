# Signet
The Android app that approves a sign-in from the phone (shown on the phone as "Signet").

## What it is
Phone sign-in for forge's services, as an addition to the password: scan the QR code on the sign-in page, type the number the screen shows, confirm with the fingerprint or screen lock. The phone's key never leaves the phone and can only be used after that confirmation.

## Use cases
- Sign in to any forge web service on a computer without typing a long password.
- Sign in to the forge apps (Sage, Daybook, Forklift, Hoist, Songbook, Scriptorium) on the same phone.
- Refuse a sign-in you did not start.
- Be the authenticator app (time-based one-time codes) for Gatehouse's two-factor sign-in and other services; the accounts are sealed by the fingerprint or screen lock.

## Layout
```text
core/      the rules (one server per phone, what a link may say, the number, the key; `otp`: the authenticator accounts and codes) - no I/O
app/       the screens
surface/   the Android program: storage, network, the link from the camera
android/   the Gradle project: the Keystore key, the system fingerprint prompt, the link scheme
```

## Documentation
Full documentation: [services/signet](../../docs/services/signet/index.md)
