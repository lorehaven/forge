//! The phone's side of phone sign-in: the key, what it signs, and which links it will obey. No I/O.
//!
//! The rules that keep the phone safe, each pinned by a test:
//!
//! - **One server per phone.** A phone is enrolled with one Gatehouse. A sign-in link for any other origin or path is
//!   refused before anything is sent, so a hostile link cannot make the phone talk to, or sign for, another server.
//! - **Only what was shown is signed.** The signature covers the server, this phone, the challenge, its nonce, the decision
//!   and the number the person typed; none of these can be swapped after the person has confirmed.
//! - **Plain numbers.** The number is exactly two digits, and is empty for a denial.
//! - **The key never leaves.** [`Device`]'s debug text does not show the seed.

pub mod otp;

use phone_signin_wire::{
    ChallengeView, Decision, EnrolFinish, Link, Respond, enrol_message, is_token, signin_message,
    valid_name, valid_origin, valid_prefix,
};
use quench_core::base64::URL_SAFE_NO_PAD;
use quench_crypto::ed25519::SigningKey;
use quench_serde::{Deserialize, Serialize};

/// A phone that has been enrolled: where, as whom, and the key.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Device {
    /// `https://gate.example.com`: what is signed into every answer.
    pub origin: String,
    /// The path Gatehouse lives under (`/gatehouse`), empty when none.
    pub prefix: String,
    pub device_id: String,
    pub name: String,
    pub username: String,
    /// The public key, base64url, as Gatehouse stores it.
    pub public_key: String,
    /// The private key's seed, sealed by the host so that it can only be opened with the person's fingerprint (or screen
    /// lock). Nothing here can read it: the host opens it for one answer and hands over the seed (hex) just for that.
    pub sealed_seed: String,
}

impl std::fmt::Debug for Device {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Device")
            .field("origin", &self.origin)
            .field("device_id", &self.device_id)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// Why something was refused. The wording is the screen's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The link is not one of ours, or is malformed.
    NotALink,
    /// The link is for a server this phone is not enrolled with.
    OtherServer,
    /// The challenge the server showed is not the one in the link, or is malformed.
    WrongChallenge,
    /// The number is not two digits.
    BadNumber,
    /// The stored key cannot be read.
    BadKey,
}

impl Device {
    /// The base address of the service's API (`https://gate.example.com/gatehouse`).
    #[must_use]
    pub fn api(&self) -> String {
        format!("{}{}", self.origin, self.prefix)
    }

    /// The key the opened seed (hex) stands for, if it is this phone's own.
    fn key(&self, seed_hex: &str) -> Result<SigningKey, Refusal> {
        let seed: [u8; 32] = quench_core::hex::decode(seed_hex)
            .ok()
            .and_then(|b| b.try_into().ok())
            .ok_or(Refusal::BadKey)?;
        let key = SigningKey::from_seed(&seed);
        if URL_SAFE_NO_PAD.encode(key.public_key()) == self.public_key {
            Ok(key)
        } else {
            Err(Refusal::BadKey)
        }
    }

    /// Whether a sign-in link is for the server this phone belongs to. Only then does the phone fetch or answer anything.
    ///
    /// # Errors
    /// [`Refusal::NotALink`] when it does not read, [`Refusal::OtherServer`] when it names another server.
    pub fn accept_link(&self, url: &str) -> Result<String, Refusal> {
        match Link::parse(url).ok_or(Refusal::NotALink)? {
            Link::SignIn {
                origin,
                prefix,
                challenge,
            } if origin == self.origin && prefix == self.prefix => Ok(challenge),
            Link::SignIn { .. } => Err(Refusal::OtherServer),
            Link::Enrol { .. } => Err(Refusal::NotALink),
        }
    }

    /// The signed answer to the challenge the person has seen and decided on.
    ///
    /// `seed_hex` is the opened key, which must be the one this phone was enrolled with. `expected` is the id from the link; `shown` is what the server told the phone about it, which is what was on the screen.
    /// `number` is what the person typed: two digits to approve, nothing to deny.
    ///
    /// # Errors
    /// A [`Refusal`] when the challenge is not the one asked for, the number is not two digits, or the key is unreadable.
    pub fn answer(
        &self,
        seed_hex: &str,
        expected: &str,
        shown: &ChallengeView,
        decision: Decision,
        number: &str,
    ) -> Result<Respond, Refusal> {
        if shown.id != expected || !is_token(&shown.id) || !is_token(&shown.nonce) {
            return Err(Refusal::WrongChallenge);
        }
        let number = match decision {
            Decision::Approve
                if number.len() == 2 && number.bytes().all(|b| b.is_ascii_digit()) =>
            {
                number
            }
            Decision::Deny => "",
            Decision::Approve => return Err(Refusal::BadNumber),
        };
        let message = signin_message(
            &self.origin,
            &self.device_id,
            &shown.id,
            &shown.nonce,
            decision,
            number,
        );
        let signature = URL_SAFE_NO_PAD.encode(self.key(seed_hex)?.sign(&message));
        Ok(Respond {
            id: shown.id.clone(),
            device_id: self.device_id.clone(),
            decision: decision.as_str().to_string(),
            number: number.to_string(),
            signature,
        })
    }
}

/// A key made for a phone that is not enrolled yet, and what it sends to enrol.
#[derive(Debug)]
pub struct Enrolment {
    pub origin: String,
    pub prefix: String,
    /// The new key's seed (hex): to be sealed at once and not kept anywhere else.
    pub seed: String,
    /// The body to send to Gatehouse.
    pub request: EnrolFinish,
}

/// Makes a fresh key and the proof that this phone holds it, for an enrolment link.
///
/// # Errors
/// [`Refusal::NotALink`] when the link is not an enrolment link.
pub fn begin_enrolment(url: &str) -> Result<Enrolment, Refusal> {
    let Some(Link::Enrol {
        origin,
        prefix,
        code,
    }) = Link::parse(url)
    else {
        return Err(Refusal::NotALink);
    };
    Ok(enrolment_with(
        &SigningKey::generate(),
        origin,
        prefix,
        code,
    ))
}

fn enrolment_with(key: &SigningKey, origin: String, prefix: String, code: String) -> Enrolment {
    let public_key = URL_SAFE_NO_PAD.encode(key.public_key());
    let signature = URL_SAFE_NO_PAD.encode(key.sign(&enrol_message(&origin, &code, &public_key)));
    Enrolment {
        seed: seed_hex(key),
        request: EnrolFinish {
            code,
            public_key,
            signature,
        },
        origin,
        prefix,
    }
}

fn seed_hex(key: &SigningKey) -> String {
    quench_core::hex::encode(key.seed())
}

impl Enrolment {
    /// The enrolled phone, once Gatehouse has answered with its id and the account's name, and the host has sealed the seed.
    ///
    /// # Errors
    /// [`Refusal::BadKey`] when any part is not acceptable (an id that is not a token, a name that is not plain).
    pub fn finish(
        self,
        device_id: &str,
        name: &str,
        username: &str,
        sealed_seed: &str,
    ) -> Result<Device, Refusal> {
        if !is_token(device_id)
            || !valid_name(name)
            || sealed_seed.is_empty()
            || username.is_empty()
            || username.len() > 128
            || !valid_origin(&self.origin)
            || !valid_prefix(&self.prefix)
        {
            return Err(Refusal::BadKey);
        }
        Ok(Device {
            origin: self.origin,
            prefix: self.prefix,
            device_id: device_id.to_string(),
            name: name.to_string(),
            username: username.to_string(),
            public_key: self.request.public_key,
            sealed_seed: sealed_seed.to_string(),
        })
    }
}
