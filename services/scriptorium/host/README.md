# scriptorium-host

## What it is
The program side of the app: the Gatehouse session, the offline copy of the library, downloads, device registration and sync. Only Gatehouse refusing the session signs the person out; no network never does.

## Use cases
- `Host::new(store, device, deliver)`, then `Host::request` with what the screens ask.
