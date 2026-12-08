//! The interface: sign-in, the backup's dashboard and the settings. The app does no I/O: it asks its host for things
//! (`live::Request`) and is told what happened (`live::Msg`), so the same screens run on every host and in tests.

pub mod icons;
pub mod live;
pub mod screens;
pub mod toast;

/// The app's own style on top of the framework's.
pub const STYLE: &str = concat!(
    include_str!("../../../../libs/forge-appstyle/src/tokens.css"),
    include_str!("../../../../libs/forge-appstyle/src/rules.css"),
    include_str!("../../../../libs/forge-signin/src/signin.css"),
    include_str!("style.css")
);
