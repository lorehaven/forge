//! Who may do what. `Auth` has already put the caller's claims on the request.
//!
//! The grants are `folio:read` (look at sets, study, take quizzes) and `folio:write` (add and change sets, make materials,
//! share). `write` also lets the holder read. A person's sets are theirs: every call also names the owner, so a grant is
//! never a way to someone else's library. With `SERVICE_AUTH_ENABLED` off, as in development, everything is allowed and the
//! person is `dev`.

use quench_auth::domain::jwt::{Claims, JwtConfig};
use quench_core::async_trait;
use quench_http::prelude::{FromRequest, HttpError, Request};

const SERVICE: &str = "folio";

/// The caller, as far as the API cares.
#[derive(Debug, Clone)]
pub struct Access {
    claims: Option<Claims>,
    /// Whether the realm checks anything at all.
    enforced: bool,
}

impl Access {
    #[must_use]
    pub const fn new(claims: Option<Claims>, enforced: bool) -> Self {
        Self { claims, enforced }
    }

    /// The account name: the owner of what the caller makes.
    #[must_use]
    pub fn who(&self) -> &str {
        self.claims.as_ref().map_or("dev", |c| c.sub.as_str())
    }

    fn holds(&self, action: &str) -> bool {
        !self.enforced || self.claims.as_ref().is_some_and(|c| c.can(SERVICE, action))
    }

    /// May look at sets and study.
    #[must_use]
    pub fn can_read(&self) -> bool {
        self.can_write() || self.holds("read")
    }

    /// May add and change sets.
    #[must_use]
    pub fn can_write(&self) -> bool {
        self.holds("write")
    }
}

#[async_trait]
impl FromRequest for Access {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        let enforced = req
            .container()
            .get::<JwtConfig>()
            .map_or(true, |config| config.auth_enabled);
        Ok(Self::new(
            req.extensions().get::<Claims>().cloned(),
            enforced,
        ))
    }
}
