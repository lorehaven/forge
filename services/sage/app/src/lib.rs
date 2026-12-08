//! Sage's screens: the chat with its sidebar, and the screen that waits for the models. The app does no I/O: it asks its host
//! for the data and for every change (`live::Request`) and is told what came (`live::Msg`), the pieces of a streaming answer
//! included, so the same screens run in the browser and in tests.

pub mod live;
pub mod mobile;
pub mod screens;

pub use live::{LANGUAGES, Msg, Request, Sage, Setup, sage};
pub use mobile::Mobile;

/// The app's own style on top of the framework's.
pub const STYLE: &str = include_str!("style.css");

/// The phone's frame (the bar, the list of chats, the sign-in) on top of the app's own.
pub const MOBILE_STYLE: &str = concat!(
    include_str!("../../../../libs/forge-appstyle/src/tokens.css"),
    include_str!("mobile.css"),
    include_str!("../../../../libs/forge-signin/src/signin.css")
);
