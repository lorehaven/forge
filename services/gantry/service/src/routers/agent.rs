//! What pulley agents call (see `pulley-wire`): send a report, wait for work, say how a command goes.
//!
//! Outside `/api/v1`, so the realm's login does not apply: an agent has no person's token, it has its device's key
//! (`Authorization: Bearer pdk_...`), and the key alone says which device is calling. Every call marks the device seen.

use crate::domain::pulley::{Pulley, hash_key, new_key};
use crate::routers::api::{ApiError, json_error};
use pulley_wire::{CommandUpdate, Enroll, Enrolled, Report};
use quench_core::async_trait;
use quench_core::time::Time;
use quench_http::prelude::{
    FromRequest, HttpError, Inject, Json, Path, Query, Request, Response, get, http::StatusCode,
    post,
};
use quench_serde::Deserialize;
use std::time::Duration;

/// How long after it was handed out a command the device no longer lists as running counts as lost.
pub const LOST_AFTER_SECS: i64 = 60;

/// How long after it was handed out a command the device never said it took is handed out again.
pub const UNTAKEN_AFTER_SECS: i64 = 30;

/// The device key the call carries, if it carries one that looks like one.
#[derive(Debug)]
pub struct DeviceKey(pub Option<String>);

#[async_trait]
impl FromRequest for DeviceKey {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        let key = req
            .headers()
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .map(str::trim)
            .filter(|key| pulley_wire::is_key(key))
            .map(str::to_string);
        Ok(Self(key))
    }
}

fn refused() -> Response {
    json_error(
        StatusCode::UNAUTHORIZED,
        "this device key is not known: the device was removed or given a new key",
    )
}

/// The device a call is from, marked seen; `None` when the key is missing or not known.
async fn caller(pulley: &Pulley, key: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(key) = key else {
        return Ok(None);
    };
    Ok(pulley.devices.contact(&hash_key(key)).await?)
}

#[post("/agent/v1/pulley/report")]
pub async fn report(
    Inject(pulley): Inject<Pulley>,
    DeviceKey(key): DeviceKey,
    Json(report): Json<Report>,
) -> Result<Response, ApiError> {
    let Some(id) = caller(&pulley, key.as_deref()).await? else {
        return Ok(refused());
    };
    pulley.devices.report(&id, &report).await?;
    // A command handed out a while ago that the device no longer says it runs was cut off. The minute's grace covers one
    // taken just now, before the device's next report could list it.
    let before = Time::from_unix(Time::now().timestamp() - LOST_AFTER_SECS);
    let lost = pulley.commands.lose(&id, &report.running, before).await?;
    if lost > 0 {
        quench_log::warn!("pulley: {id} lost {lost} command(s)");
    }
    Ok(Response::new(StatusCode::NO_CONTENT))
}

#[derive(Debug, Deserialize)]
pub struct Wait {
    /// Seconds to hold the call open, at most; the service's own limit applies.
    #[serde(default)]
    pub wait: Option<u64>,
}

fn command(command: &pulley_wire::Command) -> Response {
    Response::json(StatusCode::OK, command)
        .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

/// The device's oldest waiting command (`200`, a `pulley_wire::Command`), or `204` when the wait is over with nothing.
///
/// A command queued while the call is held open is handed out at once. Waiting this way is also how a device with
/// nothing to do keeps in touch.
#[get("/agent/v1/pulley/next")]
pub async fn next(
    Inject(pulley): Inject<Pulley>,
    DeviceKey(key): DeviceKey,
    Query(wait): Query<Wait>,
) -> Result<Response, ApiError> {
    let Some(id) = caller(&pulley, key.as_deref()).await? else {
        return Ok(refused());
    };
    let running = pulley
        .devices
        .get(&id)
        .await?
        .and_then(|device| device.report)
        .map(|report| report.running)
        .unwrap_or_default();
    let before = Time::from_unix(Time::now().timestamp() - UNTAKEN_AFTER_SECS);
    let again = pulley.commands.requeue(&id, &running, before).await?;
    if again > 0 {
        quench_log::warn!("pulley: {id} never took {again} command(s); they wait again");
    }
    let wait = wait
        .wait
        .map_or(pulley.max_wait, Duration::from_secs)
        .min(pulley.max_wait);
    let until = tokio::time::Instant::now() + wait;
    loop {
        // Listen before looking, so a command queued between the look and the wait is not missed.
        let queued = pulley.wake.notified();
        tokio::pin!(queued);
        queued.as_mut().enable();
        if let Some(row) = pulley.commands.claim(&id).await? {
            quench_log::info!("pulley: {id} took {} ({})", row.id, row.command.kind);
            return Ok(command(&row.command));
        }
        if tokio::time::timeout_at(until, queued).await.is_err() {
            return Ok(Response::new(StatusCode::NO_CONTENT));
        }
    }
}

/// Output of a command the device runs, and how it ended: `204`. `410` when the command is not the device's or is over
/// (it was marked lost meanwhile): the device stops sending.
#[post("/agent/v1/pulley/commands/{id}")]
pub async fn progress(
    Path(command): Path<String>,
    Inject(pulley): Inject<Pulley>,
    DeviceKey(key): DeviceKey,
    Json(update): Json<CommandUpdate>,
) -> Result<Response, ApiError> {
    let Some(id) = caller(&pulley, key.as_deref()).await? else {
        return Ok(refused());
    };
    if pulley.commands.progress(&id, &command, &update).await? {
        if let Some(state) = update.state.as_deref().filter(|s| *s != "running") {
            quench_log::info!("pulley: {id} {command} {state}");
        }
        Ok(Response::new(StatusCode::NO_CONTENT))
    } else {
        Ok(json_error(
            StatusCode::GONE,
            "this command is not running on this device",
        ))
    }
}

/// A device trades its one-time code for a key of its own (`pulley agent enroll`).
///
/// No key is needed: the code is the credential, it works once and for 15 minutes, and wrong ones are limited ([`Pulley::may_try_enroll`]). `200` with
/// `Enrolled`; `404` for a code that is wrong, used or expired; `429` after too many wrong ones.
#[post("/agent/v1/pulley/enroll")]
pub async fn enroll(
    Inject(pulley): Inject<Pulley>,
    Json(body): Json<Enroll>,
) -> Result<Response, ApiError> {
    if !pulley.may_try_enroll() {
        return Ok(json_error(
            StatusCode::TOO_MANY_REQUESTS,
            "too many wrong enrollment codes: wait a minute",
        ));
    }
    let known = match pulley_wire::normalize_code(&body.code) {
        Some(code) => {
            let key = new_key();
            pulley
                .devices
                .enroll(&hash_key(&code), &hash_key(&key))
                .await?
                .map(|device| Enrolled { device, key })
        }
        None => None,
    };
    let Some(enrolled) = known else {
        pulley.missed_enroll();
        return Ok(json_error(
            StatusCode::NOT_FOUND,
            "this enrollment code is wrong, used or expired: get a new one with New key in Gantry",
        ));
    };
    quench_log::info!("pulley: device {} enrolled", enrolled.device);
    Ok(Response::json(StatusCode::OK, &enrolled)
        .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR)))
}

pub fn register_routes() {
    let _ = enroll as fn(_, _) -> _;
    let _ = report as fn(_, _, _) -> _;
    let _ = next as fn(_, _, _) -> _;
    let _ = progress as fn(_, _, _, _) -> _;
}
