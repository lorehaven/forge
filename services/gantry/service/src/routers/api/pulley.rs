//! The Pulley section's API, for the page: the devices, adding one (and its key), a new key, removing one; the commands
//! given to a device, giving one, cancelling one.
//!
//! Looking needs `read`; adding, re-keying, removing and giving commands need `deploy`, because a device's key is what lets
//! a machine speak for it, and a command changes what the device does. The device has the last word: it refuses what its
//! own settings do not allow (`pulley_wire::Allow`), and the page offers only what it allows. The agents' own calls are elsewhere (`routers::agent`): they carry a device key, not a person's token.

use crate::domain::pulley::{Device, Pulley, hash_key, new_code, new_key};
use crate::domain::pulley_commands::{CommandRow, tail};
use crate::routers::api::{ApiError, OptionalClaims, actor, authz, json_error};
use gantry_core::{NewDevice, PulleyCommand, PulleyDevice};
use pulley_wire::{Command, Report, kinds};
use quench_auth::domain::jwt::JwtConfig;
use quench_core::async_trait;
use quench_core::time::Time;
use quench_http::prelude::{
    FromRequest, HttpError, Inject, Json, Path, Request, Response, delete, get, http::StatusCode,
    post,
};
use quench_serde::Deserialize;

fn json<T: quench_serde::Serialize>(status: StatusCode, value: &T) -> Response {
    Response::json(status, value)
        .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

/// A device as the page sees it, as of `now`. In a list the configuration files keep their hashes but not their text.
#[must_use]
pub fn view(device: Device, now: Time, with_text: bool) -> PulleyDevice {
    let online = device.online(now);
    let silent_secs = device.silent_for(now);
    let reported_secs = device
        .reported_at
        .map(|at| (now.timestamp() - at.timestamp()).max(0));
    let mut report = device.report;
    if !with_text && let Some(report) = report.as_mut() {
        for file in &mut report.configs {
            file.content = None;
        }
    }
    PulleyDevice {
        id: device.id,
        online,
        silent_secs,
        reported_secs,
        created_by: device.created_by,
        created_at: device.created_at.to_rfc3339(),
        report,
        enroll_secs: device
            .enroll_until
            .map(|until| until.timestamp() - now.timestamp())
            .filter(|secs| *secs > 0),
    }
}

#[get("/api/v1/pulley/devices")]
pub async fn list(
    Inject(pulley): Inject<Pulley>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !authz::can(claims.as_ref(), &config, "read") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no read access"));
    }
    let now = Time::now();
    let devices: Vec<PulleyDevice> = pulley
        .devices
        .list()
        .await?
        .into_iter()
        .map(|device| view(device, now, false))
        .collect();
    Ok(json(StatusCode::OK, &devices))
}

#[get("/api/v1/pulley/devices/{id}")]
pub async fn read(
    Path(id): Path<String>,
    Inject(pulley): Inject<Pulley>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !authz::can(claims.as_ref(), &config, "read") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no read access"));
    }
    Ok(pulley.devices.get(&id).await?.map_or_else(
        || json_error(StatusCode::NOT_FOUND, "no such device"),
        |device| json(StatusCode::OK, &view(device, Time::now(), true)),
    ))
}

/// Where the caller reached Gantry (`https://ennor.ddns.net`), from the proxy's `X-Forwarded-Proto` and the `Host`: a new
/// device is told to call the same place. Empty when there is no `Host`.
#[derive(Debug)]
pub struct Origin(pub String);

#[async_trait]
impl FromRequest for Origin {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        let header = |name: &str| {
            req.headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(|value| {
                    value
                        .split(',')
                        .next()
                        .unwrap_or_default()
                        .trim()
                        .to_string()
                })
                .filter(|value| !value.is_empty())
        };
        let origin = header("host").map_or_else(String::new, |host| {
            let scheme = header("x-forwarded-proto")
                .filter(|scheme| scheme == "https" || scheme == "http")
                .unwrap_or_else(|| "http".to_string());
            format!("{scheme}://{host}")
        });
        Ok(Self(origin))
    }
}

#[derive(Debug, Deserialize)]
pub struct AddDevice {
    pub id: String,
}

#[post("/api/v1/pulley/devices")]
pub async fn add(
    Inject(pulley): Inject<Pulley>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
    Origin(origin): Origin,
    Json(body): Json<AddDevice>,
) -> Result<Response, ApiError> {
    if !authz::can(claims.as_ref(), &config, "deploy") {
        return Ok(json_error(
            StatusCode::FORBIDDEN,
            "adding a device needs deploy access",
        ));
    }
    let id = body.id.trim().to_string();
    if !pulley_wire::is_device_id(&id) {
        return Ok(json_error(
            StatusCode::BAD_REQUEST,
            "a device name is 1 to 63 lowercase letters, digits and dashes, starting with a letter or digit",
        ));
    }
    let (key, code) = (new_key(), new_code());
    if !pulley
        .devices
        .add(
            &id,
            &hash_key(&key),
            &hash_key(&code),
            &actor(claims.as_ref()),
        )
        .await?
    {
        return Ok(json_error(
            StatusCode::CONFLICT,
            "there is already a device of that name",
        ));
    }
    quench_log::info!("pulley: device {id} added by {}", actor(claims.as_ref()));
    let server = format!("{origin}{}", pulley.base_path);
    let code = pulley_wire::show_code(&code);
    Ok(json(
        StatusCode::CREATED,
        &NewDevice {
            id,
            key,
            server,
            code,
        },
    ))
}

/// A new key for a device whose key was lost or leaked: the old one stops working at once.
#[post("/api/v1/pulley/devices/{id}/key")]
pub async fn rekey(
    Path(id): Path<String>,
    Inject(pulley): Inject<Pulley>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
    Origin(origin): Origin,
) -> Result<Response, ApiError> {
    if !authz::can(claims.as_ref(), &config, "deploy") {
        return Ok(json_error(
            StatusCode::FORBIDDEN,
            "a new key needs deploy access",
        ));
    }
    let (key, code) = (new_key(), new_code());
    if !pulley
        .devices
        .rekey(&id, &hash_key(&key), &hash_key(&code))
        .await?
    {
        return Ok(json_error(StatusCode::NOT_FOUND, "no such device"));
    }
    quench_log::info!(
        "pulley: device {id} given a new key by {}",
        actor(claims.as_ref())
    );
    let server = format!("{origin}{}", pulley.base_path);
    let code = pulley_wire::show_code(&code);
    Ok(json(
        StatusCode::OK,
        &NewDevice {
            id,
            key,
            server,
            code,
        },
    ))
}

#[delete("/api/v1/pulley/devices/{id}")]
pub async fn remove(
    Path(id): Path<String>,
    Inject(pulley): Inject<Pulley>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !authz::can(claims.as_ref(), &config, "deploy") {
        return Ok(json_error(
            StatusCode::FORBIDDEN,
            "removing a device needs deploy access",
        ));
    }
    if !pulley.devices.remove(&id).await? {
        return Ok(json_error(StatusCode::NOT_FOUND, "no such device"));
    }
    pulley.commands.forget(&id).await?;
    quench_log::info!("pulley: device {id} removed by {}", actor(claims.as_ref()));
    Ok(Response::new(StatusCode::NO_CONTENT))
}

/// How much of a command's output a list carries: the end, which is where a failure shows.
pub const LIST_OUTPUT_BYTES: usize = 4096;

/// How many of a device's commands its page lists.
pub const RECENT_COMMANDS: i64 = 20;

/// A command as the page sees it, as of `now`; `whole` keeps all its output, a list only the end.
#[must_use]
pub fn command_view(row: CommandRow, now: Time, whole: bool) -> PulleyCommand {
    let kept = if whole {
        row.output.as_str()
    } else {
        tail(&row.output, LIST_OUTPUT_BYTES)
    };
    let truncated = kept.len() < row.output.len();
    let output = kept.to_string();
    PulleyCommand {
        id: row.id,
        device: row.device,
        kind: row.command.kind,
        job: row.command.job,
        name: row.command.name,
        deletes: row.command.content.is_none(),
        state: row.state,
        output,
        truncated,
        error: row.error,
        requested_by: row.requested_by,
        created_at: row.created_at.to_rfc3339(),
        age_secs: (now.timestamp() - row.created_at.timestamp()).max(0),
    }
}

#[get("/api/v1/pulley/devices/{id}/commands")]
pub async fn commands(
    Path(id): Path<String>,
    Inject(pulley): Inject<Pulley>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !authz::can(claims.as_ref(), &config, "read") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no read access"));
    }
    let now = Time::now();
    let rows: Vec<PulleyCommand> = pulley
        .commands
        .recent(&id, RECENT_COMMANDS)
        .await?
        .into_iter()
        .map(|row| command_view(row, now, false))
        .collect();
    Ok(json(StatusCode::OK, &rows))
}

#[get("/api/v1/pulley/commands/{id}")]
pub async fn command(
    Path(id): Path<String>,
    Inject(pulley): Inject<Pulley>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !authz::can(claims.as_ref(), &config, "read") {
        return Ok(json_error(StatusCode::FORBIDDEN, "no read access"));
    }
    Ok(pulley.commands.get(&id).await?.map_or_else(
        || json_error(StatusCode::NOT_FOUND, "no such command"),
        |row| json(StatusCode::OK, &command_view(row, Time::now(), true)),
    ))
}

/// What a person asks a device to do.
#[derive(Debug, Deserialize)]
pub struct GiveCommand {
    pub kind: String,
    #[serde(default)]
    pub job: String,
    #[serde(default)]
    pub name: String,
    /// The new text of the file; absent deletes it.
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub base_sha256: String,
}

/// Why `body` cannot be given to a device that last reported `report`, or `None` when it can. Without a report nothing
/// is known of what the device allows, so nothing is given.
#[must_use]
pub fn refusal(body: &GiveCommand, report: Option<&Report>) -> Option<&'static str> {
    if !kinds::ALL.contains(&body.kind.as_str()) {
        return Some("unknown kind of command");
    }
    let Some(report) = report else {
        return Some("the device has not reported yet, so what it allows is not known");
    };
    let writes = body.kind == kinds::WRITE_CONFIG;
    if writes && !report.allow.config {
        return Some(
            "the device does not allow its configuration to be changed from Gantry ([allow] config in its agent.toml)",
        );
    }
    if body.kind == kinds::UPDATE {
        return (!report.allow.update).then_some(
            "the device does not allow updates from Gantry ([allow] update in its agent.toml)",
        );
    }
    if !writes && !report.allow.run {
        return Some(
            "the device does not allow commands from Gantry ([allow] run in its agent.toml)",
        );
    }
    if writes {
        if !pulley_wire::is_config_name(&body.name) {
            return Some("a configuration file name is a plain name ending in .toml");
        }
        if body
            .content
            .as_ref()
            .is_some_and(|text| text.len() as u64 > pulley_wire::MAX_CONFIG_BYTES)
        {
            return Some("the file is larger than 64 KiB");
        }
        return None;
    }
    let names_a_job = report.jobs.iter().any(|job| job.id == body.job);
    match body.kind.as_str() {
        kinds::RUN if !(names_a_job || body.job == "all") => Some("the device has no such job"),
        kinds::DRY_RUN if !names_a_job => Some("the device has no such job"),
        _ => None,
    }
}

#[post("/api/v1/pulley/devices/{id}/commands")]
pub async fn give(
    Path(id): Path<String>,
    Inject(pulley): Inject<Pulley>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
    Json(body): Json<GiveCommand>,
) -> Result<Response, ApiError> {
    if !authz::can(claims.as_ref(), &config, "deploy") {
        return Ok(json_error(
            StatusCode::FORBIDDEN,
            "giving a device commands needs deploy access",
        ));
    }
    let Some(device) = pulley.devices.get(&id).await? else {
        return Ok(json_error(StatusCode::NOT_FOUND, "no such device"));
    };
    if let Some(why) = refusal(&body, device.report.as_ref()) {
        return Ok(json_error(StatusCode::BAD_REQUEST, why));
    }
    let writes = body.kind == kinds::WRITE_CONFIG;
    let about_a_job = matches!(body.kind.as_str(), kinds::RUN | kinds::DRY_RUN);
    let command = Command {
        id: String::new(),
        kind: body.kind,
        job: if about_a_job { body.job } else { String::new() },
        name: if writes { body.name } else { String::new() },
        content: if writes { body.content } else { None },
        base_sha256: if writes {
            body.base_sha256
        } else {
            String::new()
        },
    };
    let by = actor(claims.as_ref());
    let row = pulley.commands.queue(&id, command, &by).await?;
    quench_log::info!("pulley: {by} gave {id} {} ({})", row.id, row.command.kind);
    pulley.wake.notify_waiters();
    Ok(json(
        StatusCode::CREATED,
        &command_view(row, Time::now(), true),
    ))
}

/// Cancels a command the device has not collected yet: `204`, or `409` once it has.
#[post("/api/v1/pulley/commands/{id}/cancel")]
pub async fn cancel(
    Path(id): Path<String>,
    Inject(pulley): Inject<Pulley>,
    OptionalClaims(claims): OptionalClaims,
    Inject(config): Inject<JwtConfig>,
) -> Result<Response, ApiError> {
    if !authz::can(claims.as_ref(), &config, "deploy") {
        return Ok(json_error(
            StatusCode::FORBIDDEN,
            "cancelling a command needs deploy access",
        ));
    }
    if pulley.commands.cancel(&id).await? {
        Ok(Response::new(StatusCode::NO_CONTENT))
    } else {
        Ok(json_error(
            StatusCode::CONFLICT,
            "the device already took this command, or it is over",
        ))
    }
}

pub fn register_routes() {
    let _ = list as fn(_, _, _) -> _;
    let _ = read as fn(_, _, _, _) -> _;
    let _ = add as fn(_, _, _, _, _) -> _;
    let _ = rekey as fn(_, _, _, _, _) -> _;
    let _ = remove as fn(_, _, _, _) -> _;
    let _ = commands as fn(_, _, _, _) -> _;
    let _ = command as fn(_, _, _, _) -> _;
    let _ = give as fn(_, _, _, _, _) -> _;
    let _ = cancel as fn(_, _, _, _) -> _;
}
