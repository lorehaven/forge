use crate::clients::switchboard::SwitchboardClient;
use crate::clients::vllm::VllmClient;
use crate::domain::models::Conversation;
use crate::files::{STATUS_READY, embedder};
use quench_core::uuid::Uuid;
use quench_db::prelude::{Crud, Db};
use std::fmt::Write as _;

#[derive(Debug)]
pub struct RagConfig {
    pub auto_inject: bool,
    pub top_k: i64,
    pub similarity_threshold: f64,
    pub max_context_chars: usize,
}

impl RagConfig {
    #[must_use]
    pub fn from_env() -> Self {
        Self {
            auto_inject: quench_core::env::is_or("SAGE_RAG_AUTO_INJECT", true),
            top_k: i64::try_from(quench_core::env::get_parsed::<u64>("SAGE_RAG_TOP_K", 4))
                .unwrap_or(4),
            similarity_threshold: quench_core::env::get_or("SAGE_RAG_SIMILARITY_THRESHOLD", "0.35")
                .parse()
                .unwrap_or(0.35),
            max_context_chars: usize::try_from(quench_core::env::get_parsed::<u64>(
                "SAGE_RAG_MAX_CONTEXT_CHARS",
                2000,
            ))
            .unwrap_or(2000),
        }
    }
}

/// Default instruction wrapped around a search query for instruction-tuned embedding models
/// (Qwen3-Embedding et al.); set the env var empty to embed queries verbatim for plain models.
const DEFAULT_QUERY_INSTRUCTION: &str =
    "Given a search query, retrieve relevant passages from the uploaded documents";

/// The text embedded for a search query, wrapped in the embedding model's instruction if it has one.
#[must_use]
pub fn query_input(query: &str) -> String {
    let instruction = quench_core::env::get_or(
        "SAGE_EMBEDDING_QUERY_INSTRUCTION",
        DEFAULT_QUERY_INSTRUCTION,
    );
    if instruction.trim().is_empty() {
        query.to_string()
    } else {
        format!("Instruct: {instruction}\nQuery: {query}")
    }
}

#[derive(Debug, Clone)]
pub struct ChunkHit {
    pub file_id: String,
    pub chunk_id: String,
    pub file_name: String,
    pub chunk_index: i32,
    pub content: String,
    pub similarity: f64,
    /// Human-readable location within the file (heading or "p.N"), if known.
    pub detail: Option<String>,
}

/// The file passages in short, for the search planner: file name and the start of each passage, at most four.
#[must_use]
pub fn attached_summary(hits: &[ChunkHit]) -> String {
    hits.iter()
        .take(4)
        .map(|hit| {
            let text: String = hit.content.split_whitespace().collect::<Vec<_>>().join(" ");
            let start: String = text.chars().take(240).collect();
            format!("- {}: {start}", hit.file_name)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The web evidence plus the uploaded-file passages the answer was given.
///
/// A check of the answer then also counts what the files say: a claim from the user's own file is not "unsupported" because no
/// web page has it.
#[must_use]
pub fn with_file_evidence(web: &str, hits: &[ChunkHit]) -> String {
    if hits.is_empty() {
        return web.to_string();
    }
    let mut out = web.to_string();
    out.push_str("\n\nUPLOADED FILES (the user's own, quoted)\n");
    for hit in hits {
        let _ = writeln!(out, "[{}] {}", hit.file_name, hit.content.trim());
    }
    out
}

type SearchChunkRow = (
    String,
    String,
    String,
    i32,
    String,
    Option<quench_serde::Value>,
    f64,
);

type RagContextRow = (String, String, Option<i32>, Option<String>, Option<f64>);

fn db_schema() -> String {
    quench_core::env::get_or("DB_SCHEMA", "sage")
}

/// Derive a short location label from a chunk's metadata JSON.
#[must_use]
pub fn detail_from_metadata(metadata: Option<&quench_serde::Value>) -> Option<String> {
    let obj = metadata?.as_object()?;
    if let Some(heading) = obj.get("heading").and_then(|v| v.as_str()) {
        return Some(heading.to_string());
    }
    if let Some(page) = obj.get("page").and_then(quench_serde::Value::as_i64) {
        return Some(format!("p.{page}"));
    }
    None
}

/// Cosine-searches chunks visible to a conversation (its own/project's/sibling
/// files). `project_id_hint` scopes it before the conversation row exists.
pub async fn search_chunks(
    db: &Db,
    switchboard: &SwitchboardClient,
    vllm: &VllmClient,
    conversation_id: &str,
    project_id_hint: Option<&str>,
    query: &str,
    top_k: i64,
) -> Result<Vec<ChunkHit>, String> {
    let Db::Postgres(pg_db) = db else {
        return Err("file search requires a Postgres database".to_string());
    };

    // A missing conversation is not fatal: the query falls back to the project scope the hint supplies.
    let conversation = db
        .repository::<Conversation>()
        .read(conversation_id)
        .await
        .map_err(|e| e.to_string())?;
    let project_id = conversation
        .as_ref()
        .and_then(|c| c.project_id.clone())
        .or_else(|| project_id_hint.map(str::to_string));

    let vectors = embedder::embed_texts(switchboard, vllm, vec![query_input(query)]).await?;
    let query_vector = vectors
        .into_iter()
        .next()
        .ok_or_else(|| "embedding model returned no vector for the query".to_string())?;

    let schema = db_schema();
    let sql = format!(
        "SELECT f.id, fc.id, f.file_name, fc.chunk_index, fc.content, fc.metadata, \
                1 - (fc.embedding <=> $1::vector) AS similarity \
         FROM {schema}.file_chunks fc \
         JOIN {schema}.files f ON fc.file_id = f.id \
         LEFT JOIN {schema}.conversations c ON f.conversation_id = c.id \
         WHERE fc.embedding IS NOT NULL \
           AND f.status = '{STATUS_READY}' \
           AND (f.conversation_id = $2 \
                OR ($3::text IS NOT NULL AND (f.project_id = $3 OR c.project_id = $3))) \
         ORDER BY fc.embedding <=> $1::vector \
         LIMIT $4"
    );

    let rows: Vec<SearchChunkRow> = crate::domain::rows::fetch_all_tuples::<SearchChunkRow>(
        pg_db.pool(),
        &sql,
        &[
            &embedder::vector_literal(&query_vector),
            &conversation_id,
            &project_id,
            &top_k.max(1),
        ],
    )
    .await
    .map_err(|e| e.to_string())?;

    Ok(rows
        .into_iter()
        .map(
            |(file_id, chunk_id, file_name, chunk_index, content, metadata, similarity)| {
                let detail = detail_from_metadata(metadata.as_ref());
                ChunkHit {
                    file_id,
                    chunk_id,
                    file_name,
                    chunk_index,
                    content,
                    similarity,
                    detail,
                }
            },
        )
        .collect())
}

/// A "source" reference stored against an assistant message for attribution.
#[derive(Debug, Clone)]
pub struct RagSource {
    pub file_name: String,
    pub chunk_index: Option<i32>,
    pub detail: Option<String>,
    pub similarity: Option<f64>,
}

/// Persist which chunks fed a message's answer, for UI source attribution; `source` is "auto" (injected into the prompt) or "tool" (`file_search`).
pub async fn record_rag_contexts(
    db: &Db,
    message_id: &str,
    hits: &[ChunkHit],
    source: &str,
) -> Result<(), String> {
    if hits.is_empty() {
        return Ok(());
    }
    let Db::Postgres(pg_db) = db else {
        return Ok(());
    };
    let schema = db_schema();
    let sql = format!(
        "INSERT INTO {schema}.rag_contexts \
         (id, message_id, file_id, file_name, chunk_index, detail, similarity, source, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)"
    );
    let now = quench_core::time::Time::now().to_rfc3339();
    for hit in hits {
        pg_db
            .pool()
            .execute(
                &sql,
                &[
                    &Uuid::new_v4().to_string() as &dyn quench_pg::ToSql,
                    &message_id,
                    &hit.file_id,
                    &hit.file_name,
                    &hit.chunk_index,
                    &hit.detail,
                    &hit.similarity,
                    &source,
                    &now,
                ],
            )
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The label and link a web source is stored and shown with: `[1] example.com` and its URL.
#[must_use]
pub fn web_source_label(source: &crate::grounding::WebSource) -> (String, String) {
    (
        format!("[{}] {}", source.index, source.domain),
        source.url.clone(),
    )
}

/// Persist the web pages an answer was grounded on, so the Sources block survives a page
/// reload. Stored in `rag_contexts` as `source = "web"`: no file, the URL in `detail`.
pub async fn record_web_sources(
    db: &Db,
    message_id: &str,
    sources: &[crate::grounding::WebSource],
) -> Result<(), String> {
    if sources.is_empty() {
        return Ok(());
    }
    let Db::Postgres(pg_db) = db else {
        return Ok(());
    };
    let schema = db_schema();
    let sql = format!(
        "INSERT INTO {schema}.rag_contexts \
         (id, message_id, file_id, file_name, chunk_index, detail, similarity, source, created_at) \
         VALUES ($1, $2, NULL, $3, NULL, $4, NULL, 'web', $5)"
    );
    let now = quench_core::time::Time::now().to_rfc3339();
    for source in sources {
        let (label, url) = web_source_label(source);
        pg_db
            .pool()
            .execute(
                &sql,
                &[
                    &Uuid::new_v4().to_string() as &dyn quench_pg::ToSql,
                    &message_id,
                    &label,
                    &url,
                    &now,
                ],
            )
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Load the source references for a set of messages, keyed by message id.
pub async fn load_sources_for_messages(
    db: &Db,
    message_ids: &[String],
) -> std::collections::HashMap<String, Vec<RagSource>> {
    let mut map: std::collections::HashMap<String, Vec<RagSource>> =
        std::collections::HashMap::new();
    if message_ids.is_empty() {
        return map;
    }
    let Db::Postgres(pg_db) = db else {
        return map;
    };
    let schema = db_schema();
    let sql = format!(
        "SELECT message_id, file_name, chunk_index, detail, similarity \
         FROM {schema}.rag_contexts \
         WHERE message_id = ANY($1) \
         ORDER BY similarity DESC NULLS LAST, file_name ASC"
    );
    let rows: Vec<RagContextRow> = match crate::domain::rows::fetch_all_tuples(
        pg_db.pool(),
        &sql,
        &[&quench_pg::PgArray(message_ids.to_vec()) as &dyn quench_pg::ToSql],
    )
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            quench_log::error!("Failed to load rag_contexts: {}", e);
            return map;
        }
    };
    for (message_id, file_name, chunk_index, detail, similarity) in rows {
        map.entry(message_id).or_default().push(RagSource {
            file_name,
            chunk_index,
            detail,
            similarity,
        });
    }
    map
}

/// Appends the hits that are similar enough to the prompt addition, within the character budget;
/// returns the ones that went in (for attribution).
pub fn append_excerpts(out: &mut String, hits: Vec<ChunkHit>, config: &RagConfig) -> Vec<ChunkHit> {
    let relevant: Vec<_> = hits
        .into_iter()
        .filter(|h| h.similarity >= config.similarity_threshold)
        .collect();
    let mut injected = Vec::new();
    if relevant.is_empty() {
        out.push_str(NO_MATCHING_EXCERPTS);
        return injected;
    }
    out.push_str(
        "\nRELEVANT FILE EXCERPTS\n\
         Excerpts from the uploaded files that may relate to the current message:\n",
    );
    let mut used_chars = 0;
    for hit in relevant {
        let remaining = config.max_context_chars.saturating_sub(used_chars);
        if remaining == 0 {
            break;
        }
        let mut content = hit.content.clone();
        if content.len() > remaining {
            let mut cut = remaining;
            while !content.is_char_boundary(cut) {
                cut -= 1;
            }
            content.truncate(cut);
        }
        used_chars += content.len();
        let location = hit
            .detail
            .as_ref()
            .map(|d| format!(" · {d}"))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "[{}{} · similarity {:.2}]\n{}\n",
            hit.file_name, location, hit.similarity, content
        );
        injected.push(hit);
    }
    out.push_str(FILE_EXCERPT_RULE);
    injected
}

/// What the model is told when the files exist but nothing in them matched the message.
///
/// Without it a model that sees only a list of file names tends to say it cannot see the file.
const NO_MATCHING_EXCERPTS: &str = "\nNO MATCHING FILE EXCERPTS\n\
     The files above are uploaded and were searched, and no part of them matched this message. \
     If the question is about the files, say that you looked and found nothing about it in them. \
     Never say you cannot see or open the files, and do not ask the user to upload or paste them again.\n";

/// What the model is told after the excerpts: they are parts of the file, not all of it.
const FILE_EXCERPT_RULE: &str = "These are only parts of the files. Answer from them. \
     If they do not contain what the user asked, say that the excerpts do not contain it. \
     Do not describe what a chapter or section of the file probably says, do not guess where an answer might be, \
     and do not ask the user to share the file again.\n";

/// Builds the system-prompt addition: file list plus relevant excerpts.
/// Returns text and injected hits (for attribution), or `None` if no ready files.
pub async fn augment_system_prompt(
    db: &Db,
    switchboard: &SwitchboardClient,
    vllm: &VllmClient,
    conversation_id: &str,
    user_message: &str,
) -> Option<(String, Vec<ChunkHit>)> {
    let conversation = db
        .repository::<Conversation>()
        .read(conversation_id)
        .await
        .ok()??;

    let files = crate::routers::files::visible_files_for_conversation(db, &conversation)
        .await
        .ok()?;
    // Images have no chunks to search; they reach the model as message content parts instead.
    let ready_files: Vec<_> = files
        .iter()
        .filter(|f| f.status == STATUS_READY && !crate::files::is_image_mime(&f.mime_type))
        .collect();
    if ready_files.is_empty() {
        return None;
    }

    let mut out = String::from(
        "\n\nUPLOADED FILES\n\
         The user has uploaded the following files to this conversation or its project. \
         Use the file_search tool to look up their content when the question may relate to them:\n",
    );
    for file in &ready_files {
        let _ = writeln!(out, "- {}", file.file_name);
    }

    let config = RagConfig::from_env();
    if !config.auto_inject || user_message.trim().is_empty() {
        return Some((out, Vec::new()));
    }

    let injected = match search_chunks(
        db,
        switchboard,
        vllm,
        conversation_id,
        conversation.project_id.as_deref(),
        user_message,
        config.top_k,
    )
    .await
    {
        Ok(hits) => append_excerpts(&mut out, hits, &config),
        Err(reason) => {
            // Search is best-effort here; the file list alone is still useful.
            quench_log::debug!(
                "RAG auto-inject skipped for conversation {}: {}",
                conversation_id,
                reason
            );
            Vec::new()
        }
    };

    Some((out, injected))
}
