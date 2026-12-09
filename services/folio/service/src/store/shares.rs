//! Sharing: a link to a set that anyone signed in can look at and copy into their own library. The link never gives a way to
//! change the set, and revoking it stops new looks; copies already made are the copier's own.

use std::collections::HashMap;

use folio_core::wire::ShareInfo;

use super::{
    Result, StoreError, connection, execute, new_id, new_token, now, query, query_opt, sets, text,
};

/// A new link to a set.
///
/// # Errors
/// On a database failure.
pub async fn create(owner: &str, set_id: &str) -> Result<ShareInfo> {
    let (token, at) = (new_token(), now());
    execute(
        "INSERT INTO {s}.shares (token, set_id, owner, created_at) VALUES ($1, $2, $3, $4)",
        &[&token, &set_id, &owner, &at],
    )
    .await?;
    Ok(ShareInfo { token, created: at })
}

/// The live links of a set.
///
/// # Errors
/// On a database failure.
pub async fn list(set_id: &str) -> Result<Vec<ShareInfo>> {
    let rows = query(
        "SELECT token, created_at FROM {s}.shares WHERE set_id = $1 AND NOT revoked ORDER BY created_at",
        &[&set_id],
    )
    .await?;
    Ok(rows
        .iter()
        .map(|r| ShareInfo {
            token: text(r, "token"),
            created: text(r, "created_at"),
        })
        .collect())
}

/// Stops a link working.
///
/// # Errors
/// On a database failure.
pub async fn revoke(owner: &str, token: &str) -> Result<bool> {
    Ok(execute(
        "UPDATE {s}.shares SET revoked = TRUE WHERE token = $1 AND owner = $2 AND NOT revoked",
        &[&token, &owner],
    )
    .await?
        > 0)
}

/// The set and its owner a live link points to.
///
/// # Errors
/// On a database failure.
pub async fn resolve(token: &str) -> Result<Option<(String, String)>> {
    Ok(query_opt(
        "SELECT set_id, owner FROM {s}.shares WHERE token = $1 AND NOT revoked",
        &[&token],
    )
    .await?
    .map(|r| (text(&r, "set_id"), text(&r, "owner"))))
}

/// Copies the set behind a live link into the library of `to`: its sources and their chunks (with vectors), its materials,
/// its questions, and its cards with fresh schedules. The copy is its own set; nothing links it to the original.
///
/// # Errors
/// When the link is not live, or on a database failure.
pub async fn copy(token: &str, to: &str) -> Result<String> {
    let Some((from, _)) = resolve(token).await? else {
        return Err(StoreError::invalid("", "This link is not valid any more."));
    };
    let Some(original) = sets::info_any(&from).await? else {
        return Err(StoreError::invalid("", "The set is gone."));
    };
    let (mut conn, s) = connection().await?;
    let mut tx = conn.begin().await?;
    let (new_set, at) = (new_id(), now());
    let title = format!("{} (copy)", original.title);
    let title: String = title.chars().take(120).collect();
    tx.execute(
        &format!(
            "INSERT INTO {s}.sets (id, owner, title, description, created_at, updated_at)
             SELECT $1, $2, $3, description, $4, $4 FROM {s}.sets WHERE id = $5"
        ),
        &[&new_set, &to, &title, &at, &from],
    )
    .await?;

    // Sources, and the chunks of each; `chunk_map` takes an old chunk id to its copy.
    let mut chunk_map: HashMap<i64, i64> = HashMap::new();
    let sources = tx
        .query(
            &format!("SELECT id FROM {s}.sources WHERE set_id = $1 AND status = 'ready' ORDER BY created_at, id"),
            &[&from],
        )
        .await?;
    for source in &sources {
        let old = text(source, "id");
        let new = new_id();
        tx.execute(
            &format!(
                "INSERT INTO {s}.sources (id, set_id, name, kind, mime, url, size, chars, status, created_at)
                 SELECT $1, $2, name, kind, mime, url, size, chars, 'ready', $3 FROM {s}.sources WHERE id = $4"
            ),
            &[&new, &new_set, &at, &old],
        )
        .await?;
        tx.execute(
            &format!(
                "INSERT INTO {s}.chunks (source_id, set_id, seq, locator, content, embedding)
                 SELECT $1, $2, seq, locator, content, embedding FROM {s}.chunks WHERE source_id = $3"
            ),
            &[&new, &new_set, &old],
        )
        .await?;
        let pairs = tx
            .query(
                &format!(
                    "SELECT o.id AS old_id, n.id AS new_id FROM {s}.chunks o
                     JOIN {s}.chunks n ON n.seq = o.seq AND n.source_id = $1 WHERE o.source_id = $2"
                ),
                &[&new, &old],
            )
            .await?;
        for p in &pairs {
            if let (Ok(o), Ok(n)) = (p.get::<i64, _>("old_id"), p.get::<i64, _>("new_id")) {
                chunk_map.insert(o, n);
            }
        }
    }

    // Materials that are ready; cards and questions follow their material.
    let materials = tx
        .query(
            &format!(
                "SELECT id, kind, title, body, items, dropped, asked, model FROM {s}.materials
                 WHERE set_id = $1 AND status = 'ready' ORDER BY created_at, id"
            ),
            &[&from],
        )
        .await?;
    for m in &materials {
        let old = text(m, "id");
        let new = new_id();
        let (kind, title, body, model) = (
            text(m, "kind"),
            text(m, "title"),
            text(m, "body"),
            text(m, "model"),
        );
        let (items, dropped, asked) = (
            m.get::<i32, _>("items").unwrap_or(0),
            m.get::<i32, _>("dropped").unwrap_or(0),
            m.get::<i32, _>("asked").unwrap_or(0),
        );
        tx.execute(
            &format!(
                "INSERT INTO {s}.materials (id, set_id, kind, title, status, body, items, dropped, asked, model, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, 'ready', $5, $6, $7, $8, $9, $10, $10)"
            ),
            &[&new, &new_set, &kind, &title, &body, &items, &dropped, &asked, &model, &at],
        )
        .await?;
        let cards = tx
            .query(
                &format!("SELECT chunk_id, front, back, locator FROM {s}.cards WHERE material_id = $1 ORDER BY id"),
                &[&old],
            )
            .await?;
        for c in &cards {
            let chunk: Option<i64> = c
                .get::<Option<i64>, _>("chunk_id")
                .ok()
                .flatten()
                .and_then(|o| chunk_map.get(&o).copied());
            tx.execute(
                &format!(
                    "INSERT INTO {s}.cards (set_id, material_id, chunk_id, front, back, locator, created_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7)"
                ),
                &[&new_set, &new, &chunk, &text(c, "front"), &text(c, "back"), &text(c, "locator"), &at],
            )
            .await?;
        }
        let questions = tx
            .query(
                &format!("SELECT chunk_id, position, topic, data FROM {s}.questions WHERE material_id = $1 ORDER BY position"),
                &[&old],
            )
            .await?;
        for q in &questions {
            let chunk: Option<i64> = q
                .get::<Option<i64>, _>("chunk_id")
                .ok()
                .flatten()
                .and_then(|o| chunk_map.get(&o).copied());
            let position = q.get::<i32, _>("position").unwrap_or(0);
            tx.execute(
                &format!(
                    "INSERT INTO {s}.questions (set_id, material_id, chunk_id, position, topic, data)
                     VALUES ($1, $2, $3, $4, $5, $6)"
                ),
                &[&new_set, &new, &chunk, &position, &text(q, "topic"), &text(q, "data")],
            )
            .await?;
        }
    }
    tx.commit().await?;
    Ok(new_set)
}
