//! Folio - study sets. Documents are read into Postgres (schema `folio`, installed by Foundry), a worker has the models
//! Switchboard runs make summaries, flashcards, quizzes and mind maps from them, and a JSON API with the browser client
//! shows them, schedules the reviews, scores the quizzes and exams, plans the days and shares sets.

// Router `Result<T, Response>` early-returns trip this; boxing buys nothing.
#![allow(clippy::result_large_err)]
// The store holds a pooled connection for the length of a transaction; counts are small.
#![allow(
    clippy::significant_drop_tightening,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::too_many_lines,
    clippy::too_many_arguments
)]
// Module summaries are long.
#![allow(clippy::too_long_first_doc_paragraph, clippy::doc_markdown)]

pub mod chat;
pub mod generate;
pub mod ingest;
pub mod models;
pub mod routers;
pub mod store;
pub mod upload;
pub mod worker;
