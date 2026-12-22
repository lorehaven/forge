//! Signing in with a phone instead of a password.
//!
//! A person enrols a phone once (signed in, password confirmed). The phone makes an Ed25519 key pair and Gatehouse keeps
//! only the public half, in `auth.devices`. To sign in, a browser (or a desktop app) asks Gatehouse for a
//! *challenge*, shows its QR code and a two-digit number, and polls. The phone shows who is asking, the person types the
//! number they see on the screen they are signing in on and confirms with their fingerprint, and the phone signs the
//! challenge. Gatehouse checks the signature, and the asker, which alone holds the secret it was given when it started,
//! collects the session.
//!
//! This is an *additional* way in. The password and the authenticator code stay as they are; nothing here switches them
//! off.
//!
//! # What makes it safe (the properties the tests pin)
//!
//! 1. **No shared secret on the server.** Only public keys are stored. A stolen database cannot sign in.
//! 2. **Fresh, single use.** A challenge lives `CHALLENGE_TTL_SECS`, is claimed by one atomic take, and a signed
//!    answer is bound to its id, its random nonce, the device and Gatehouse's own origin. A signature for one challenge,
//!    device or server is no use for another.
//! 3. **The one who started it is the one who collects.** The poll secret is 256 random bits, kept only as a SHA-256 hash.
//!    The challenge id is in the QR code and is public; it is worth nothing without the secret.
//! 4. **No blind approval.** Approving needs the number only the starting screen shows. A wrong number burns the
//!    challenge, so it cannot be guessed at.
//! 5. **Revocable.** A device that is revoked, an account that is disabled or an address that is unconfirmed is refused at
//!    answer time *and* again when the session is issued.
//! 6. **Bounded.** Starting, answering, polling and enrolling are all rate limited (see `api::phone`).
//!
//! What it does not do, and what is done about it, is in `docs/services/gatehouse/phone-signin.md` (threat model).

use crate::realm;
pub use phone_signin_wire::{
    ChallengeView, Decision, ENROL_CONTEXT, MAX_NAME_LEN, Respond, SIGNIN_CONTEXT, enrol_message,
    is_token, signin_message, valid_name,
};
use quench_auth::domain::auth::User;
use quench_cache::CacheStore;
use quench_core::base64::URL_SAFE_NO_PAD;
use quench_core::time::Time;
use quench_db::prelude::{Crud, Db, Model};
use quench_serde::{Deserialize, Serialize};

/// How long a sign-in challenge can be answered.
pub const CHALLENGE_TTL_SECS: u64 = 120;
/// How long an enrolment code can be used.
pub const ENROL_TTL_SECS: u64 = 120;
/// Phones one account may have enrolled at once (revoked ones do not count).
pub const MAX_DEVICES: usize = 5;

/// A phone an account can sign in with.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRow {
    pub id: String,
    pub username: String,
    pub name: String,
    /// The Ed25519 public key, base64url without padding.
    pub public_key: String,
    pub created_at: Time,
    pub last_used_at: Option<Time>,
    pub revoked_at: Option<Time>,
}

impl Model for DeviceRow {
    fn table_name() -> String {
        format!("{}.devices", quench_auth::prelude::realm::auth_schema())
    }

    fn columns() -> Vec<&'static str> {
        vec![
            "id",
            "username",
            "name",
            "public_key",
            "created_at",
            "last_used_at",
            "revoked_at",
        ]
    }

    fn primary_key_name() -> String {
        "id".to_string()
    }
}

impl DeviceRow {
    #[must_use]
    pub const fn is_usable(&self) -> bool {
        self.revoked_at.is_none()
    }
}

/// A random URL-safe token of `N` bytes of entropy.
#[must_use]
pub fn random_token<const N: usize>() -> String {
    URL_SAFE_NO_PAD.encode(quench_core::random::bytes::<N>())
}

/// Two random digits, uniformly (rejection sampling, no modulo bias).
#[must_use]
pub fn random_number() -> String {
    loop {
        let [byte] = quench_core::random::bytes::<1>();
        if byte < 200 {
            return format!("{:02}", byte % 100);
        }
    }
}

fn sha256_hex(text: &str) -> String {
    quench_core::hex::encode(quench_crypto::hash::sha256(text.as_bytes()))
}

/// Constant-time equality of two short strings.
fn same(a: &str, b: &str) -> bool {
    quench_crypto::ct::eq(a.as_bytes(), b.as_bytes())
}

/// Decodes a base64url value of exactly `len` bytes.
fn decode_exact(text: &str, len: usize) -> Option<Vec<u8>> {
    let bytes = URL_SAFE_NO_PAD.decode(text).ok()?;
    (bytes.len() == len).then_some(bytes)
}

/// Whether an account may sign in at all right now.
///
/// A password lockout does *not* stop this: it exists to stop password guessing, which a signature cannot be, and honouring it would let anyone lock a person out of their phone as well.
#[must_use]
pub fn account_may_sign_in(user: &User) -> bool {
    !user.is_disabled() && !realm::requires_email_verification(user)
}

// ---------------------------------------------------------------------------------------------------------------------
// Records kept in the cache store. All of them expire on their own; none is ever written without a lifetime.
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct Pending {
    nonce: String,
    number: String,
    poll_hash: String,
    ip: String,
    user_agent: String,
    created_at: i64,
}

#[derive(Serialize, Deserialize)]
struct Approved {
    username: String,
    device_id: String,
    poll_hash: String,
}

#[derive(Serialize, Deserialize)]
struct Denied {
    poll_hash: String,
}

#[derive(Serialize, Deserialize)]
struct EnrolCode {
    username: String,
    name: String,
}

/// What the starting screen is given. `poll_secret` and `number` exist nowhere else.
#[derive(Debug, Serialize, Deserialize)]
pub struct Started {
    pub id: String,
    pub poll_secret: String,
    pub number: String,
    pub expires_in: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RespondError {
    /// Malformed: not worth a more specific answer.
    Invalid,
    /// No such challenge: never started, expired, or already answered.
    Expired,
    /// Not an enrolled, unrevoked device, or its account may not sign in.
    Refused,
    /// The signature does not match. Counts against the caller.
    BadSignature,
    /// The number did not match; the challenge is now void.
    WrongNumber,
    Internal,
}

/// Where an asker stands.
#[derive(Debug, PartialEq, Eq)]
pub enum Redeemed {
    Pending,
    Denied,
    /// Never started, expired, already collected, or the secret is wrong: all look the same.
    Unknown,
    Approved {
        username: String,
        device_id: String,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum EnrolError {
    Invalid,
    /// The proof of possession does not verify. The code is not spent.
    BadProof,
    /// Unknown, expired or already used code.
    BadCode,
    TooMany,
    /// That key is already enrolled (on any account).
    Duplicate,
    Internal,
}

/// The cache-backed state of sign-in challenges and enrolment codes.
pub struct PhoneStore {
    store: CacheStore,
}

fn to_value<T: Serialize>(value: &T) -> quench_serde::Value {
    quench_serde::to_value(value)
}

fn from_value<T: Deserialize>(value: &quench_serde::Value) -> Option<T> {
    quench_serde::from_value(value).ok()
}

/// What a header may put on the phone's screen: printable, bounded.
fn tidy(text: &str, max: usize) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(max)
        .collect::<String>()
        .trim()
        .to_string()
}

impl PhoneStore {
    /// `REDIS_URL`/`CACHE_URL`, else in-process (dev mode) - the same store as sessions, so every replica agrees.
    pub async fn from_env() -> quench_core::Result<Self> {
        Ok(Self {
            store: CacheStore::from_env("forge-phone").await?,
        })
    }

    #[must_use]
    pub fn in_memory() -> Self {
        Self {
            store: CacheStore::in_memory(),
        }
    }

    fn challenge_key(id: &str) -> String {
        format!("challenge:{id}")
    }

    fn approved_key(id: &str) -> String {
        format!("approved:{id}")
    }

    fn denied_key(id: &str) -> String {
        format!("denied:{id}")
    }

    /// Opens a challenge for a screen that wants to sign in. `ip` and `user_agent` are what Gatehouse saw of that
    /// screen; they are shown to the person on the phone.
    pub async fn start(&self, ip: &str, user_agent: &str) -> quench_core::Result<Started> {
        self.start_at(ip, user_agent, Time::now().timestamp()).await
    }

    /// [`start`](Self::start) as of `now` (unix seconds): lets a test open a challenge that is already old.
    pub async fn start_at(
        &self,
        ip: &str,
        user_agent: &str,
        now: i64,
    ) -> quench_core::Result<Started> {
        let id = random_token::<16>();
        let poll_secret = random_token::<32>();
        let number = random_number();
        let pending = Pending {
            nonce: random_token::<16>(),
            number: number.clone(),
            poll_hash: sha256_hex(&poll_secret),
            ip: tidy(ip, 64),
            user_agent: tidy(user_agent, 120),
            created_at: now,
        };
        self.store
            .set(
                &Self::challenge_key(&id),
                to_value(&pending),
                Some(CHALLENGE_TTL_SECS),
            )
            .await?;
        Ok(Started {
            id,
            poll_secret,
            number,
            expires_in: CHALLENGE_TTL_SECS,
        })
    }

    async fn pending(&self, id: &str) -> Option<Pending> {
        if !is_token(id) {
            return None;
        }
        let value = self.store.get(&Self::challenge_key(id)).await.ok()??;
        let pending: Pending = from_value(&value)?;
        let age = Time::now().timestamp() - pending.created_at;
        (age >= 0 && age.cast_unsigned() < CHALLENGE_TTL_SECS).then_some(pending)
    }

    /// What the phone shows for `id`; `None` when there is nothing to answer.
    pub async fn view(&self, id: &str) -> Option<ChallengeView> {
        let pending = self.pending(id).await?;
        let age = (Time::now().timestamp() - pending.created_at).cast_unsigned();
        Some(ChallengeView {
            id: id.to_string(),
            nonce: pending.nonce,
            ip: pending.ip,
            user_agent: pending.user_agent,
            expires_in: CHALLENGE_TTL_SECS.saturating_sub(age),
        })
    }

    /// Where the screen that started `id` stands; collects the approval when there is one.
    ///
    /// The secret is checked *before* anything is taken, so a guess cannot spend somebody else's approval.
    pub async fn redeem(&self, id: &str, poll_secret: &str) -> quench_core::Result<Redeemed> {
        if !is_token(id) || poll_secret.is_empty() || poll_secret.len() > 128 {
            return Ok(Redeemed::Unknown);
        }
        let hash = sha256_hex(poll_secret);
        if let Some(value) = self.store.get(&Self::approved_key(id)).await?
            && let Some(approved) = from_value::<Approved>(&value)
        {
            if !same(&approved.poll_hash, &hash) {
                return Ok(Redeemed::Unknown);
            }
            // Atomic: of two racing collectors only one gets the record.
            let taken = self.store.take(&Self::approved_key(id)).await?;
            return Ok(taken
                .and_then(|value| from_value::<Approved>(&value))
                .map_or(Redeemed::Unknown, |a| Redeemed::Approved {
                    username: a.username,
                    device_id: a.device_id,
                }));
        }
        if let Some(value) = self.store.get(&Self::denied_key(id)).await?
            && let Some(denied) = from_value::<Denied>(&value)
        {
            if !same(&denied.poll_hash, &hash) {
                return Ok(Redeemed::Unknown);
            }
            self.store.remove(&Self::denied_key(id)).await?;
            return Ok(Redeemed::Denied);
        }
        Ok(match self.pending(id).await {
            Some(pending) if same(&pending.poll_hash, &hash) => Redeemed::Pending,
            _ => Redeemed::Unknown,
        })
    }

    /// Answers a challenge. Order matters and is part of the security argument:
    ///
    /// 1. read (not take) the challenge, so a forged answer cannot destroy a real one;
    /// 2. check the device and the account;
    /// 3. verify the signature over the challenge's own id, nonce and Gatehouse's origin;
    /// 4. only now take the challenge, atomically - exactly one answer can win;
    /// 5. a wrong number voids it.
    pub async fn respond(
        &self,
        db: &Db,
        origin: &str,
        answer: &Respond,
    ) -> Result<(), RespondError> {
        let decision = Decision::parse(&answer.decision).ok_or(RespondError::Invalid)?;
        if !is_token(&answer.id) || !is_token(&answer.device_id) {
            return Err(RespondError::Invalid);
        }
        let number_ok = match decision {
            Decision::Approve => {
                answer.number.len() == 2 && answer.number.bytes().all(|b| b.is_ascii_digit())
            }
            Decision::Deny => answer.number.is_empty(),
        };
        let signature = decode_exact(&answer.signature, 64).ok_or(RespondError::Invalid)?;
        if !number_ok {
            return Err(RespondError::Invalid);
        }

        let pending = self
            .pending(&answer.id)
            .await
            .ok_or(RespondError::Expired)?;

        let device = db
            .repository::<DeviceRow>()
            .read(&answer.device_id)
            .await
            .map_err(|err| {
                quench_log::error!("could not read a device: {err}");
                RespondError::Internal
            })?
            .filter(DeviceRow::is_usable)
            .ok_or(RespondError::Refused)?;
        let user = realm::get(db, &device.username)
            .await
            .map_err(|_| RespondError::Refused)?;
        if !account_may_sign_in(&user) {
            return Err(RespondError::Refused);
        }

        let key = decode_exact(&device.public_key, 32).ok_or(RespondError::Refused)?;
        let message = signin_message(
            origin,
            &device.id,
            &answer.id,
            &pending.nonce,
            decision,
            &answer.number,
        );
        if !quench_crypto::ed25519::verify(&key, &message, &signature) {
            return Err(RespondError::BadSignature);
        }

        // From here on the signature is good: this is the person's own phone answering.
        let taken = self
            .store
            .take(&Self::challenge_key(&answer.id))
            .await
            .map_err(|_| RespondError::Internal)?;
        let Some(taken) = taken.and_then(|value| from_value::<Pending>(&value)) else {
            return Err(RespondError::Expired);
        };

        let result = self
            .record_decision(&answer.id, decision, &answer.number, &device, taken)
            .await;
        let mut touched = device;
        touched.last_used_at = Some(Time::now());
        if let Err(err) = db.repository::<DeviceRow>().update(&touched).await {
            quench_log::warn!("could not record the use of a device: {err}");
        }
        result
    }

    /// Stores what the one winning answer decided, where the asking screen will find it.
    async fn record_decision(
        &self,
        id: &str,
        decision: Decision,
        number: &str,
        device: &DeviceRow,
        taken: Pending,
    ) -> Result<(), RespondError> {
        let denied = |poll_hash: String| Denied { poll_hash };
        match decision {
            Decision::Approve if same(number, &taken.number) => self
                .store
                .set(
                    &Self::approved_key(id),
                    to_value(&Approved {
                        username: device.username.clone(),
                        device_id: device.id.clone(),
                        poll_hash: taken.poll_hash,
                    }),
                    Some(CHALLENGE_TTL_SECS),
                )
                .await
                .map_err(|_| RespondError::Internal),
            Decision::Deny | Decision::Approve => {
                self.store
                    .set(
                        &Self::denied_key(id),
                        to_value(&denied(taken.poll_hash)),
                        Some(CHALLENGE_TTL_SECS),
                    )
                    .await
                    .map_err(|_| RespondError::Internal)?;
                // A denial is what the person chose; a wrong number is a refusal to be told apart from it.
                match decision {
                    Decision::Deny => Ok(()),
                    Decision::Approve => Err(RespondError::WrongNumber),
                }
            }
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Enrolment
    // -----------------------------------------------------------------------------------------------------------------

    /// A one-time code for `username` (already signed in and password-checked by the caller) to carry to a phone.
    pub async fn begin_enrol(&self, username: &str, name: &str) -> quench_core::Result<String> {
        let code = random_token::<32>();
        self.store
            .set(
                &format!("enrol:{}", sha256_hex(&code)),
                to_value(&EnrolCode {
                    username: username.to_string(),
                    name: name.trim().to_string(),
                }),
                Some(ENROL_TTL_SECS),
            )
            .await?;
        Ok(code)
    }

    /// Completes an enrolment from the phone: the code, the public key, and a signature by that key over
    /// [`enrol_message`] proving the phone holds it.
    pub async fn enrol(
        &self,
        db: &Db,
        origin: &str,
        code: &str,
        public_key: &str,
        signature: &str,
    ) -> Result<DeviceRow, EnrolError> {
        if !is_token(code) || !is_token(public_key) {
            return Err(EnrolError::Invalid);
        }
        let key = decode_exact(public_key, 32).ok_or(EnrolError::Invalid)?;
        let signature = decode_exact(signature, 64).ok_or(EnrolError::Invalid)?;
        // The proof first, without spending the code: a stranger holding a sniffed code cannot burn it.
        if !quench_crypto::ed25519::verify(
            &key,
            &enrol_message(origin, code, public_key),
            &signature,
        ) {
            return Err(EnrolError::BadProof);
        }
        let record_key = format!("enrol:{}", sha256_hex(code));
        let taken = self
            .store
            .take(&record_key)
            .await
            .map_err(|_| EnrolError::Internal)?
            .and_then(|value| from_value::<EnrolCode>(&value))
            .ok_or(EnrolError::BadCode)?;

        let repo = db.repository::<DeviceRow>();
        let user = realm::get(db, &taken.username)
            .await
            .map_err(|_| EnrolError::BadCode)?;
        if user.is_disabled() {
            return Err(EnrolError::BadCode);
        }
        let existing = repo
            .find_by("username", &taken.username)
            .await
            .map_err(|_| EnrolError::Internal)?;
        if existing.iter().filter(|d| d.is_usable()).count() >= MAX_DEVICES {
            return Err(EnrolError::TooMany);
        }
        let same_key = repo
            .find_by("public_key", public_key)
            .await
            .map_err(|_| EnrolError::Internal)?;
        if !same_key.is_empty() {
            return Err(EnrolError::Duplicate);
        }
        let row = DeviceRow {
            id: random_token::<16>(),
            username: taken.username,
            name: if valid_name(&taken.name) {
                taken.name
            } else {
                "Phone".to_string()
            },
            public_key: public_key.to_string(),
            created_at: Time::now(),
            last_used_at: None,
            revoked_at: None,
        };
        repo.create(&row).await.map_err(|err| {
            quench_log::error!("could not store a device: {err}");
            EnrolError::Internal
        })?;
        Ok(row)
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Sessions a device approved, so revoking the device can end them
    // -----------------------------------------------------------------------------------------------------------------

    /// Remembers that `session_id` was approved by `device_id`, for as long as the session can live.
    pub async fn link_session(
        &self,
        device_id: &str,
        session_id: &str,
        ttl_secs: u64,
    ) -> quench_core::Result<()> {
        self.store
            .add_to_set(&format!("sessions:{device_id}"), session_id, Some(ttl_secs))
            .await?;
        Ok(())
    }

    /// The sessions `device_id` approved and that may still be live.
    pub async fn linked_sessions(&self, device_id: &str) -> quench_core::Result<Vec<String>> {
        Ok(self
            .store
            .set_members(&format!("sessions:{device_id}"))
            .await?)
    }

    pub async fn forget_sessions(&self, device_id: &str) -> quench_core::Result<()> {
        self.store.remove(&format!("sessions:{device_id}")).await?;
        Ok(())
    }
}

impl std::fmt::Debug for PhoneStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("PhoneStore { .. }")
    }
}
