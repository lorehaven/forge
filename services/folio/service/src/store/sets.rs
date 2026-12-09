//! Study sets: the library of a person, and one set with its sources and materials.

use folio_core::wire::{SetDetail, SetForm, SetInfo};

use super::{
    Result, StoreError, count, execute, materials, new_id, now, query, query_opt, sources, text,
    today,
};

const INFO: &str = "SELECT s.id, s.title, s.description, s.updated_at,
    (SELECT count(*) FROM {s}.sources x WHERE x.set_id = s.id) AS sources,
    (SELECT count(*) FROM {s}.cards c WHERE c.set_id = s.id) AS cards,
    (SELECT count(*) FROM {s}.cards c WHERE c.set_id = s.id AND (c.due IS NULL OR c.due <= $2)) AS due
    FROM {s}.sets s";

fn info_of(row: &quench_pg::Row) -> SetInfo {
    SetInfo {
        id: text(row, "id"),
        title: text(row, "title"),
        description: text(row, "description"),
        sources: count(row, "sources"),
        cards: count(row, "cards"),
        due: count(row, "due"),
        updated: text(row, "updated_at"),
    }
}

/// The sets of `owner`, the most recently changed first.
///
/// # Errors
/// On a database failure.
pub async fn list(owner: &str) -> Result<Vec<SetInfo>> {
    let day = today();
    let rows = query(
        &format!("{INFO} WHERE s.owner = $1 ORDER BY s.updated_at DESC"),
        &[&owner, &day],
    )
    .await?;
    Ok(rows.iter().map(info_of).collect())
}

/// One set of `owner`.
///
/// # Errors
/// On a database failure.
pub async fn info(owner: &str, id: &str) -> Result<Option<SetInfo>> {
    let day = today();
    let row = query_opt(
        &format!("{INFO} WHERE s.id = $1 AND s.owner = $3"),
        &[&id, &day, &owner],
    )
    .await?;
    Ok(row.as_ref().map(info_of))
}

/// A set whoever owns it: for the calls that have checked access by other means (a share token).
///
/// # Errors
/// On a database failure.
pub async fn info_any(id: &str) -> Result<Option<SetInfo>> {
    let day = today();
    let row = query_opt(&format!("{INFO} WHERE s.id = $1"), &[&id, &day]).await?;
    Ok(row.as_ref().map(info_of))
}

/// Who owns a set, if it exists.
///
/// # Errors
/// On a database failure.
pub async fn owner_of(id: &str) -> Result<Option<String>> {
    Ok(
        query_opt("SELECT owner FROM {s}.sets WHERE id = $1", &[&id])
            .await?
            .map(|r| text(&r, "owner")),
    )
}

/// Whether `owner` has a set `id`.
///
/// # Errors
/// On a database failure.
pub async fn owns(owner: &str, id: &str) -> Result<bool> {
    Ok(query_opt(
        "SELECT 1 AS one FROM {s}.sets WHERE id = $1 AND owner = $2",
        &[&id, &owner],
    )
    .await?
    .is_some())
}

fn clean(form: &SetForm) -> Result<(String, String)> {
    let title = form.title.trim();
    if title.is_empty() {
        return Err(StoreError::invalid("title", "Give the set a name."));
    }
    if title.chars().count() > 120 {
        return Err(StoreError::invalid(
            "title",
            "The name is too long (120 characters at most).",
        ));
    }
    let description: String = form.description.trim().chars().take(500).collect();
    Ok((title.to_string(), description))
}

/// A new, empty set.
///
/// # Errors
/// When the title is blank or too long, or on a database failure.
pub async fn create(owner: &str, form: &SetForm) -> Result<SetInfo> {
    let (title, description) = clean(form)?;
    let (id, at) = (new_id(), now());
    execute(
        "INSERT INTO {s}.sets (id, owner, title, description, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $5)",
        &[&id, &owner, &title, &description, &at],
    )
    .await?;
    Ok(info(owner, &id).await?.unwrap_or_default())
}

/// Renames a set and changes its description.
///
/// # Errors
/// When the title is blank or too long, or on a database failure.
pub async fn update(owner: &str, id: &str, form: &SetForm) -> Result<bool> {
    let (title, description) = clean(form)?;
    let at = now();
    Ok(execute(
        "UPDATE {s}.sets SET title = $3, description = $4, updated_at = $5 WHERE id = $1 AND owner = $2",
        &[&id, &owner, &title, &description, &at],
    )
    .await?
        > 0)
}

/// Removes a set and everything in it.
///
/// # Errors
/// On a database failure.
pub async fn delete(owner: &str, id: &str) -> Result<bool> {
    Ok(execute(
        "DELETE FROM {s}.sets WHERE id = $1 AND owner = $2",
        &[&id, &owner],
    )
    .await?
        > 0)
}

/// Marks a set as changed now, for the library's order.
///
/// # Errors
/// On a database failure.
pub async fn touch(id: &str) -> Result<()> {
    let at = now();
    execute(
        "UPDATE {s}.sets SET updated_at = $2 WHERE id = $1",
        &[&id, &at],
    )
    .await?;
    Ok(())
}

/// A set with its sources and materials; `owner` says whether the viewer owns it.
///
/// # Errors
/// On a database failure.
pub async fn detail(id: &str, owner: bool) -> Result<Option<SetDetail>> {
    let Some(info) = info_any(id).await? else {
        return Ok(None);
    };
    Ok(Some(SetDetail {
        sources: sources::list(id).await?,
        materials: materials::list(id).await?,
        info,
        owner,
    }))
}
