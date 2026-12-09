#![allow(clippy::too_long_first_doc_paragraph)]
//! Text cut into pieces a model can read and an embedder can place: each piece comes from one segment of the document, so it
//! keeps that segment's place (page, slide, heading), and consecutive pieces of a segment share a little text.

use crate::extract::Segment;
use quench_serde::Map;

/// How big the pieces are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    pub max_tokens: u32,
    pub overlap_tokens: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_tokens: 400,
            overlap_tokens: 40,
        }
    }
}

/// A piece of text, with the place of the segment it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Chunk {
    pub content: String,
    pub metadata: Map,
    /// Where in the document, as a person says it (see [`Segment::locator`]).
    pub locator: String,
}

/// Tokens in `text`, estimated: four characters to a token is close enough to size pieces by.
#[must_use]
pub fn tokens(text: &str) -> u32 {
    u32::try_from(text.chars().count().div_ceil(4)).unwrap_or(u32::MAX)
}

/// Each segment cut on its own, so a piece never spans two.
#[must_use]
pub fn chunk_segments(segments: &[Segment], config: Config) -> Vec<Chunk> {
    let mut out = Vec::new();
    for segment in segments {
        let locator = segment.locator();
        for content in chunk_text(&segment.text, config) {
            out.push(Chunk {
                content,
                metadata: segment.metadata.clone(),
                locator: locator.clone(),
            });
        }
    }
    out
}

/// `text` cut into pieces of about `max_tokens`, at paragraph boundaries where it can.
#[must_use]
pub fn chunk_text(text: &str, config: Config) -> Vec<String> {
    let max = config.max_tokens.max(1);
    let mut chunks = Vec::new();
    let mut current = String::new();
    for paragraph in text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
        for piece in split_oversized(paragraph, max) {
            if !current.is_empty() && tokens(&current) + tokens(&piece) > max {
                let overlap = tail(&current, config.overlap_tokens);
                chunks.push(std::mem::take(&mut current));
                current = overlap;
            }
            if !current.is_empty() {
                current.push_str("\n\n");
            }
            current.push_str(&piece);
        }
    }
    if !current.trim().is_empty() {
        chunks.push(current);
    }
    chunks
}

/// A paragraph that alone is over the size, cut at whitespace.
fn split_oversized(paragraph: &str, max_tokens: u32) -> Vec<String> {
    if tokens(paragraph) <= max_tokens {
        return vec![paragraph.to_string()];
    }
    let max_chars = max_tokens as usize * 4;
    let mut pieces = Vec::new();
    let mut piece = String::new();
    for word in paragraph.split_whitespace() {
        if !piece.is_empty() && piece.chars().count() + 1 + word.chars().count() > max_chars {
            pieces.push(std::mem::take(&mut piece));
        }
        if !piece.is_empty() {
            piece.push(' ');
        }
        piece.push_str(word);
    }
    if !piece.is_empty() {
        pieces.push(piece);
    }
    pieces
}

/// The end of a piece that the next one starts with, cut at a word.
fn tail(chunk: &str, overlap_tokens: u32) -> String {
    if overlap_tokens == 0 {
        return String::new();
    }
    let keep = overlap_tokens as usize * 4;
    let count = chunk.chars().count();
    if count <= keep {
        return chunk.to_string();
    }
    let rest: String = chunk.chars().skip(count - keep).collect();
    rest.find(char::is_whitespace)
        .map_or_else(|| rest.clone(), |at| rest[at..].trim_start().to_string())
}
