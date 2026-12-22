//! The phone's screens for phone sign-in: what is set up, a request to add this phone, and a sign-in to approve or refuse.
//! The app does no I/O: it asks its host for things (`live::Request`) and is told what happened (`live::Msg`), so the same
//! screens run on every host and in tests. Reading links, the key and the network are the host's, with `signet-core`.

pub mod codes;
pub mod i18n;
pub mod live;

/// The app's own style on top of the framework's.
pub const STYLE: &str = concat!(
    include_str!("../../../../libs/forge-appstyle/src/tokens.css"),
    include_str!("../../../../libs/forge-appstyle/src/rules.css"),
    include_str!("style.css")
);
