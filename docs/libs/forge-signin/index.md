---
title: forge-signin
parent: Libraries
permalink: /libs/forge-signin/
---

`forge-signin` (library `forge_signin`, not published) is the sign-in form every forge app with its own sign-in shows: Sage, Daybook, Forklift, Hoist and Songbook. It builds for the browser, the native renderer and the tests. (The browser services sign in through Gatehouse's own page.)

## API

* `form(options, busy, error, submit) -> View`
  * `SignIn { app, server, ask_server }`: the title is `Sign in to <app>`; `server` is offered until another is typed; with `ask_server: false` (a page on its own server) the field is not shown and the server handed over is empty.
  * `busy: Signal<bool>`: the form sets it when it hands the credentials over and ignores a second press while it is set; the app clears it when the answer comes. The button's `aria-busy` follows it.
  * `error: Signal<String>`: why the last try failed (shown under the fields, `#login-error`).
  * `submit: Rc<dyn Fn(Credentials)>`: gets `Credentials { server, username, password }`. The server has no spaces or trailing slash, the user name is trimmed, the password is exactly as typed. The password is not kept here.
* Checks before it hands anything over: the server starts with `http://` or `https://` (the check ignores spaces around it), the user name and the password are not empty.
* `form_with_phone(options, busy, error, submit, Some(Phone { text, number, link, open, start, cancel }))`: the same form with a second button, **Sign in with your phone** (`#sign-in-phone`). It checks the server like the password button, sets `busy` and calls `start(server)`; while `number` (a signal the app fills when Gatehouse has given a number) is not empty it shows the number to type on the phone (`#phone-waiting`, `#phone-number`) and a **Cancel** (`#phone-cancel`, calls `cancel`). The app clears `busy`, `number` and `link` when the sign-in ends. `link` (a signal) is where the phone app can be reached; when `open` is `Some(callback)` (Android only) and `link` is not empty, an **Open the phone app** button (`#phone-open`) calls it, and the app opens the link (quench: `Bridge::open_link`, or `share.link` through the bridge). `text` is a `PhoneText` (button, waiting, cancel, open) in the five languages: `PhoneText::for_language("pl-PL")`, English for any other; `forge_signin::system_language()` reads `QUENCH_LANGUAGE` (set by the Android host) then `LANG`. `form` is `form_with_phone` with `None`.
* The password field has an eye (`#show-password`) that shows and hides what is typed.
* `STYLE` / `src/signin.css`: the card, in the tokens of [forge-appstyle](../forge-appstyle/index.md) (`--fa-*`), which an app adds before it: dark and light by the system's scheme. Ids kept for tests: `login`, `login-form`, `login-error`, `sign-in`, `show-password`.

## In the apps

| App | Where | Notes |
|---|---|---|
| Sage | `sage-app` `mobile::sign_in` | the server is remembered as the origin |
| Daybook | `daybook-app` `login_form` | `ask_server` is false in the browser |
| Forklift, Hoist | `login_form` in their `live.rs` | no bar above the form |
| Songbook | `songbook-surface` `signin::form` | the form on the whole screen |
