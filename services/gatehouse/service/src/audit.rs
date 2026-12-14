//! The audit log: who did what to whom. Every administrative change is recorded by the handler that made it, from the
//! JSON API and the admin pages alike. Entries are only ever added.
//!
//! An entry is also written to the service log, so one the database refused is not lost.

use quench_auth::domain::auth::User;
use quench_core::time::Time;
use quench_db::prelude::{Crud, Db, DbError, Model};
use quench_serde::{Deserialize, Serialize};

/// How many entries one read returns.
pub const PAGE: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditRow {
    pub id: String,
    pub at: Time,
    pub actor: String,
    pub action: String,
    /// The user acted on; empty for what concerns the realm as a whole (signing keys).
    pub target: String,
    /// What changed, in words: `roles: user -> admin; granted warehouse:read`.
    pub detail: String,
}

impl Model for AuditRow {
    fn table_name() -> String {
        format!("{}.audit_log", quench_auth::prelude::realm::auth_schema())
    }

    fn columns() -> Vec<&'static str> {
        vec!["id", "at", "actor", "action", "target", "detail"]
    }

    fn primary_key_name() -> String {
        "id".to_string()
    }
}

/// Records one action. The action has happened by now, so a failure to store it is logged and not returned.
pub async fn record(db: &Db, actor: &str, action: &str, target: &str, detail: &str) {
    quench_log::info!("audit: actor={actor:?} action={action} target={target:?} detail={detail:?}");
    let row = AuditRow {
        id: quench_core::uuid::Uuid::new_v4().to_string(),
        at: Time::now(),
        actor: actor.to_string(),
        action: action.to_string(),
        target: target.to_string(),
        detail: detail.to_string(),
    };
    if let Err(err) = db.repository::<AuditRow>().create(&row).await {
        quench_log::error!("could not store the audit entry for {action} on {target:?}: {err}");
    }
}

/// The latest entries, newest first. With `name`, only those the person made or that were about them.
///
/// # Errors
/// The database cannot be read.
pub async fn recent(db: &Db, name: Option<&str>) -> Result<Vec<AuditRow>, DbError> {
    let mut rows = db.repository::<AuditRow>().list().await?;
    if let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) {
        rows.retain(|row| row.actor == name || row.target == name);
    }
    rows.sort_by_key(|row| std::cmp::Reverse(row.at));
    rows.truncate(PAGE);
    Ok(rows)
}

fn roles(user: &User) -> Vec<String> {
    let mut roles: Vec<String> = user.get_roles().iter().map(ToString::to_string).collect();
    roles.sort();
    roles
}

fn grants(user: &User) -> Vec<String> {
    let mut grants: Vec<String> = user
        .get_permissions()
        .iter()
        .flat_map(|(service, actions)| {
            actions
                .iter()
                .map(move |action| format!("{service}:{action}"))
        })
        .collect();
    grants.sort();
    grants
}

/// What differs in the access of an account: its roles, then what was granted and revoked. `before` is `None` for a new one.
#[must_use]
pub fn changes(before: Option<&User>, after: &User) -> String {
    let mut parts = Vec::new();
    let new_roles = roles(after);
    match before.map(roles) {
        None => parts.push(format!("roles: {}", new_roles.join(", "))),
        Some(old) if old != new_roles => parts.push(format!(
            "roles: {} -> {}",
            old.join(", "),
            new_roles.join(", ")
        )),
        Some(_) => {}
    }
    let old = before.map(grants).unwrap_or_default();
    let new = grants(after);
    for (verb, from, without) in [("granted", &new, &old), ("revoked", &old, &new)] {
        let list: Vec<&str> = from
            .iter()
            .filter(|g| !without.contains(g))
            .map(String::as_str)
            .collect();
        if !list.is_empty() {
            parts.push(format!("{verb} {}", list.join(", ")));
        }
    }
    parts.join("; ")
}
