//! Finding the passages of a set that answer a question: by meaning when the chunks have vectors, by words when they do
//! not (or when the vectors find too little).

use folio_core::text::{significant, support};

use super::sources::{Chunk, chunks};
use super::{Result, query, vector_text};

/// The `k` chunks of a set nearest to `vector` by cosine distance. Chunks without a vector are not considered.
///
/// # Errors
/// On a database failure.
pub async fn nearest(set_id: &str, vector: &[f32], k: u32) -> Result<Vec<Chunk>> {
    let text = vector_text(vector);
    let limit = i64::from(k);
    let rows = query(
        "SELECT c.id, c.source_id, s.name AS source, c.locator, c.content
         FROM {s}.chunks c JOIN {s}.sources s ON s.id = c.source_id
         WHERE c.set_id = $1 AND c.embedding IS NOT NULL AND s.status = 'ready'
         ORDER BY c.embedding <=> $2::vector LIMIT $3",
        &[&set_id, &text, &limit],
    )
    .await?;
    Ok(rows
        .iter()
        .map(|r| Chunk {
            id: r.get::<i64, _>("id").unwrap_or(0),
            source_id: super::text(r, "source_id"),
            source: super::text(r, "source"),
            locator: super::text(r, "locator"),
            content: super::text(r, "content"),
        })
        .collect())
}

/// The `k` chunks of a set that share the most words with `question`, best first. A chunk that shares none is left out.
///
/// # Errors
/// On a database failure.
pub async fn by_words(set_id: &str, question: &str, k: usize) -> Result<Vec<Chunk>> {
    let all = chunks(set_id, &[]).await?;
    Ok(rank(all, question, k))
}

/// `chunks` ordered by the share of the question's significant words they have; the ones with none are dropped.
#[must_use]
pub fn rank(all: Vec<Chunk>, question: &str, k: usize) -> Vec<Chunk> {
    if significant(question).is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(f32, Chunk)> = all
        .into_iter()
        .map(|c| (support(question, &c.content), c))
        .filter(|(score, _)| *score > 0.0)
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.id.cmp(&b.1.id)));
    scored.into_iter().take(k).map(|(_, c)| c).collect()
}
