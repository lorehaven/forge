// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(
    clippy::wildcard_imports,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::future_not_send,
    clippy::unwrap_used,
    clippy::cast_possible_truncation,
    clippy::assert_is_empty,
    clippy::items_after_statements,
    clippy::needless_pass_by_value,
    clippy::similar_names,
    clippy::cast_lossless,
    clippy::doc_markdown
)]

#[path = "integration/api_tests.rs"]
mod api_tests;
#[path = "integration/fake.rs"]
mod fake;
#[path = "integration/live_tests.rs"]
mod live_tests;
#[path = "integration/support.rs"]
mod support;

quench_test::main!();
