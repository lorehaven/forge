---
title: forge-appstyle
parent: Libraries
permalink: /libs/forge-appstyle/
---

`forge-appstyle` (library `forge_appstyle`, not published) is the look the phone apps share. It is [forge-shell](../forge-shell/index.md)'s design (Untitled UI) for the native renderer and the browser alike.

## Files

* `src/tokens.css`: the colours, `--fa-*` (`bg`, `surface`, `surface-2`, `hover`, `border`, `strong`, `text`, `text-2`, `text-3`, `off`, `brand`, `brand-hover`, `brand-400`, `brand-500`, `brand-soft`, `brand-text`, `error*`, `gray-soft`, `scrim`, shadows). Each is the page's `--fui-*` with the dark value as its fallback, and the light one under `prefers-color-scheme: light`.
* `src/rules.css`: the shared rules: body, top bar (`.q-appbar`, `.q-iconbtn`), bottom bar (`.q-bottomnav`), buttons (`button`, `.fa-primary`, `.fa-primary-small`, `.fa-danger`, `.fa-link`), notes (`.fa-note`, `.fa-error`, `.fa-empty`), fields (`.q-textfield`, `.fa-search*`), lists (`.fa-list`, `.fa-row*`, `.fa-setting*`, `.fa-fact*`), chips (`.fa-chips`, `.q-chip`), the floating button (`.q-fab`), dialogs and sheets, the toast (`.fa-toast`, `.fa-toast-problem`), the loader (`.fa-loader`) and the offline banner (`.fa-offline`).
* `STYLE` is both; `TOKENS` is the first only.

## In an app

An app's `STYLE` is `concat!(tokens.css, rules.css, forge-signin's signin.css, style.css)`: its own `style.css` comes last and holds only what is the app's, written in the tokens (`var(--fa-text-3)`, never `#a3a3a3`). Sage, which keeps its own frame, adds `tokens.css` only. Songbook's player names the tokens `--pl-*` as aliases of these.

## Kept by tests

* every `var(--fa-x)` a rule uses is defined;
* no rule writes a colour of its own (white on a brand fill apart);
* nothing is drawn that is dear on a phone: a shadow only on the floating button, no border all round or clip on the list card.
