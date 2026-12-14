//! Who may change a crate. Every change already needs the `warehouse:write` grant; on top of that a crate with owners is
//! its owners' alone, and only an admin (a wildcard role) overrides that.

use crate::routers::crates::owners::Owner;
use quench_auth::domain::jwt::{Claims, JwtConfig};
use quench_core::async_trait;
use quench_http::prelude::{FromRequest, HttpError, Request};

/// The identity behind a request to the crates registry.
#[derive(Debug)]
pub enum Caller {
    /// Authentication is switched off: anything goes.
    Open,
    /// The claims the auth middleware accepted.
    Known(Claims),
    /// Authentication is on and nothing vouched for the request.
    Anonymous,
}

#[async_trait]
impl FromRequest for Caller {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        if let Some(claims) = req.extensions().get::<Claims>() {
            return Ok(Self::Known(claims.clone()));
        }
        let auth_on = req
            .container()
            .get::<JwtConfig>()
            .is_ok_and(|config| config.auth_enabled);
        Ok(if auth_on { Self::Anonymous } else { Self::Open })
    }
}

fn is_owner(claims: &Claims, owners: &[Owner]) -> bool {
    owners
        .iter()
        .any(|owner| owner.login.eq_ignore_ascii_case(&claims.sub))
}

impl Caller {
    /// Publishing a version, yanking and unyanking. A crate without owners (published before owners were recorded) is
    /// open to anyone with the write grant.
    #[must_use]
    pub fn may_change_versions(&self, owners: &[Owner]) -> bool {
        match self {
            Self::Open => true,
            Self::Anonymous => false,
            Self::Known(claims) => {
                claims.has_wildcard()
                    || claims.can("warehouse", "write")
                        && (owners.is_empty() || is_owner(claims, owners))
            }
        }
    }

    /// Adding and removing owners. Nobody but an admin may claim a crate that has none.
    #[must_use]
    pub fn may_change_owners(&self, owners: &[Owner]) -> bool {
        match self {
            Self::Open => true,
            Self::Anonymous => false,
            Self::Known(claims) => {
                claims.has_wildcard()
                    || claims.can("warehouse", "write") && is_owner(claims, owners)
            }
        }
    }

    #[must_use]
    pub fn is_admin(&self) -> bool {
        match self {
            Self::Open => true,
            Self::Anonymous => false,
            Self::Known(claims) => claims.has_wildcard(),
        }
    }
}
