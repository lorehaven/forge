# forge-appstyle
The one look of forge's phone apps.

## What it is
`forge-appstyle` is a stylesheet: forge's design tokens (`--fa-*`, dark, and light under `prefers-color-scheme: light`, each falling back from the page's `--fui-*`), and the rules every app shares: the top bar, the bottom bar, buttons, fields, lists, chips, dialogs, the toast and the loader. Daybook, Forklift, Hoist, Klaxon and Songbook use all of it; Sage uses its tokens. Not published to a registry.

## Use cases
- Start an app's stylesheet with it, then add only what is the app's own, in the same tokens.
- Borrow the colours only (`tokens.css`) for an app that keeps its own rules.

## Documentation
Full documentation: [libs/forge-appstyle](../../docs/libs/forge-appstyle/index.md)
