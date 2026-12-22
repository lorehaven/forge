//! The wire of phone sign-in: what is signed, what is sent, and the links.
//!
//! Everything signed is plain text with newline-separated fields. No field can contain a newline: identifiers are
//! [`is_token`] (URL-safe characters), the origin is configuration that is checked by [`valid_origin`], and the number is two digits.
//! So two different sets of fields can never produce the same bytes.

use quench_serde::{Deserialize, Serialize};

/// Domain separation: a signature made for signing in is never valid as an enrolment proof, nor the other way round.
pub const SIGNIN_CONTEXT: &str = "forge-phone-signin/v1";
pub const ENROL_CONTEXT: &str = "forge-phone-enrol/v1";

/// The scheme of the links in the QR codes: the phone app opens on it.
pub const SCHEME: &str = "forge-phone";

/// Longest device name.
pub const MAX_NAME_LEN: usize = 40;

/// What the person is asked to decide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Approve,
    Deny,
}

impl Decision {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Deny => "deny",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "approve" => Some(Self::Approve),
            "deny" => Some(Self::Deny),
            _ => None,
        }
    }
}

/// Whether `text` can be used as an identifier in a signed message or a cache key: URL-safe characters only.
#[must_use]
pub fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A device name: short, printable, no markup characters.
#[must_use]
pub fn valid_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= MAX_NAME_LEN
        && trimmed
            .chars()
            .all(|c| !c.is_control() && !matches!(c, '<' | '>' | '&' | '"' | '\''))
}

/// Whether `origin` is the origin of a web address (`scheme://host[:port]`, with no path, query, fragment or whitespace) over
/// `https`, or over `http` for a development host.
#[must_use]
pub fn valid_origin(origin: &str) -> bool {
    let Some((scheme, rest)) = origin.split_once("://") else {
        return false;
    };
    if !matches!(scheme, "https" | "http") || rest.is_empty() || rest.len() > 253 {
        return false;
    }
    rest.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'))
}

/// Whether `prefix` can be the path a service lives under (`/gatehouse`): empty, or slash-separated plain segments, with no
/// trailing slash.
#[must_use]
pub fn valid_prefix(prefix: &str) -> bool {
    prefix.is_empty()
        || (prefix.len() <= 64
            && prefix.starts_with('/')
            && prefix[1..].split('/').all(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
                    && s != "."
                    && s != ".."
            }))
}

/// Exactly what the phone signs to answer a sign-in challenge. `number` is empty for a denial.
#[must_use]
pub fn signin_message(
    origin: &str,
    device_id: &str,
    challenge_id: &str,
    nonce: &str,
    decision: Decision,
    number: &str,
) -> Vec<u8> {
    format!(
        "{SIGNIN_CONTEXT}\n{origin}\n{device_id}\n{challenge_id}\n{nonce}\n{}\n{number}",
        decision.as_str()
    )
    .into_bytes()
}

/// What a new phone signs to prove it holds the private half of the key it presents.
#[must_use]
pub fn enrol_message(origin: &str, code: &str, public_key: &str) -> Vec<u8> {
    format!("{ENROL_CONTEXT}\n{origin}\n{code}\n{public_key}").into_bytes()
}

/// What the phone is shown about a challenge. Not the number, not the poll secret.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChallengeView {
    pub id: String,
    pub nonce: String,
    pub ip: String,
    pub user_agent: String,
    pub expires_in: u64,
}

/// The phone's answer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Respond {
    pub id: String,
    pub device_id: String,
    pub decision: String,
    /// The two digits the person typed; empty for a denial.
    #[serde(default)]
    pub number: String,
    /// base64url Ed25519 signature of [`signin_message`].
    pub signature: String,
}

/// A new phone presenting its public key.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EnrolFinish {
    pub code: String,
    /// base64url (no padding) Ed25519 public key.
    pub public_key: String,
    /// base64url signature of [`enrol_message`].
    pub signature: String,
}

/// What a phone is told once it is enrolled.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Enrolled {
    pub device_id: String,
    pub name: String,
    pub username: String,
}

/// What a QR code (or a link) asks the phone to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// Answer this sign-in challenge on this server.
    SignIn {
        origin: String,
        /// The path the service lives under (`/gatehouse`), empty when none.
        prefix: String,
        challenge: String,
    },
    /// Add this phone to an account with this one-time code.
    Enrol {
        origin: String,
        prefix: String,
        code: String,
    },
}

impl Link {
    /// The link as the QR code carries it.
    #[must_use]
    pub fn to_url(&self) -> String {
        match self {
            Self::SignIn {
                origin,
                prefix,
                challenge,
            } => format!(
                "{SCHEME}://signin?c={challenge}&o={}&p={}",
                encode(origin),
                encode(prefix)
            ),
            Self::Enrol {
                origin,
                prefix,
                code,
            } => format!(
                "{SCHEME}://enrol?code={code}&o={}&p={}",
                encode(origin),
                encode(prefix)
            ),
        }
    }

    /// The address the QR code carries: an ordinary page of the server (`<origin><prefix>/ui/phone/open?l=<the link>`) whose button opens
    /// the link. A camera app opens a web address on any phone, but many do not open a link of another scheme.
    #[must_use]
    pub fn to_web_url(&self) -> String {
        let (Self::SignIn { origin, prefix, .. } | Self::Enrol { origin, prefix, .. }) = self;
        format!(
            "{origin}{prefix}/ui/phone/open?l={}",
            encode(&self.to_url())
        )
    }

    /// Reads what [`to_web_url`](Self::to_web_url) wrote: the link inside, which must belong to the server the address is on.
    #[must_use]
    pub fn from_web_url(url: &str) -> Option<Self> {
        let (head, inner) = url.split_once("/ui/phone/open?l=")?;
        let link = Self::parse(&decode(inner)?)?;
        let (Self::SignIn { origin, prefix, .. } | Self::Enrol { origin, prefix, .. }) = &link;
        (head == format!("{origin}{prefix}")).then_some(link)
    }

    /// Reads a link. Anything that is not exactly one of the two shapes, with a valid origin and an identifier that is a
    /// token, is nothing.
    #[must_use]
    pub fn parse(url: &str) -> Option<Self> {
        let rest = url.trim().strip_prefix(SCHEME)?.strip_prefix("://")?;
        let (kind, query) = rest.split_once('?')?;
        let mut first = None;
        let mut origin = None;
        let mut prefix = None;
        for pair in query.split('&') {
            let (name, value) = pair.split_once('=')?;
            match name {
                "c" | "code" if first.is_none() => first = Some((name, value)),
                "o" if origin.is_none() => origin = Some(decode(value)?),
                "p" if prefix.is_none() => prefix = Some(decode(value)?),
                _ => return None,
            }
        }
        let (name, value) = first?;
        let origin = origin.filter(|o| valid_origin(o))?;
        let prefix = prefix.filter(|p| valid_prefix(p))?;
        if !is_token(value) {
            return None;
        }
        match (kind, name) {
            ("signin", "c") => Some(Self::SignIn {
                origin,
                prefix,
                challenge: value.to_string(),
            }),
            ("enrol", "code") => Some(Self::Enrol {
                origin,
                prefix,
                code: value.to_string(),
            }),
            _ => None,
        }
    }
}

/// Percent-encodes every byte that is not unreserved.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push('%');
            out.push(char::from(b"0123456789ABCDEF"[usize::from(b >> 4)]));
            out.push(char::from(b"0123456789ABCDEF"[usize::from(b & 15)]));
        }
    }
    out
}

fn decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}
