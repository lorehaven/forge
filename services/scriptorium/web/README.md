# scriptorium-web
Scriptorium in the browser.

## What it is
`scriptorium-web` runs the screens of `scriptorium-app` over `fetch`, with the session cookie the service's sign-in set, and maps each `Request` to a route of the API. The service serves its module.

## Use cases
- Build the wasm module the page loads (`foreman run web`).
- Test the app's requests against a stand-in service.
