//! The background work: sources waiting to be read, materials waiting to be made. Two loops, because reading is quick and
//! making is slow, and a person who has just added a document should not wait behind a quiz. Both sleep when the queue is
//! empty and wake when something is added.

use std::sync::OnceLock;
use std::time::Duration;

use tokio::sync::Notify;

use crate::store::{materials, quiz, sources};
use crate::{generate, ingest, models};

fn wake_signal() -> &'static Notify {
    static WAKE: OnceLock<Notify> = OnceLock::new();
    WAKE.get_or_init(Notify::new)
}

/// Tells the workers there is something new in a queue.
pub fn wake() {
    wake_signal().notify_waiters();
}

/// Reads the next queued source. `false` when there was none.
pub async fn read_one() -> bool {
    let pending = match sources::claim().await {
        Ok(Some(p)) => p,
        Ok(None) => return false,
        Err(e) => {
            quench_log::error!("folio: the source queue: {e}");
            return false;
        }
    };
    match ingest::read(&pending).await {
        Ok(()) => quench_log::info!("folio: read {}", pending.name),
        Err(reason) => {
            quench_log::warn!("folio: {} could not be read: {reason}", pending.name);
            if let Err(e) = sources::fail(&pending.id, &reason).await {
                quench_log::error!("folio: {e}");
            }
        }
    }
    true
}

/// Makes the next queued material. `false` when there was none.
pub async fn make_one() -> bool {
    let job = match materials::claim().await {
        Ok(Some(j)) => j,
        Ok(None) => return false,
        Err(e) => {
            quench_log::error!("folio: the material queue: {e}");
            return false;
        }
    };
    let mut progress = generate::Progress::material(job.id.clone());
    let result = match models::require() {
        Ok(model) => generate::run(model.as_ref(), &job, &mut progress).await,
        Err(e) => Err(e),
    };
    match result {
        Ok(made) => {
            quench_log::info!(
                "folio: made a {} ({} items, {} dropped)",
                job.kind,
                made.items,
                made.dropped
            );
            if let Err(e) = materials::finish(&job.id, &made).await {
                quench_log::error!("folio: {e}");
            }
        }
        Err(reason) => {
            quench_log::warn!("folio: a {} could not be made: {reason}", job.kind);
            if let Err(e) = materials::fail(&job.id, &reason).await {
                quench_log::error!("folio: {e}");
            }
        }
    }
    true
}

/// Writes the next queued exam. `false` when there was none.
pub async fn exam_one() -> bool {
    let job = match quiz::claim_exam().await {
        Ok(Some(j)) => j,
        Ok(None) => return false,
        Err(e) => {
            quench_log::error!("folio: the exam queue: {e}");
            return false;
        }
    };
    // Millisecond clock mixed with the attempt's id, so two exams started together are not alike.
    let clock = u64::try_from(quench_core::time::Time::now().timestamp_millis()).unwrap_or(1);
    let seed = job.id.bytes().fold(clock, |acc, b| {
        acc.wrapping_mul(31).wrapping_add(u64::from(b))
    });
    let mut progress = generate::Progress::exam(job.id.clone());
    let result = match models::require() {
        Ok(model) => generate::exam(model.as_ref(), &job, seed, &mut progress).await,
        Err(e) => Err(e),
    };
    let saved = match result {
        Ok(snaps) => {
            quench_log::info!("folio: wrote an exam of {} questions", snaps.len());
            quiz::fill_exam(&job.id, &snaps).await
        }
        Err(reason) => {
            quench_log::warn!("folio: an exam could not be written: {reason}");
            quiz::fail_exam(&job.id, &reason).await
        }
    };
    if let Err(e) = saved {
        quench_log::error!("folio: {e}");
    }
    true
}

async fn rest() {
    let _ = tokio::time::timeout(Duration::from_secs(5), wake_signal().notified()).await;
}

/// Starts the loops. What was in progress when the service last stopped goes back in its queue first.
pub fn spawn() {
    tokio::spawn(async {
        if let Err(e) = sources::reset_stale().await {
            quench_log::error!("folio: {e}");
        }
        loop {
            if !read_one().await {
                rest().await;
            }
        }
    });
    tokio::spawn(async {
        if let Err(e) = materials::reset_stale().await {
            quench_log::error!("folio: {e}");
        }
        // Several materials of a set are written at once (`FOLIO_MATERIAL_WORKERS`, default 2): the engine batches them.
        let workers = quench_core::env::get_or("FOLIO_MATERIAL_WORKERS", "2")
            .parse::<usize>()
            .unwrap_or(2)
            .clamp(1, 6);
        for _ in 0..workers {
            tokio::spawn(async {
                loop {
                    if !make_one().await {
                        rest().await;
                    }
                }
            });
        }
    });
    tokio::spawn(async {
        if let Err(e) = quiz::reset_stale_exams().await {
            quench_log::error!("folio: {e}");
        }
        loop {
            if !exam_one().await {
                rest().await;
            }
        }
    });
}
