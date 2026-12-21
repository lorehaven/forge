//! An EPUB opened on a device: its chapters as blocks of text and pictures ([`epub`]), cut into pages that fit a
//! screen ([`pages`]).

pub mod epub;
pub mod pages;

pub use epub::{Block, Epub, Kind, Run};
pub use pages::{Item, Line, Page, Screen, Span, page_at, paginate, position};
