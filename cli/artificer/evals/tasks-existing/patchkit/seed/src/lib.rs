//! Applying a language model's edits to a project: parsing them, checking what they do to the tests, and remembering
//! lessons from earlier attempts.

pub mod checks;
pub mod edits;
pub mod memory;
