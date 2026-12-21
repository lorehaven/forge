# scriptorium-mobile

## What it is
The screens of the app on a phone or an e-ink reader: sign-in, the library (on the device, all, authors, series, search) and the page reader. No I/O: `Request` goes to the host, `Msg` comes back.

## Use cases
- `scriptorium(requests, setup)` gives the view, the message sink and the key handler.
