# sage-host
Sage on a device, without the screen.

## What it is
`sage-host` signs in to Gatehouse, keeps the session's refresh token (sealed, readable by the user only), makes the app's requests as calls to the service with the bearer, and reads the answer of a turn from its server-sent events as it is written. Each request runs on a thread of its own and reports through the function the program gave it.

## Use cases
- Run Sage's screens in a program on a phone (`sage-surface`).
- Test the stream reader against any chunking of the bytes.

## Documentation
Full documentation: [services/sage](../../../docs/services/sage/index.md)
