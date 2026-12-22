//! The screens of the app on a phone or an e-ink reader, and what passes between them and the program.

mod screens;

use scriptorium_core::Book;
use scriptorium_core::offline::{Change, Shelf};

pub use screens::{Scriptorium, Setup, scriptorium};

/// The app's stylesheet.
pub const STYLE: &str = include_str!("style.css");

/// What the app asks its host for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    SignIn {
        server: String,
        username: String,
        password: String,
        code: String,
    },
    /// Sign in with the Signet app instead of a password (`server` as typed).
    PhoneSignIn {
        server: String,
    },
    /// The person gave up waiting for the phone.
    PhoneCancel,
    /// Open a link in the app that handles it (the phone app's, on a phone that has it).
    OpenLink(String),
    SignOut,
    /// Ask the service for the library and sync; what is on the device is shown meanwhile.
    Refresh,
    /// Fetch a book's EPUB onto the device.
    Download(String),
    /// Take a book off the device.
    Delete(String),
    /// What the person did with a book on the device.
    Read {
        book: String,
        change: Change,
    },
    /// Send what was read, when a book is closed.
    Sync,
    /// Fetch the cover of a book that is shown.
    Cover(String),
    /// The reader's text size.
    Size(u32),
}

/// What the app is told.
#[derive(Debug, Clone)]
pub enum Msg {
    SignedIn,
    SignInFailed(String),
    /// A phone sign-in is waiting: the two digits the person types on the phone, and the link the phone app opens on.
    PhoneNumber {
        number: String,
        link: String,
    },
    /// Gatehouse no longer takes the session. Nothing else signs a person out.
    SignedOut,
    Library(Vec<Book>),
    Shelf(Shelf),
    /// A book is being fetched.
    Fetching(String),
    /// Fetching it ended (the shelf says whether it arrived).
    Fetched(String),
    /// Whether the service is being talked to.
    Busy(bool),
    /// Something to say at the top of the screen; empty takes it away.
    Notice(String),
    /// A cover arrived.
    Cover(String),
    /// The screen's size in CSS pixels, less the system's bars, and how far in from each edge to stay
    /// (top, right, bottom, left).
    Screen {
        width: f32,
        height: f32,
        insets: [f32; 4],
    },
}
