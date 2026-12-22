//! The authenticator side: time-based one-time codes (RFC 6238), as other authenticator apps make them.
//!
//! No I/O: a host seals the [`Vault`] (so that only the person's fingerprint or screen lock opens it) and keeps it open
//! for as long as the codes are shown.
//!
//! What is accepted, each pinned by a test:
//!
//! - Only `otpauth://totp/...` links. Counter-based (`hotp`) links are refused: this app has nothing to count with.
//! - A secret of 10 to 64 bytes (what services hand out is 10 to 32), in base32 as shown to people: spaces, dashes,
//!   lower case and `=` padding are forgiven.
//! - SHA-1, SHA-256 or SHA-512; 6 to 8 digits; a period of 1 to 300 seconds. Anything else is refused, not guessed at.
//! - At most [`MAX_ACCOUNTS`] accounts; text of at most [`MAX_TEXT`] characters.
//! - The secret never shows in `Debug` output.

use quench_core::random;
use quench_crypto::totp::{Algorithm, hotp};
use quench_serde::{Deserialize, Serialize};

/// The most accounts the vault holds.
pub const MAX_ACCOUNTS: usize = 50;
/// The longest service name or account name, in characters.
pub const MAX_TEXT: usize = 100;

const MIN_SECRET: usize = 10;
const MAX_SECRET: usize = 64;

/// Why an account was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtpRefusal {
    /// Not an `otpauth://` link.
    NotALink,
    /// A link for something other than time-based codes.
    NotTotp,
    /// A service or account name that is empty or too long.
    BadName,
    /// The secret is missing, not base32, or of an unusual size.
    BadSecret,
    /// Digits, period or algorithm this app does not do.
    BadSetting,
    /// The vault is full.
    Full,
}

/// One account whose codes the phone shows.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Account {
    /// Identifies the account inside the vault (random; not secret).
    pub id: String,
    /// The service (`Forge`).
    pub issuer: String,
    /// The account at the service (`alice`).
    pub name: String,
    /// The secret, base32 in capitals without padding.
    secret: String,
    /// `SHA1`, `SHA256` or `SHA512`.
    algorithm: String,
    digits: u32,
    period: u64,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("id", &self.id)
            .field("issuer", &self.issuer)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let pair = text.get(i + 1..i + 3)?;
                out.push(u8::from_str_radix(pair, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn clean_text(text: &str) -> Result<String, OtpRefusal> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > MAX_TEXT || text.chars().any(char::is_control) {
        return Err(OtpRefusal::BadName);
    }
    Ok(text.to_string())
}

fn algorithm_of(name: &str) -> Option<(Algorithm, &'static str)> {
    match name.to_ascii_uppercase().as_str() {
        "SHA1" => Some((Algorithm::Sha1, "SHA1")),
        "SHA256" => Some((Algorithm::Sha256, "SHA256")),
        "SHA512" => Some((Algorithm::Sha512, "SHA512")),
        _ => None,
    }
}

/// The secret as the bytes it stands for, and in the one canonical text.
fn secret_of(text: &str) -> Result<(Vec<u8>, String), OtpRefusal> {
    let canonical: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '=')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let bytes = quench_core::base32::decode(&canonical).map_err(|_| OtpRefusal::BadSecret)?;
    if !(MIN_SECRET..=MAX_SECRET).contains(&bytes.len()) {
        return Err(OtpRefusal::BadSecret);
    }
    Ok((bytes, canonical))
}

impl Account {
    /// An account typed in by hand: SHA-1, 6 digits, 30 seconds, as nearly every service uses.
    ///
    /// # Errors
    /// [`OtpRefusal::BadName`] or [`OtpRefusal::BadSecret`].
    pub fn manual(issuer: &str, name: &str, secret: &str) -> Result<Self, OtpRefusal> {
        Self::build(issuer, name, secret, "SHA1", 6, 30)
    }

    fn build(
        issuer: &str,
        name: &str,
        secret: &str,
        algorithm: &str,
        digits: u32,
        period: u64,
    ) -> Result<Self, OtpRefusal> {
        let (_, algorithm) = algorithm_of(algorithm).ok_or(OtpRefusal::BadSetting)?;
        if !(6..=8).contains(&digits) || !(1..=300).contains(&period) {
            return Err(OtpRefusal::BadSetting);
        }
        let (_, secret) = secret_of(secret)?;
        Ok(Self {
            id: quench_core::hex::encode(random::bytes::<8>()),
            issuer: clean_text(issuer)?,
            name: clean_text(name)?,
            secret,
            algorithm: algorithm.to_string(),
            digits,
            period,
        })
    }

    /// The account an `otpauth://totp/Issuer:name?secret=...` link describes.
    ///
    /// # Errors
    /// See [`OtpRefusal`].
    pub fn from_uri(uri: &str) -> Result<Self, OtpRefusal> {
        let rest = uri
            .strip_prefix("otpauth://")
            .or_else(|| uri.strip_prefix("OTPAUTH://"))
            .ok_or(OtpRefusal::NotALink)?;
        let (kind, rest) = rest.split_once('/').ok_or(OtpRefusal::NotALink)?;
        if !kind.eq_ignore_ascii_case("totp") {
            return Err(if kind.eq_ignore_ascii_case("hotp") {
                OtpRefusal::NotTotp
            } else {
                OtpRefusal::NotALink
            });
        }
        let (label, query) = rest.split_once('?').unwrap_or((rest, ""));
        let label = percent_decode(label).ok_or(OtpRefusal::BadName)?;
        let (label_issuer, name) = match label.split_once(':') {
            Some((issuer, name)) => (issuer.trim().to_string(), name.trim().to_string()),
            None => (String::new(), label.trim().to_string()),
        };
        let (mut issuer, mut secret, mut algorithm) =
            (label_issuer, String::new(), "SHA1".to_string());
        let (mut digits, mut period) = (6u32, 30u64);
        for pair in query.split('&') {
            let Some((key, value)) = pair.split_once('=') else {
                continue;
            };
            let value = percent_decode(value).ok_or(OtpRefusal::BadSetting)?;
            match key.to_ascii_lowercase().as_str() {
                "secret" => secret = value,
                // The parameter wins over the label's prefix, as other apps do.
                "issuer" if !value.trim().is_empty() => issuer = value.trim().to_string(),
                "algorithm" => algorithm = value,
                "digits" => digits = value.parse().map_err(|_| OtpRefusal::BadSetting)?,
                "period" => period = value.parse().map_err(|_| OtpRefusal::BadSetting)?,
                _ => {}
            }
        }
        // Some services give no issuer at all: the account's name stands for them.
        if issuer.is_empty() {
            issuer.clone_from(&name);
        }
        Self::build(&issuer, &name, &secret, &algorithm, digits, period)
    }

    /// The code at a time (Unix seconds), without a space in it.
    #[must_use]
    pub fn code_at(&self, unix_seconds: u64) -> String {
        let Ok((key, _)) = secret_of(&self.secret) else {
            return String::new();
        };
        let (algorithm, _) = algorithm_of(&self.algorithm).unwrap_or((Algorithm::Sha1, "SHA1"));
        hotp(
            algorithm,
            &key,
            unix_seconds / self.period.max(1),
            self.digits,
        )
    }

    /// Seconds until the code at that time stops being the current one.
    #[must_use]
    pub fn remaining_at(&self, unix_seconds: u64) -> u64 {
        let period = self.period.max(1);
        period - unix_seconds % period
    }

    /// How long a code lives.
    #[must_use]
    pub const fn period(&self) -> u64 {
        self.period
    }
}

/// Every account the phone holds: what is sealed and opened as one piece.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Vault {
    accounts: Vec<Account>,
}

impl Vault {
    #[must_use]
    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    /// Adds an account. The same secret for the same service and name replaces the old entry (scanning twice is no
    /// harm).
    ///
    /// # Errors
    /// [`OtpRefusal::Full`] at [`MAX_ACCOUNTS`].
    pub fn add(&mut self, account: Account) -> Result<(), OtpRefusal> {
        if let Some(same) = self
            .accounts
            .iter_mut()
            .find(|a| a.issuer == account.issuer && a.name == account.name)
        {
            *same = Account {
                id: same.id.clone(),
                ..account
            };
            return Ok(());
        }
        if self.accounts.len() >= MAX_ACCOUNTS {
            return Err(OtpRefusal::Full);
        }
        self.accounts.push(account);
        Ok(())
    }

    /// Removes an account; whether there was one.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.accounts.len();
        self.accounts.retain(|a| a.id != id);
        self.accounts.len() != before
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        quench_serde::json::to_string(self)
    }

    /// The vault a sealed text held; `None` when it does not read.
    #[must_use]
    pub fn from_json(text: &str) -> Option<Self> {
        quench_serde::json::from_str(text).ok()
    }
}
