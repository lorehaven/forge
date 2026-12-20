//! The pictures on the dashboard's cards.
//!
//! Every service serves its own icon at `<its prefix>/ui/assets/favicon.png` (the picture in its browser tab), so gatehouse
//! keeps none of them: the card asks gatehouse (`/ui/assets/icons/<name>.png`), gatehouse asks the service, and the answer
//! is kept for a while. It is gatehouse that asks, not the browser, because the dashboard's content policy lets a page show
//! pictures from its own origin only, and because from inside the cluster a service is reached by a name the browser cannot.
//! A service that does not answer, or answers with something that is not a small PNG, gets a generic picture, so a card
//! never has a hole in it.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Shown for a service whose own icon could not be had.
pub const GENERIC: &[u8] = include_bytes!("../../generic-service.png");

/// Where a service serves its icon, below its path prefix.
const ICON_PATH: &str = "/ui/assets/favicon.png";
/// How long one service gets to answer.
const TIMEOUT: Duration = Duration::from_secs(3);
/// More than this is not an icon.
const MAX_BYTES: usize = 512 * 1024;
/// How long an icon is kept, and how long a failure is, so a stopped service is not asked on every page view.
const KEEP: Duration = Duration::from_secs(600);
const KEEP_FAILURE: Duration = Duration::from_secs(30);

type Entry = (Instant, Option<Vec<u8>>);

fn cache() -> &'static Mutex<HashMap<String, Entry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Entry>>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

/// The path prefix of a service, as gatehouse can reach it: `<NAME>_API_URL` (from inside the cluster) when it is set,
/// else its public address, `<NAME>_UI_URL`, without the trailing `/ui/home` or `/ui`.
#[must_use]
pub fn base_url(service: &str) -> Option<String> {
    let prefix = service.to_ascii_uppercase().replace('-', "_");
    let internal = quench_core::env::get_or(format!("{prefix}_API_URL"), "");
    let internal = internal.trim().trim_end_matches('/');
    if internal.is_empty() {
        crate::clients::redirect_base_url(service)
    } else {
        Some(internal.to_string())
    }
}

/// Whether `bytes` is a PNG of a size an icon can be.
#[must_use]
pub fn is_icon(bytes: &[u8]) -> bool {
    bytes.len() <= MAX_BYTES && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}

async fn ask(base: &str) -> Option<Vec<u8>> {
    let http = quench_client::transport::Client::builder()
        .timeout(TIMEOUT)
        .danger_accept_invalid_certs(!quench_core::env::is_or("DIRECTORY_TLS_VERIFY", true))
        .build()
        .ok()?;
    let response = http.get(format!("{base}{ICON_PATH}")).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let bytes = response.bytes().await.ok()?.to_vec();
    is_icon(&bytes).then_some(bytes)
}

/// The icon `service` serves, or none when it is not configured, does not answer or answers with something else.
pub async fn fetch(service: &str) -> Option<Vec<u8>> {
    let known = {
        let cache = cache().lock().ok();
        cache.and_then(|cache| {
            cache.get(service).and_then(|(at, icon)| {
                let keep = if icon.is_some() { KEEP } else { KEEP_FAILURE };
                (at.elapsed() < keep).then(|| icon.clone())
            })
        })
    };
    if let Some(known) = known {
        return known;
    }
    let icon = match base_url(service) {
        Some(base) => ask(&base).await,
        None => None,
    };
    if let Ok(mut cache) = cache().lock() {
        cache.insert(service.to_string(), (Instant::now(), icon.clone()));
    }
    icon
}
