//! The one look of forge's phone apps.
//!
//! An app's own stylesheet comes after this one and adds only what is its own, in the same tokens (`--fa-*`). The apps put
//! it in front of theirs with `concat!(include_str!(".../libs/forge-appstyle/src/tokens.css"), include_str!(".../rules.css"), ...)`,
//! since `concat!` takes literals, not constants. `tokens.css` alone gives the colours to an app that keeps its own rules.

/// The stylesheet: tokens (dark, and light under `prefers-color-scheme: light`), base, bar, bottom bar, buttons, fields,
/// lists, chips, dialogs, toast and loader.
pub const STYLE: &str = concat!(include_str!("tokens.css"), include_str!("rules.css"));

/// Only the tokens (`--fa-*`, dark and light): for an app that has a look of its own and borrows the colours.
pub const TOKENS: &str = include_str!("tokens.css");
