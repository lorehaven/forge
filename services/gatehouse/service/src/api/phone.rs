//! Signing in with a phone: the HTTP side of [`crate::phone`].
//!
//! Public routes (they carry no credential; each is bounded by rate limits and by what it can reveal):
//!
//! - `POST /api/v1/auth/phone/start`: a screen asks for a challenge and gets its id, the number to show, and the secret only it
//!   will ever hold.
//! - `GET /api/v1/auth/phone/challenges/{id}`: what the phone shows (who asks); never the number or the secret.
//! - `POST /api/v1/auth/phone/respond`: the phone's signed answer.
//! - `POST /api/v1/auth/phone/redeem` (tokens, for apps) and `POST /ui/login/phone/redeem` (cookies, for browsers): the
//!   asking screen collects its session. Needs the secret.
//! - `POST /api/v1/phone/enrol`: a phone presents the enrolment code, its public key and proof it holds the key.
//!
//! Signed-in routes: `POST /api/v1/me/devices/enrol` (needs a session *and the password again*), `GET /api/v1/me/devices`,
//! `DELETE /api/v1/me/devices/{id}`.

use crate::api::auth::{
    TokenResponse, client_ttl_secs, issue_client_token_pair, issue_token_pair, valid_client,
};
use crate::api::users::SubjectClaims;
use crate::audit;
use crate::email::{Mail, Sender};
use crate::links::PublicBase;
use crate::notices;
use crate::phone::{
    DeviceRow, ENROL_TTL_SECS, EnrolError, MAX_DEVICES, PhoneStore, Redeemed, Respond,
    RespondError, account_may_sign_in, valid_name,
};
use crate::ratelimit::{ClientIp, RateLimiter, Verdict, policy};
use crate::realm;
use crate::ui::common::ui_path;
pub use phone_signin_wire::{EnrolFinish, Enrolled};
use quench_auth::domain::auth::User;
use quench_auth::domain::jwt::JwtConfig;
use quench_auth::domain::realm as auth_realm;
use quench_auth::domain::session::SessionDb;
use quench_auth::http::routers::ui::pages::auth::validated_redirect;
use quench_core::async_trait;
use quench_core::time::Time;
use quench_db::prelude::{Crud, Db};
use quench_http::http::StatusCode;
use quench_http::prelude::{
    FromRequest, HttpError, Inject, Json, Path, Request, Response, delete, get, post,
};
use quench_serde::{Deserialize, Serialize};
use std::sync::Arc;

fn json(status: StatusCode, value: &impl Serialize) -> Response {
    Response::json(status, value)
        .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

fn problem(status: StatusCode, message: &str) -> Response {
    json(status, &quench_serde::json!({ "error": message }))
}

/// 429 with the time to wait.
fn too_many(retry_after_secs: u64) -> Response {
    problem(StatusCode::TOO_MANY_REQUESTS, "too_many_attempts")
        .header("Retry-After", retry_after_secs.to_string())
}

fn limited(verdict: Verdict) -> Option<Response> {
    match verdict {
        Verdict::Allowed => None,
        Verdict::Limited { retry_after_secs } => Some(too_many(retry_after_secs)),
    }
}

/// The browser's `User-Agent`, for the phone to show. Empty when there is none.
#[derive(Debug)]
pub struct UserAgent(pub String);

#[async_trait]
impl FromRequest for UserAgent {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        Ok(Self(
            req.header("user-agent").unwrap_or_default().to_string(),
        ))
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The screen that wants to sign in
// ---------------------------------------------------------------------------------------------------------------------

/// The path this service lives under (`/gatehouse`), empty when it has none: what the phone adds to the origin.
fn service_prefix() -> String {
    ui_path("")
        .strip_suffix("/ui")
        .unwrap_or_default()
        .to_string()
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StartResponse {
    pub id: String,
    pub poll_secret: String,
    pub number: String,
    pub expires_in: u64,
    /// What the QR code carries: the phone app opens on it.
    pub link: String,
    /// The same link as an inline SVG QR code.
    pub qr: String,
}

#[post("/api/v1/auth/phone/start")]
pub async fn start(
    ip: ClientIp,
    UserAgent(agent): UserAgent,
    Inject(store): Inject<PhoneStore>,
    Inject(limiter): Inject<RateLimiter>,
    Inject(base): Inject<PublicBase>,
) -> Response {
    if let Some(refusal) = limited(
        limiter
            .check("phone-start", &ip.0, policy::PHONE_START_IP)
            .await,
    ) {
        return refusal;
    }
    let started = match store.start(&ip.0, &agent).await {
        Ok(started) => started,
        Err(err) => {
            quench_log::error!("could not open a phone challenge: {err}");
            return Response::new(StatusCode::INTERNAL_SERVER_ERROR);
        }
    };
    let wire = phone_signin_wire::Link::SignIn {
        origin: base.as_str().to_string(),
        prefix: service_prefix(),
        challenge: started.id.clone(),
    };
    let link = wire.to_url();
    // The code opens a page of this server, whose button opens the link (see `Link::to_web_url`).
    let qr = crate::mfa::provisioning_qr_data_uri(&wire.to_web_url()).unwrap_or_default();
    json(
        StatusCode::CREATED,
        &StartResponse {
            id: started.id,
            poll_secret: started.poll_secret,
            number: started.number,
            expires_in: started.expires_in,
            link,
            qr,
        },
    )
}

// ---------------------------------------------------------------------------------------------------------------------
// The phone
// ---------------------------------------------------------------------------------------------------------------------

#[get("/api/v1/auth/phone/challenges/{id}")]
pub async fn challenge(
    ip: ClientIp,
    Path(id): Path<String>,
    Inject(store): Inject<PhoneStore>,
    Inject(limiter): Inject<RateLimiter>,
) -> Response {
    if let Some(refusal) = limited(
        limiter
            .check("phone-look", &ip.0, policy::PHONE_LOOK_IP)
            .await,
    ) {
        return refusal;
    }
    store.view(&id).await.map_or_else(
        || problem(StatusCode::NOT_FOUND, "gone"),
        |view| json(StatusCode::OK, &view),
    )
}

#[post("/api/v1/auth/phone/respond")]
pub async fn respond(
    ip: ClientIp,
    Json(answer): Json<Respond>,
    Inject(db): Inject<Db>,
    Inject(store): Inject<PhoneStore>,
    Inject(limiter): Inject<RateLimiter>,
    Inject(base): Inject<PublicBase>,
) -> Response {
    // A client, or a device, that keeps failing is refused before anything is checked.
    if let Some(refusal) = limited(limiter.login_blocked(&ip).await) {
        return refusal;
    }
    if let Some(refusal) = limited(
        limiter
            .exhausted(
                "phone-device-failures",
                &answer.device_id,
                policy::PHONE_DEVICE_FAILURES,
            )
            .await,
    ) {
        return refusal;
    }
    match store.respond(&db, base.as_str(), &answer).await {
        Ok(()) => Response::new(StatusCode::NO_CONTENT),
        Err(RespondError::Invalid) => problem(StatusCode::BAD_REQUEST, "invalid"),
        Err(RespondError::Expired) => problem(StatusCode::NOT_FOUND, "gone"),
        Err(RespondError::WrongNumber) => problem(StatusCode::CONFLICT, "wrong_number"),
        Err(RespondError::Refused) => {
            limiter.login_failed(&ip).await;
            problem(StatusCode::FORBIDDEN, "refused")
        }
        Err(RespondError::BadSignature) => {
            limiter.login_failed(&ip).await;
            let _ = limiter
                .check(
                    "phone-device-failures",
                    &answer.device_id,
                    policy::PHONE_DEVICE_FAILURES,
                )
                .await;
            quench_log::warn!(
                "a phone answer with a bad signature for device {:?} from {}",
                answer.device_id,
                ip.0
            );
            problem(StatusCode::UNAUTHORIZED, "bad_signature")
        }
        Err(RespondError::Internal) => Response::new(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Collecting the session
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct RedeemRequest {
    pub id: String,
    pub poll_secret: String,
    /// An installed app (`daybook-android`): it gets its one long-lived session, as with the password login.
    #[serde(default)]
    pub client: Option<String>,
    /// Browsers only: where to go after signing in; validated.
    #[serde(default)]
    pub redirect: Option<String>,
}

enum Collected {
    Pending,
    Denied,
    Gone,
    SignedIn {
        tokens: TokenResponse,
        user: Box<User>,
    },
}

#[allow(clippy::too_many_arguments)]
async fn collect(
    ip: &ClientIp,
    request: &RedeemRequest,
    config: &JwtConfig,
    db: &Db,
    sessions: &SessionDb,
    store: &PhoneStore,
    limiter: &RateLimiter,
) -> Result<Collected, Response> {
    if let Some(refusal) = limited(
        limiter
            .check_all(&[
                ("phone-poll", &request.id, policy::PHONE_POLL_CHALLENGE),
                ("phone-poll-ip", &ip.0, policy::PHONE_POLL_IP),
            ])
            .await,
    ) {
        return Err(refusal);
    }
    if request
        .client
        .as_deref()
        .is_some_and(|client| !valid_client(client))
    {
        return Err(Response::new(StatusCode::BAD_REQUEST));
    }
    let redeemed = store
        .redeem(&request.id, &request.poll_secret)
        .await
        .map_err(|err| {
            quench_log::error!("could not read a phone challenge: {err}");
            Response::new(StatusCode::INTERNAL_SERVER_ERROR)
        })?;
    let (username, device_id) = match redeemed {
        Redeemed::Pending => return Ok(Collected::Pending),
        Redeemed::Denied => return Ok(Collected::Denied),
        Redeemed::Unknown => return Ok(Collected::Gone),
        Redeemed::Approved {
            username,
            device_id,
        } => (username, device_id),
    };

    // Everything is looked at again: the approval may be seconds old, and a device can be revoked, or an account
    // disabled, in that time.
    let device = db
        .repository::<DeviceRow>()
        .read(&device_id)
        .await
        .map_err(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))?
        .filter(|device| device.is_usable() && device.username == username);
    let user = realm::get(db, &username)
        .await
        .ok()
        .filter(account_may_sign_in);
    let (Some(device), Some(mut user)) = (device, user) else {
        quench_log::warn!(
            "a phone approval for {username} was not honoured: the device or the account changed"
        );
        return Ok(Collected::Gone);
    };

    let issued = match request.client.as_deref() {
        None => issue_token_pair(config, sessions, &user).await,
        Some(client) => issue_client_token_pair(config, sessions, &user, client).await,
    };
    let tokens = issued.map_err(|err| {
        quench_log::error!("could not start a session for {username}: {err}");
        Response::new(StatusCode::INTERNAL_SERVER_ERROR)
    })?;
    // So that revoking the phone also ends the sessions it started.
    if let Some(sid) = config
        .decode_claims(&tokens.access_token)
        .await
        .ok()
        .and_then(|claims| claims.sid)
    {
        let ttl = u64::try_from(client_ttl_secs().max(config.refresh_token_ttl_secs)).unwrap_or(0);
        if let Err(err) = store.link_session(&device.id, &sid, ttl).await {
            quench_log::error!("could not link a session to its device: {err}");
            // Failing closed: a session that cannot be tied to its phone is not handed out.
            let _ = sessions.revoke(&sid, &username).await;
            return Err(Response::new(StatusCode::INTERNAL_SERVER_ERROR));
        }
    }
    user.last_login_at = Some(Time::now());
    if let Err(err) = db.repository::<User>().update(&user).await {
        quench_log::warn!("could not record the sign-in of {username}: {err}");
    }
    audit::record(
        db,
        &username,
        "phone-signin",
        &username,
        &format!("device {}", device.name),
    )
    .await;
    Ok(Collected::SignedIn {
        tokens,
        user: Box::new(user),
    })
}

fn state(name: &str) -> quench_serde::Value {
    quench_serde::json!({ "state": name })
}

#[allow(clippy::too_many_arguments)]
#[post("/api/v1/auth/phone/redeem")]
pub async fn redeem(
    ip: ClientIp,
    Json(request): Json<RedeemRequest>,
    Inject(config): Inject<JwtConfig>,
    Inject(db): Inject<Db>,
    Inject(sessions): Inject<SessionDb>,
    Inject(store): Inject<PhoneStore>,
    Inject(limiter): Inject<RateLimiter>,
) -> Response {
    match collect(&ip, &request, &config, &db, &sessions, &store, &limiter).await {
        Err(response) => response,
        Ok(Collected::Pending) => json(StatusCode::ACCEPTED, &state("pending")),
        Ok(Collected::Denied) => json(StatusCode::FORBIDDEN, &state("denied")),
        Ok(Collected::Gone) => json(StatusCode::NOT_FOUND, &state("gone")),
        // The app has no other way to know whose session it was given (the person never typed a name).
        Ok(Collected::SignedIn { tokens, user }) => {
            let mut body = quench_serde::to_value(&tokens);
            if let quench_serde::Value::Object(fields) = &mut body {
                fields.insert(
                    "username",
                    quench_serde::Value::from(user.username.as_str()),
                );
            }
            json(StatusCode::OK, &body)
        }
    }
}

/// The browser's collect: the same, but the session comes as cookies, as at `/ui/login`.
#[allow(clippy::too_many_arguments)]
#[post("/ui/login/phone/redeem")]
pub async fn redeem_ui(
    ip: ClientIp,
    Json(request): Json<RedeemRequest>,
    Inject(config): Inject<JwtConfig>,
    Inject(db): Inject<Db>,
    Inject(sessions): Inject<SessionDb>,
    Inject(store): Inject<PhoneStore>,
    Inject(limiter): Inject<RateLimiter>,
) -> Response {
    // A browser has no use for a long-lived app session.
    let request = RedeemRequest {
        client: None,
        ..request
    };
    match collect(&ip, &request, &config, &db, &sessions, &store, &limiter).await {
        Err(response) => response,
        Ok(Collected::Pending) => json(StatusCode::ACCEPTED, &state("pending")),
        Ok(Collected::Denied) => json(StatusCode::FORBIDDEN, &state("denied")),
        Ok(Collected::Gone) => json(StatusCode::NOT_FOUND, &state("gone")),
        Ok(Collected::SignedIn { tokens, user }) => {
            let target = if crate::mfa::admin_withheld(&user) {
                ui_path("/account")
            } else {
                request
                    .redirect
                    .as_deref()
                    .and_then(validated_redirect)
                    .unwrap_or_else(|| ui_path("/home"))
            };
            json(
                StatusCode::OK,
                &quench_serde::json!({ "state": "approved", "redirect": target }),
            )
            .append_header(
                "set-cookie",
                auth_realm::session_cookie(tokens.access_token).to_string(),
            )
            .append_header(
                "set-cookie",
                auth_realm::refresh_cookie(tokens.refresh_token).to_string(),
            )
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Enrolling a phone
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct EnrolBegin {
    pub name: String,
    /// The password again: a stolen session alone must not be able to add a phone.
    pub password: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct EnrolStarted {
    pub code: String,
    pub expires_in: u64,
    pub link: String,
    pub qr: String,
}

#[post("/api/v1/me/devices/enrol")]
pub async fn enrol_begin(
    subject: SubjectClaims,
    ip: ClientIp,
    Json(body): Json<EnrolBegin>,
    Inject(db): Inject<Db>,
    Inject(store): Inject<PhoneStore>,
    Inject(limiter): Inject<RateLimiter>,
    Inject(base): Inject<PublicBase>,
) -> Response {
    let claims = subject.0;
    if claims.sid.is_none() {
        return problem(
            StatusCode::FORBIDDEN,
            "phones are added from a signed-in session",
        );
    }
    if let Some(refusal) = limited(
        limiter
            .check_all(&[
                ("phone-enrol-user", &claims.sub, policy::PHONE_ENROL_USER),
                ("phone-enrol-ip", &ip.0, policy::PHONE_ENROL_IP),
            ])
            .await,
    ) {
        return refusal;
    }
    if !valid_name(&body.name) {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "a phone needs a short plain name",
        );
    }
    // A wrong password counts toward the same lockout as at the login.
    if realm::check_password(&db, &claims.sub, &body.password)
        .await
        .is_err()
    {
        return problem(StatusCode::FORBIDDEN, "the password is not correct");
    }
    match db
        .repository::<DeviceRow>()
        .find_by("username", &claims.sub)
        .await
    {
        Ok(rows) if rows.iter().filter(|row| row.is_usable()).count() >= MAX_DEVICES => {
            return problem(StatusCode::CONFLICT, "too many phones: remove one first");
        }
        Ok(_) => {}
        Err(_) => return Response::new(StatusCode::INTERNAL_SERVER_ERROR),
    }
    let code = match store.begin_enrol(&claims.sub, &body.name).await {
        Ok(code) => code,
        Err(err) => {
            quench_log::error!("could not make an enrolment code: {err}");
            return Response::new(StatusCode::INTERNAL_SERVER_ERROR);
        }
    };
    let wire = phone_signin_wire::Link::Enrol {
        origin: base.as_str().to_string(),
        prefix: service_prefix(),
        code: code.clone(),
    };
    let link = wire.to_url();
    let qr = crate::mfa::provisioning_qr_data_uri(&wire.to_web_url()).unwrap_or_default();
    json(
        StatusCode::CREATED,
        &EnrolStarted {
            code,
            expires_in: ENROL_TTL_SECS,
            link,
            qr,
        },
    )
}

#[post("/api/v1/phone/enrol")]
pub async fn enrol_finish(
    ip: ClientIp,
    Json(body): Json<EnrolFinish>,
    Inject(db): Inject<Db>,
    Inject(store): Inject<PhoneStore>,
    Inject(limiter): Inject<RateLimiter>,
    Inject(base): Inject<PublicBase>,
    Inject(mailer): Inject<Arc<dyn Sender>>,
) -> Response {
    if let Some(refusal) = limited(
        limiter
            .check("phone-enrol-finish", &ip.0, policy::PHONE_ENROL_IP)
            .await,
    ) {
        return refusal;
    }
    match store
        .enrol(
            &db,
            base.as_str(),
            &body.code,
            &body.public_key,
            &body.signature,
        )
        .await
    {
        Ok(device) => {
            audit::record(
                &db,
                &device.username,
                "phone-enrol",
                &device.username,
                &format!("device {}", device.name),
            )
            .await;
            // Whoever did not do this is told at once, as when two-factor is turned on.
            notices::notify_username(&**mailer, &db, &device.username, &Mail::PhoneAdded, None)
                .await;
            json(
                StatusCode::CREATED,
                &Enrolled {
                    device_id: device.id,
                    name: device.name,
                    username: device.username,
                },
            )
        }
        Err(EnrolError::Invalid) => problem(StatusCode::BAD_REQUEST, "invalid"),
        Err(EnrolError::BadProof) => problem(StatusCode::UNAUTHORIZED, "bad_proof"),
        Err(EnrolError::BadCode) => problem(StatusCode::NOT_FOUND, "gone"),
        Err(EnrolError::TooMany) => problem(StatusCode::CONFLICT, "too_many_phones"),
        Err(EnrolError::Duplicate) => problem(StatusCode::CONFLICT, "already_enrolled"),
        Err(EnrolError::Internal) => Response::new(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// My phones
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize)]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub created_at: Time,
    pub last_used_at: Option<Time>,
    pub revoked: bool,
}

impl From<&DeviceRow> for DeviceView {
    fn from(row: &DeviceRow) -> Self {
        Self {
            id: row.id.clone(),
            name: row.name.clone(),
            created_at: row.created_at,
            last_used_at: row.last_used_at,
            revoked: row.revoked_at.is_some(),
        }
    }
}

#[get("/api/v1/me/devices")]
pub async fn list_devices(subject: SubjectClaims, Inject(db): Inject<Db>) -> Response {
    match db
        .repository::<DeviceRow>()
        .find_by("username", &subject.0.sub)
        .await
    {
        Ok(rows) => json(
            StatusCode::OK,
            &rows.iter().map(DeviceView::from).collect::<Vec<_>>(),
        ),
        Err(err) => {
            quench_log::error!("could not list phones: {err}");
            Response::new(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// Revokes the phone and ends every session it started.
pub async fn revoke_device(
    db: &Db,
    store: &PhoneStore,
    sessions: &SessionDb,
    actor: &str,
    device: &mut DeviceRow,
) -> bool {
    if device.revoked_at.is_none() {
        device.revoked_at = Some(Time::now());
        if db.repository::<DeviceRow>().update(device).await.is_err() {
            return false;
        }
    }
    for sid in store.linked_sessions(&device.id).await.unwrap_or_default() {
        let _ = sessions.revoke(&sid, &device.username).await;
    }
    let _ = store.forget_sessions(&device.id).await;
    audit::record(
        db,
        actor,
        "phone-revoke",
        &device.username,
        &format!("device {}", device.name),
    )
    .await;
    true
}

#[delete("/api/v1/me/devices/{id}")]
pub async fn remove_device(
    subject: SubjectClaims,
    Path(id): Path<String>,
    Inject(db): Inject<Db>,
    Inject(store): Inject<PhoneStore>,
    Inject(sessions): Inject<SessionDb>,
) -> Response {
    let Ok(Some(mut row)) = db.repository::<DeviceRow>().read(&id).await else {
        return Response::new(StatusCode::NOT_FOUND);
    };
    // Somebody else's phone answers like an unknown one.
    if row.username != subject.0.sub {
        return Response::new(StatusCode::NOT_FOUND);
    }
    if revoke_device(&db, &store, &sessions, &subject.0.sub, &mut row).await {
        Response::new(StatusCode::NO_CONTENT)
    } else {
        Response::new(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

pub fn register_routes() {
    let _ = start as fn(_, _, _, _, _) -> _;
    let _ = challenge as fn(_, _, _, _) -> _;
    let _ = respond as fn(_, _, _, _, _, _) -> _;
    let _ = redeem as fn(_, _, _, _, _, _, _) -> _;
    let _ = redeem_ui as fn(_, _, _, _, _, _, _) -> _;
    let _ = enrol_begin as fn(_, _, _, _, _, _, _) -> _;
    let _ = enrol_finish as fn(_, _, _, _, _, _, _) -> _;
    let _ = list_devices as fn(_, _) -> _;
    let _ = remove_device as fn(_, _, _, _, _) -> _;
}
