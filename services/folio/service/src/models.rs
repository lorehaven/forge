//! The models the service asks. One handle, set at start-up (or by a test, to a fake); calls fail with a message that says
//! what to start when there is none.

use std::sync::{Arc, RwLock};

use forge_docs::llm::{Config, Live, Model};

static MODEL: RwLock<Option<Arc<dyn Model>>> = RwLock::new(None);

/// Puts `model` in place of whatever was there.
pub fn set(model: Arc<dyn Model>) {
    if let Ok(mut slot) = MODEL.write() {
        *slot = Some(model);
    }
}

/// The models, if they are set up.
#[must_use]
pub fn get() -> Option<Arc<dyn Model>> {
    MODEL.read().ok().and_then(|slot| slot.clone())
}

/// The models, or why there are none.
///
/// # Errors
/// When no models are set up.
pub fn require() -> Result<Arc<dyn Model>, String> {
    get().ok_or_else(|| "The language models are not set up for Folio (see GATEHOUSE_URL and CLIENT_SECRET_FOLIO_SWITCHBOARD)".to_string())
}

/// Sets up the models Switchboard runs, from the environment (`FOLIO_MODEL`, `FOLIO_EMBEDDING_MODEL`,
/// `FOLIO_VISION_MODEL`). Folio starts without them: reading and generating then fail with a message.
pub fn init_from_env() {
    match Live::from_env(
        "folio-switchboard",
        "CLIENT_SECRET_FOLIO_SWITCHBOARD",
        Config::from_env("FOLIO"),
    ) {
        Ok(live) => set(Arc::new(live)),
        Err(e) => quench_log::warn!("folio: no models: {e}"),
    }
}
