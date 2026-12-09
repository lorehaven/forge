//! Study logic with no interface: it builds for the browser and the server alike, and its tests run natively and fast.

// Scores and layout: small counts, rounded for display.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
// Module summaries are long.
#![allow(clippy::too_long_first_doc_paragraph)]

pub mod content;
pub mod days;
pub mod exam;
pub mod mindmap;
pub mod prompts;
pub mod schedule;
pub mod text;
pub mod wire;
