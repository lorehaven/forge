//! An EPUB opened on a device: its chapters as blocks of text and pictures ([`epub`]), cut into pages that fit a
//! screen ([`pages`]).

pub mod epub;
pub mod pages;

pub use epub::{Align, Block, Epub, Kind, Run, Style};
pub use pages::{Item, Line, Page, Screen, Span, Word, page_at, paginate, position, words};
