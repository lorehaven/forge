//! Reading a source: the bytes (or the page, or the picture) become text, the text becomes chunks, and the chunks get
//! vectors when the embedding model is up. A source that cannot be read is marked failed with the reason.

use forge_docs::chunk::{self, Config};
use forge_docs::extract::{Segment, extract_segments, is_image_mime};
use forge_docs::{fetch, llm};
use quench_serde::Value;

use crate::models;
use crate::store::sources::{self, Pending};

/// Chunks one source may have: a book is a few hundred.
const MAX_CHUNKS: usize = 6000;

const TRANSCRIBE: &str = "Transcribe all the text in this picture exactly, in reading order. If it has diagrams, charts or \
tables, add a plain description of what they show after the text. Write only the transcription and the description.";

/// What a source reads as: the segments of its text.
///
/// # Errors
/// When the file cannot be read, the page cannot be fetched, or there are no models for a picture.
pub async fn segments_of(p: &Pending) -> Result<(Vec<Segment>, Option<String>), String> {
    match p.kind.as_str() {
        "url" => {
            let page = fetch::page(&p.url).await?;
            let segments = extract_segments("text/plain", page.text.as_bytes())?
                .into_iter()
                .map(|s| Segment::with(s.text, "title", Value::from(page.title.clone())))
                .collect();
            Ok((segments, Some(page.title)))
        }
        "text" => Ok((extract_segments("text/plain", &p.data)?, None)),
        _ if is_image_mime(&p.mime) => {
            let model = models::require()?;
            let uri = llm::data_uri(&p.mime, &p.data);
            let text = model.look(TRANSCRIBE, &uri, 3000).await.map_err(|e| {
                if e.contains("image_url") || e.contains("text-only") {
                    "The model that is running cannot read pictures. Start a model with vision in Switchboard, or add the text instead.".to_string()
                } else {
                    e
                }
            })?;
            if text.trim().is_empty() {
                return Err("No text could be read from the picture".to_string());
            }
            Ok((vec![Segment::new(text)], None))
        }
        _ => Ok((extract_segments(&p.mime, &p.data)?, None)),
    }
}

/// Reads one claimed source to the end.
///
/// # Errors
/// With the reason the source could not be read.
pub async fn read(p: &Pending) -> Result<(), String> {
    let (segments, title) = segments_of(p).await?;
    let chunks = chunk::chunk_segments(&segments, Config::default());
    if chunks.is_empty() {
        return Err("No text could be read from this source".to_string());
    }
    if chunks.len() > MAX_CHUNKS {
        return Err(format!(
            "This source is too long ({} passages; the limit is {MAX_CHUNKS})",
            chunks.len()
        ));
    }
    let rows: Vec<(String, String)> = chunks
        .iter()
        .map(|c| (c.locator.clone(), c.content.clone()))
        .collect();
    let ids = sources::save_chunks(&p.id, &p.set_id, &rows)
        .await
        .map_err(|e| e.to_string())?;
    if let Some(title) = title.filter(|t| !t.is_empty() && (p.name.is_empty() || p.name == p.url)) {
        sources::rename(&p.id, &title)
            .await
            .map_err(|e| e.to_string())?;
    }
    embed(&ids, &rows).await;
    let chars: usize = rows.iter().map(|(_, c)| c.chars().count()).sum();
    sources::finish(&p.id, chars)
        .await
        .map_err(|e| e.to_string())
}

/// Gives the chunks their vectors, as far as the embedding model allows. Without it the source is still ready: the chat
/// finds passages by words instead.
async fn embed(ids: &[i64], rows: &[(String, String)]) {
    let Ok(model) = models::require() else { return };
    for (batch_ids, batch_rows) in ids.chunks(32).zip(rows.chunks(32)) {
        let texts: Vec<String> = batch_rows.iter().map(|(_, c)| c.clone()).collect();
        match model.embed(texts).await {
            Ok(vectors) if vectors.len() == batch_ids.len() => {
                let pairs: Vec<(i64, Vec<f32>)> = batch_ids.iter().copied().zip(vectors).collect();
                if let Err(e) = sources::save_embeddings(&pairs).await {
                    quench_log::warn!("folio: vectors not saved: {e}");
                    return;
                }
            }
            Ok(_) => return,
            Err(e) => {
                quench_log::warn!("folio: no vectors for a source: {e}");
                return;
            }
        }
    }
}
