# forge-signin
The sign-in form of forge's apps.

## What it is
`forge-signin` is the one sign-in screen of Sage, Daybook, Forklift, Hoist and Songbook: a title (`Sign in to <app>`), a card with the server (where the app asks for it), the user name and the password with an eye to show it, the reason the last try failed, and the button. It does no I/O: the app gives it a `busy` and an `error` signal and a function that gets the cleaned `Credentials`. Not published to a registry.

## Use cases
- Give every app the same sign-in instead of a copy each.
- Add its stylesheet to an app's own: `concat!(include_str!("style.css"), include_str!("<path>/libs/forge-signin/src/signin.css"))`; it is drawn in the tokens of [forge-appstyle](../../docs/libs/forge-appstyle/index.md), which the app adds before it.

## Documentation
Full documentation: [libs/forge-signin](../../docs/libs/forge-signin/index.md)
