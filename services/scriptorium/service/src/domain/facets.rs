//! What books are browsed by: authors, series, collections and tags, each with how many books it holds.

use crate::domain::db::{ScriptoriumError, pool, schema};
use quench_db::prelude::Db;
use scriptorium_core::Facet;

fn facets(rows: &[quench_pg::Row]) -> Result<Vec<Facet>, ScriptoriumError> {
    rows.iter()
        .map(|row| {
            Ok(Facet {
                id: row.get("id")?,
                name: row.get("name")?,
                count: row.get("n")?,
            })
        })
        .collect()
}

pub async fn authors(db: &Db) -> Result<Vec<Facet>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let rows = pool
        .query(
            &format!(
                "SELECT a.id, a.name, COUNT(b.id) AS n FROM {schema}.authors a \
                   JOIN {schema}.book_authors ba ON ba.author_id = a.id \
                   JOIN {schema}.books b ON b.id = ba.book_id AND NOT b.missing \
                  GROUP BY a.id, a.name, a.sort ORDER BY LOWER(a.sort)"
            ),
            &[],
        )
        .await?;
    facets(&rows)
}

pub async fn series(db: &Db) -> Result<Vec<Facet>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let rows = pool
        .query(
            &format!(
                "SELECT s.id, s.name, COUNT(b.id) AS n FROM {schema}.series s \
                   JOIN {schema}.books b ON b.series_id = s.id AND NOT b.missing \
                  GROUP BY s.id, s.name ORDER BY LOWER(s.name)"
            ),
            &[],
        )
        .await?;
    facets(&rows)
}

/// The top-level folders of the books folder.
pub async fn collections(db: &Db) -> Result<Vec<Facet>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let rows = pool
        .query(
            &format!(
                "SELECT collection AS id, collection AS name, COUNT(*) AS n FROM {schema}.books \
                  WHERE NOT missing GROUP BY collection ORDER BY LOWER(collection)"
            ),
            &[],
        )
        .await?;
    facets(&rows)
}

pub async fn tags(db: &Db) -> Result<Vec<Facet>, ScriptoriumError> {
    let pool = pool(db)?;
    let schema = schema();
    let rows = pool
        .query(
            &format!(
                "SELECT t.name AS id, t.name, COUNT(b.id) AS n FROM {schema}.tags t \
                   JOIN {schema}.book_tags bt ON bt.tag_id = t.id \
                   JOIN {schema}.books b ON b.id = bt.book_id AND NOT b.missing \
                  GROUP BY t.name ORDER BY LOWER(t.name)"
            ),
            &[],
        )
        .await?;
    facets(&rows)
}
