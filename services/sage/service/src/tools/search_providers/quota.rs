//! A monthly cap on a metered search provider, counted in Postgres so a restart does not reset it.

use super::SearchProvider;
use quench_core::async_trait;
use quench_db::prelude::Db;
use std::sync::Mutex;

/// A provider that answers at most `limit` searches a month; past that it fails, and the cascade moves on.
pub struct Metered {
    inner: Box<dyn SearchProvider>,
    name: String,
    limit: i32,
    db: Db,
    /// Used when there is no Postgres (tests, local runs): the month and the count in it.
    local: Mutex<(String, i32)>,
}

impl Metered {
    #[must_use]
    pub fn new(inner: Box<dyn SearchProvider>, name: &str, limit: i32, db: Db) -> Self {
        Self {
            inner,
            name: name.to_string(),
            limit,
            db,
            local: Mutex::new((String::new(), 0)),
        }
    }

    fn month() -> String {
        quench_core::time::Time::now()
            .to_rfc3339()
            .chars()
            .take(7)
            .collect()
    }

    /// Takes one search from this month's allowance; false when it is used up.
    async fn take(&self) -> bool {
        let month = Self::month();
        if let Db::Postgres(pg) = &self.db {
            let schema = quench_core::env::get_or("DB_SCHEMA", "sage");
            let sql = format!(
                "INSERT INTO {schema}.search_usage (provider, month, used) VALUES ($1, $2, 1) \
                 ON CONFLICT (provider, month) DO UPDATE SET used = {schema}.search_usage.used + 1 \
                 WHERE {schema}.search_usage.used < $3 RETURNING used"
            );
            return match pg
                .pool()
                .query_opt(
                    &sql,
                    &[&self.name as &dyn quench_pg::ToSql, &month, &self.limit],
                )
                .await
            {
                Ok(row) => row.is_some(),
                Err(error) => {
                    quench_log::warn!(
                        "search quota for {} could not be counted: {error}",
                        self.name
                    );
                    false
                }
            };
        }
        let mut local = self
            .local
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if local.0 != month {
            *local = (month, 0);
        }
        if local.1 < self.limit {
            local.1 += 1;
            true
        } else {
            false
        }
    }
}

#[async_trait]
impl SearchProvider for Metered {
    fn name(&self) -> &str {
        &self.name
    }

    fn requires_api_key(&self) -> bool {
        self.inner.requires_api_key()
    }

    async fn search(&self, query: &str) -> Result<String, String> {
        if !self.take().await {
            return Err(format!(
                "{}: this month's free quota ({}) is used up",
                self.name, self.limit
            ));
        }
        self.inner.search(query).await
    }
}

impl std::fmt::Debug for Metered {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Metered")
            .field("name", &self.name)
            .field("limit", &self.limit)
            .finish_non_exhaustive()
    }
}
