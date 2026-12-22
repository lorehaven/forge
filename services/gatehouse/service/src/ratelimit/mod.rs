//! Rate limits for the endpoints that cause an email to be sent.
//!
//! Each request costs a real email and the mail relay has a small daily
//! allowance, so anyone able to trigger sends freely can both flood a victim's
//! inbox and use up the estate's quota. A fixed-window counter per subject
//! (client address, account name, email address) keeps that bounded.
//!
//! The counter is a *set* of unique hits per window, not a number: adding to a
//! set is atomic (Redis `SADD`), while read-increment-write over a number lets
//! parallel requests all read the same value and all pass. Every request adds
//! its hit first and then counts, so a burst can be counted too strictly but
//! never too loosely - at most `max` requests of a window are allowed.

mod client_ip;

pub use client_ip::ClientIp;

use quench_cache::CacheStore;
use quench_core::uuid::Uuid;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// At most `max` hits per `window_secs`-long window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limit {
    pub max: usize,
    pub window_secs: u64,
}

impl Limit {
    #[must_use]
    pub const fn new(max: usize, window_secs: u64) -> Self {
        Self { max, window_secs }
    }

    #[must_use]
    pub const fn per_minute(max: usize) -> Self {
        Self::new(max, 60)
    }

    #[must_use]
    pub const fn per_hour(max: usize) -> Self {
        Self::new(max, 60 * 60)
    }

    #[must_use]
    pub const fn per_day(max: usize) -> Self {
        Self::new(max, 24 * 60 * 60)
    }
}

/// The limits in force. Deliberately not configurable per deployment: they
/// exist to protect the mail quota, and a knob invites turning it off.
/// The scope failed sign-ins are counted under.
const LOGIN_FAILURES: &str = "login-failures";

/// How many failed sign-ins one client address may make in ten minutes: `LOGIN_FAILURES_PER_IP`, 30 by default.
///
/// A lockout protects an account that exists; it does nothing against one guess at each of a thousand names, which is
/// what password spraying is. Only failures count, so signing in is never slowed. Behind a reverse proxy the address is
/// the proxy's `X-Real-IP` (see [`ClientIp`]): clients that cannot be told apart share a bucket.
#[must_use]
pub fn login_failures_limit() -> Limit {
    let max = quench_core::env::get_or("LOGIN_FAILURES_PER_IP", "30")
        .parse::<usize>()
        .ok()
        .filter(|n| *n > 0)
        .unwrap_or(30);
    Limit::new(max, 10 * 60)
}

pub mod policy {
    use super::Limit;

    /// Registration: per client, and per address so one victim cannot be
    /// mail-bombed by registering many usernames with their email.
    pub const REGISTER_IP: Limit = Limit::per_hour(20);
    pub const REGISTER_EMAIL: Limit = Limit::per_day(3);

    /// Password reset: per client and per submitted username.
    pub const RESET_IP: Limit = Limit::per_hour(20);
    pub const RESET_USER: Limit = Limit::per_hour(3);

    /// Resending a verification link: per client, per username, and no more
    /// than one a minute for the same username.
    pub const RESEND_IP: Limit = Limit::per_hour(20);
    pub const RESEND_USER: Limit = Limit::per_hour(3);
    pub const RESEND_COOLDOWN: Limit = Limit::per_minute(1);

    /// Asking to change an email address: per account, per client, and per
    /// destination address so one victim's inbox cannot be used as a target.
    pub const EMAIL_CHANGE_USER: Limit = Limit::per_hour(3);
    pub const EMAIL_CHANGE_IP: Limit = Limit::per_hour(20);
    pub const EMAIL_CHANGE_ADDRESS: Limit = Limit::per_day(3);

    /// A service's notification requests for one person, and for one kind of
    /// them: a failing pipeline must not turn into a stream of mail.
    pub const NOTIFY_USER: Limit = Limit::per_hour(20);
    pub const NOTIFY_TEMPLATE: Limit = Limit::per_hour(10);

    /// Phone sign-in (see `crate::phone`).
    ///
    /// Starting a challenge: per client. Looking at one and answering: per client,
    /// and answers that fail also count in the shared failed-sign-in bucket and per device. Polling: per challenge and
    /// per client. Enrolling: per account and per client.
    pub const PHONE_START_IP: Limit = Limit::new(20, 600);
    pub const PHONE_LOOK_IP: Limit = Limit::new(120, 600);
    pub const PHONE_POLL_CHALLENGE: Limit = Limit::new(100, 120);
    pub const PHONE_POLL_IP: Limit = Limit::new(600, 600);
    pub const PHONE_DEVICE_FAILURES: Limit = Limit::new(10, 600);
    pub const PHONE_ENROL_USER: Limit = Limit::per_hour(10);
    pub const PHONE_ENROL_IP: Limit = Limit::per_hour(30);

    /// Default cap on emails sent by the whole estate per day - a little under
    /// the relay's free allowance (300).
    pub const DEFAULT_DAILY_MAIL: usize = 250;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Allowed,
    /// Over the limit; the window ends in `retry_after_secs`.
    Limited {
        retry_after_secs: u64,
    },
}

impl Verdict {
    #[must_use]
    pub fn is_allowed(self) -> bool {
        self == Self::Allowed
    }
}

type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

#[derive(Clone)]
pub struct RateLimiter {
    store: CacheStore,
    clock: Clock,
}

impl RateLimiter {
    pub fn new(store: CacheStore) -> Self {
        Self::with_clock(store, Arc::new(unix_now))
    }

    /// `REDIS_URL`/`CACHE_URL`, else in-process (dev mode) - same as the token
    /// and session stores, so limits are shared by every replica in a cluster.
    pub async fn from_env() -> quench_core::Result<Self> {
        Ok(Self::new(CacheStore::from_env("forge-ratelimit").await?))
    }

    /// In-process, for tests.
    #[must_use]
    pub fn in_memory() -> Self {
        Self::new(CacheStore::in_memory())
    }

    /// A limiter whose idea of "now" (unix seconds) is supplied - tests move it
    /// forward instead of sleeping through a window.
    pub fn with_clock(store: CacheStore, clock: Clock) -> Self {
        Self { store, clock }
    }

    /// Counts one hit by `subject` under `scope` and says whether it is within
    /// `limit`. Blocked hits count too, so hammering does not earn a way in
    /// before the window ends. If the counter store fails the answer is
    /// `Limited`: the estate's sessions depend on the same store, so it being
    /// down is already an outage, and failing open would switch the limits off
    /// exactly when something is wrong.
    pub async fn check(&self, scope: &str, subject: &str, limit: Limit) -> Verdict {
        match self.try_check(scope, subject, limit).await {
            Ok(verdict) => verdict,
            Err(err) => {
                quench_log::error!("rate limit store failed for {scope}, refusing: {err}");
                Verdict::Limited {
                    retry_after_secs: limit.window_secs,
                }
            }
        }
    }

    async fn try_check(
        &self,
        scope: &str,
        subject: &str,
        limit: Limit,
    ) -> Result<Verdict, quench_cache::CacheError> {
        let now = (self.clock)();
        let window = limit.window_secs.max(1);
        let index = now / window;
        let retry_after_secs = (index + 1) * window - now;
        let key = format!("ratelimit:{scope}:{}:{index}", fingerprint(subject));

        // Already far over: refuse without growing the set, so a flood cannot
        // make one key arbitrarily large.
        let held = self.store.set_members(&key).await?.len();
        if held >= limit.max.saturating_mul(2).max(1) {
            return Ok(Verdict::Limited { retry_after_secs });
        }

        self.store
            .add_to_set(&key, &Uuid::new_v4().to_string(), Some(window * 2))
            .await?;
        let count = self.store.set_members(&key).await?.len();
        Ok(if count <= limit.max {
            Verdict::Allowed
        } else {
            Verdict::Limited { retry_after_secs }
        })
    }

    /// Whether `subject` has already used up `limit` under `scope`, without counting a hit: the question to ask *before*
    /// doing the work, so a client already over the limit is refused without the work being done (and without growing
    /// the set). Fails closed like [`check`](Self::check).
    pub async fn exhausted(&self, scope: &str, subject: &str, limit: Limit) -> Verdict {
        let now = (self.clock)();
        let window = limit.window_secs.max(1);
        let index = now / window;
        let retry_after_secs = (index + 1) * window - now;
        let key = format!("ratelimit:{scope}:{}:{index}", fingerprint(subject));
        match self.store.set_members(&key).await {
            Ok(held) if held.len() < limit.max => Verdict::Allowed,
            Ok(_) => Verdict::Limited { retry_after_secs },
            Err(err) => {
                quench_log::error!("rate limit store failed for {scope}, refusing: {err}");
                Verdict::Limited {
                    retry_after_secs: limit.window_secs,
                }
            }
        }
    }

    /// Whether this client has used up its failed sign-ins (see [`login_failures_limit`]). Asked before a password or a
    /// code is checked at all.
    pub async fn login_blocked(&self, ip: &ClientIp) -> Verdict {
        self.exhausted(LOGIN_FAILURES, &ip.0, login_failures_limit())
            .await
    }

    /// Counts one failed sign-in (a wrong password, an unknown name, a wrong code) against this client.
    pub async fn login_failed(&self, ip: &ClientIp) {
        let _ = self
            .check(LOGIN_FAILURES, &ip.0, login_failures_limit())
            .await;
    }

    /// All of `checks` must pass. Every one is counted even after a failure -
    /// each dimension reflects the traffic it actually saw.
    pub async fn check_all(&self, checks: &[(&str, &str, Limit)]) -> Verdict {
        let mut worst = Verdict::Allowed;
        for (scope, subject, limit) in checks {
            if let Verdict::Limited { retry_after_secs } = self.check(scope, subject, *limit).await
            {
                worst = match worst {
                    Verdict::Limited {
                        retry_after_secs: had,
                    } => Verdict::Limited {
                        retry_after_secs: had.max(retry_after_secs),
                    },
                    Verdict::Allowed => Verdict::Limited { retry_after_secs },
                };
            }
        }
        worst
    }
}

/// The subject as a bounded, case-insensitive key: whatever a user typed
/// (length, characters) cannot bloat or inject into the cache key space.
fn fingerprint(subject: &str) -> String {
    let normalized = subject.trim().to_lowercase();
    let digest = quench_crypto::hash::sha256(normalized.as_bytes());
    quench_core::hex::encode(&digest[..16])
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl std::fmt::Debug for RateLimiter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("RateLimiter { .. }")
    }
}
