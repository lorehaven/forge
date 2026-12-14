//! Monthly token budgets per person and per capability profile.
//!
//! Usage is counted in Postgres so a restart does not hand out a fresh budget. A budget is checked before a
//! turn starts and the turn is counted when it ends, so turns already running can take a month past its limit.

use quench_db::prelude::Db;
use std::collections::HashMap;

/// The limits, from the environment. No limit set means nothing is refused (usage is counted all the same).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Budgets {
    user_default: Option<u64>,
    users: HashMap<String, u64>,
    profiles: HashMap<String, u64>,
}

/// Why a turn may not start; the text is the code the client translates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    User,
    Profile,
    /// The usage could not be read while a limit applies, so it cannot be shown that there is room left.
    Unknown,
}

impl Refusal {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::User => "api_error_budget_user",
            Self::Profile => "api_error_budget_profile",
            Self::Unknown => "api_error_budget_unavailable",
        }
    }
}

/// `name=tokens` pairs separated by commas; an entry that does not read is skipped with a warning.
fn pairs(text: &str) -> HashMap<String, u64> {
    text.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .filter_map(|entry| {
            let parsed = entry.split_once('=').and_then(|(name, tokens)| {
                Some((name.trim().to_string(), tokens.trim().parse().ok()?))
            });
            if parsed.is_none() {
                quench_log::warn!("ignoring token budget '{entry}': expected name=tokens");
            }
            parsed
        })
        .collect()
}

impl Budgets {
    /// `user_default` for everyone, `users` and `profiles` as `name=tokens,...`. A limit of 0 means none.
    #[must_use]
    pub fn parse(user_default: &str, users: &str, profiles: &str) -> Self {
        let user_default = user_default.trim();
        let parsed = user_default.parse::<u64>().ok();
        if parsed.is_none() && !user_default.is_empty() {
            quench_log::warn!("ignoring token budget '{user_default}': expected a number");
        }
        Self {
            user_default: parsed,
            users: pairs(users),
            profiles: pairs(profiles),
        }
    }

    #[must_use]
    pub fn from_env() -> Self {
        let var = |name| quench_core::env::get_or(name, "");
        Self::parse(
            &var("SAGE_BUDGET_USER_TOKENS"),
            &var("SAGE_BUDGET_USERS"),
            &var("SAGE_BUDGET_PROFILES"),
        )
    }

    #[must_use]
    pub fn user_limit(&self, username: &str) -> Option<u64> {
        if username.is_empty() {
            return None;
        }
        self.users
            .get(username)
            .copied()
            .or(self.user_default)
            .filter(|limit| *limit > 0)
    }

    #[must_use]
    pub fn profile_limit(&self, profile: &str) -> Option<u64> {
        self.profiles
            .get(profile)
            .copied()
            .filter(|limit| *limit > 0)
    }

    /// Whether this person may start another turn with this profile this month.
    ///
    /// # Errors
    /// The [`Refusal`] that applies.
    pub async fn check(&self, db: &Db, username: &str, profile: &str) -> Result<(), Refusal> {
        let month = month();
        if let Some(limit) = self.user_limit(username)
            && used(db, "username", username, &month).await? >= limit
        {
            return Err(Refusal::User);
        }
        if let Some(limit) = self.profile_limit(profile)
            && used(db, "profile", profile, &month).await? >= limit
        {
            return Err(Refusal::Profile);
        }
        Ok(())
    }
}

fn month() -> String {
    quench_core::time::Time::now()
        .to_rfc3339()
        .chars()
        .take(7)
        .collect()
}

fn schema() -> String {
    quench_core::env::get_or("DB_SCHEMA", "sage")
}

/// Tokens counted this month where `column` (`username` or `profile`) is `value`.
async fn used(db: &Db, column: &str, value: &str, month: &str) -> Result<u64, Refusal> {
    let Db::Postgres(pg) = db else {
        return Err(Refusal::Unknown);
    };
    let sql = format!(
        "SELECT COALESCE(SUM(tokens), 0)::bigint AS used FROM {}.token_usage WHERE {column} = $1 AND month = $2",
        schema()
    );
    let row = pg
        .pool()
        .query_opt(&sql, &[&value as &dyn quench_pg::ToSql, &month])
        .await
        .map_err(|error| {
            quench_log::error!("token usage could not be read: {error}");
            Refusal::Unknown
        })?;
    let used: i64 = row.and_then(|row| row.get("used").ok()).unwrap_or(0);
    Ok(u64::try_from(used).unwrap_or(0))
}

/// Adds a finished turn's tokens to this month. Without Postgres there is nowhere to count them.
pub async fn record(db: &Db, username: &str, profile: &str, tokens: u64) {
    let Db::Postgres(pg) = db else {
        return;
    };
    let schema = schema();
    let sql = format!(
        "INSERT INTO {schema}.token_usage (username, profile, month, tokens) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (username, profile, month) DO UPDATE SET tokens = {schema}.token_usage.tokens + $4"
    );
    let tokens = i64::try_from(tokens).unwrap_or(i64::MAX);
    if let Err(error) = pg
        .pool()
        .execute(
            &sql,
            &[
                &username as &dyn quench_pg::ToSql,
                &profile,
                &month(),
                &tokens,
            ],
        )
        .await
    {
        quench_log::warn!("token usage of {username} could not be counted: {error}");
    }
}
