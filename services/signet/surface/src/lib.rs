//! The phone's program: what it keeps, and what it says to Gatehouse. The window is `main.rs`.
//!
//! Network calls are blocking and are made on a worker thread by `main.rs`; everything here is plain functions, so what a
//! status code means to the person is tested without a network.

use forge_appdir::AppDir;
use phone_signin_wire::{ChallengeView, EnrolFinish, Enrolled, Respond};
use quench_serde::json;
use signet_app::i18n::Say;
use signet_core::Device;
use signet_core::otp::OtpRefusal;

const FILE: &str = "device.json";
const VAULT: &str = "vault.sealed";

/// What the phone keeps: the one account it signs in to. The key inside is sealed (see `Device::sealed_seed`).
#[derive(Debug, Clone)]
pub struct Store {
    dir: AppDir,
}

impl Store {
    #[must_use]
    pub fn standard() -> Self {
        Self {
            dir: AppDir::standard("signet"),
        }
    }

    #[must_use]
    pub fn at(dir: impl Into<std::path::PathBuf>) -> Self {
        Self {
            dir: AppDir::new(dir),
        }
    }

    /// The enrolled phone, if any (a file that does not read is as good as none).
    #[must_use]
    pub fn load(&self) -> Option<Device> {
        let text = std::fs::read_to_string(self.dir.file(FILE)).ok()?;
        json::from_str(&text).ok()
    }

    pub fn save(&self, device: &Device) {
        self.dir.write(FILE, &json::to_string(device), true);
    }

    pub fn forget(&self) {
        let _ = std::fs::remove_file(self.dir.file(FILE));
    }

    /// The sealed authenticator vault, as the host sealed it (only the person's fingerprint or screen lock opens it).
    #[must_use]
    pub fn load_vault(&self) -> Option<String> {
        let text = std::fs::read_to_string(self.dir.file(VAULT)).ok()?;
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_string())
    }

    pub fn save_vault(&self, sealed: &str) {
        self.dir.write(VAULT, sealed, true);
    }
}

/// What the person is told when an account is refused.
#[must_use]
pub const fn refused(why: OtpRefusal) -> &'static str {
    match why {
        OtpRefusal::NotALink | OtpRefusal::NotTotp => "m_not_otp_link",
        OtpRefusal::BadName => "m_bad_account",
        OtpRefusal::BadSecret => "m_bad_secret",
        OtpRefusal::BadSetting => "m_bad_setting",
        OtpRefusal::Full => "m_vault_full",
    }
}

/// What the server said to an answer: what happened, for the screens to put in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done(Say),
    Failed(Say),
}

const fn failed(key: &'static str) -> Outcome {
    Outcome::Failed(Say::new(key))
}

/// What the person is told for a status code of the answer call.
#[must_use]
pub const fn answered(status: u16, approved: bool) -> Outcome {
    match status {
        204 if approved => Outcome::Done(Say::new("m_approved")),
        204 => Outcome::Done(Say::new("m_refused")),
        409 => failed("m_wrong_number"),
        404 => failed("m_expired"),
        403 => failed("m_not_allowed"),
        401 => failed("m_bad_signature"),
        429 => failed("m_too_many"),
        _ => failed("m_answer_failed"),
    }
}

/// What the person is told for a status code of the enrolment call.
#[must_use]
pub const fn enrolled(status: u16) -> Outcome {
    match status {
        201 => Outcome::Done(Say::new("m_enrolled")),
        404 => failed("m_code_expired"),
        409 => failed("m_phone_limit"),
        401 | 400 => failed("m_enrol_refused"),
        429 => failed("m_too_many"),
        _ => failed("m_enrol_failed"),
    }
}

fn url(device_api: &str, path: &str) -> String {
    format!("{device_api}{path}")
}

fn network(e: impl std::fmt::Display) -> Say {
    Say::with("m_unreachable", e.to_string())
}

/// Asks the server what the sign-in is: who asks, from where, and its nonce.
///
/// # Errors
/// What went wrong, for the screens to put in words.
pub fn fetch_view(api: &str, id: &str) -> Result<ChallengeView, Say> {
    let response = gatehouse_client::client()
        .get(url(api, &format!("/api/v1/auth/phone/challenges/{id}")))
        .send()
        .map_err(network)?;
    match response.status().as_u16() {
        200 => {
            json::from_str(&response.text().map_err(network)?).map_err(|_| Say::new("m_unreadable"))
        }
        404 => Err(Say::new("m_expired")),
        429 => Err(Say::new("m_too_many")),
        _ => Err(Say::new("m_view_failed")),
    }
}

/// Sends the signed answer.
#[must_use]
pub fn send_answer(api: &str, answer: &Respond) -> Outcome {
    let approved = answer.decision == "approve";
    match gatehouse_client::client()
        .post(url(api, "/api/v1/auth/phone/respond"))
        .json(answer)
        .send()
    {
        Ok(response) => answered(response.status().as_u16(), approved),
        Err(e) => Outcome::Failed(network(e)),
    }
}

/// Presents the new key.
///
/// # Errors
/// What went wrong, for the screens to put in words.
pub fn send_enrolment(api: &str, request: &EnrolFinish) -> Result<Enrolled, Say> {
    let response = gatehouse_client::client()
        .post(url(api, "/api/v1/phone/enrol"))
        .json(request)
        .send()
        .map_err(network)?;
    match enrolled(response.status().as_u16()) {
        Outcome::Done(_) => {
            json::from_str(&response.text().map_err(network)?).map_err(|_| Say::new("m_unreadable"))
        }
        Outcome::Failed(why) => Err(why),
    }
}
