//! What a registry request's token says about how far it is trusted.

use crate::docker_token::DockerClaims;
use quench_core::async_trait;
use quench_http::prelude::{FromRequest, HttpError, Request};

/// The type of a scope entry marking actions that come from a per-repository grant alone: they reach only what the
/// repository holds (see [`crate::routers::docker::holdings`]).
pub const HELD_ONLY: &str = "held-only";

/// Whether `scope` limits `action` on `repository` to what the repository holds.
#[must_use]
pub fn held_only(scope: &str, repository: &str, action: &str) -> bool {
    scope.split_whitespace().any(|entry| {
        let mut parts = entry.splitn(3, ':');
        parts.next() == Some(HELD_ONLY)
            && parts.next() == Some(repository)
            && parts
                .next()
                .is_some_and(|actions| actions.split(',').any(|a| a == action || a == "*"))
    })
}

/// The registry token `WarehouseAuth` accepted; none when authentication is off.
#[derive(Debug)]
pub struct Token(pub Option<DockerClaims>);

#[async_trait]
impl FromRequest for Token {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        Ok(Self(req.extensions().get::<DockerClaims>().cloned()))
    }
}

impl Token {
    /// Whether `action` on `repository` is limited to what the repository holds.
    #[must_use]
    pub fn held_only(&self, repository: &str, action: &str) -> bool {
        self.0
            .as_ref()
            .is_some_and(|claims| held_only(&claims.scope, repository, action))
    }

    /// Whether a blob may be mounted out of `repository` without it being checked first.
    #[must_use]
    pub fn may_pull(&self, repository: &str) -> bool {
        self.0.as_ref().is_none_or(|claims| {
            crate::middleware::auth::scope_allows(&claims.scope, repository, "pull")
        })
    }
}
