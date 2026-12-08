# sage-client
Sage's API as the app sees it.

## What it is
`sage-client` turns the app's requests (`sage_app::Request`) into calls to Sage's API and the answers into messages (`Msg`). It sends nothing itself: the browser build sends with `fetch`, the phone with the Gatehouse session's bearer, and the tests with a stand-in, all through one `Transport`.

## Use cases
- Share one set of calls between the browser and the phone.
- Test the calls natively against a stand-in service.

## Documentation
Full documentation: [services/sage](../../../docs/services/sage/index.md)
