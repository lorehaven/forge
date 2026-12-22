//! The realm's token API - lives here, not `quench-auth`, since only
//! gatehouse issues tokens; relying parties only verify them.

use crate::ratelimit::{ClientIp, RateLimiter, Verdict};
use crate::realm::{self as gh_realm, AuthOutcome};
use quench_auth::domain::auth::{Permissions, User, UserDb};
use quench_auth::domain::jwt::{Claims, JwtConfig};
use quench_auth::domain::realm;
use quench_auth::domain::session::{Session, SessionDb};
use quench_core::async_trait;
use quench_db::prelude::Db;
use quench_http::http::StatusCode;
use quench_http::prelude::{FromRequest, HttpError, Inject, Json, Request, Response, get, post};
use quench_serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    /// An installed app (`daybook-android`): it gets one long-lived session of its own, see [`client_ttl_secs`].
    #[serde(default)]
    pub client: Option<String>,
    /// The authenticator's current code, for an account with MFA. Without it such a sign-in is answered `mfa_required`.
    #[serde(default)]
    pub code: Option<String>,
}

/// How long an app's session lives after its last use (`CLIENT_REFRESH_TTL_SECS`, default 90 days).
pub(crate) fn client_ttl_secs() -> i64 {
    quench_core::env::get_or("CLIENT_REFRESH_TTL_SECS", "7776000")
        .parse()
        .unwrap_or(7_776_000)
}

/// How old an app's refresh token gets before it is replaced (`CLIENT_ROTATE_SECS`, default 30 days).
fn client_rotate_secs() -> u64 {
    quench_core::env::get_or("CLIENT_ROTATE_SECS", "2592000")
        .parse()
        .unwrap_or(2_592_000)
}

/// A client name is a short label, not free text.
pub(crate) fn valid_client(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 40
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[derive(Debug, Deserialize)]
pub struct RefreshRequest {
    pub refresh_token: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub refresh_token: String,
    pub token_type: String,
    pub expires_in: i64,
}

/// Why a sign-in was refused, in one word: `mfa_required` asks the caller to send the same request with `code`.
#[derive(Serialize)]
struct LoginError {
    error: &'static str,
}

impl LoginError {
    fn response(error: &'static str) -> Response {
        Response::json(StatusCode::UNAUTHORIZED, &Self { error })
            .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
    }
}

#[post("/api/v1/auth/login")]
async fn login(
    ip: ClientIp,
    Json(request): Json<LoginRequest>,
    Inject(config): Inject<JwtConfig>,
    Inject(db): Inject<Db>,
    Inject(sessions): Inject<SessionDb>,
    Inject(limiter): Inject<RateLimiter>,
) -> Response {
    // Refused before a password is looked at: a client over its failures gets nothing to learn from.
    if let Verdict::Limited { retry_after_secs } = limiter.login_blocked(&ip).await {
        return Response::json(
            StatusCode::TOO_MANY_REQUESTS,
            &LoginError {
                error: "too_many_attempts",
            },
        )
        .map_or_else(
            |_| Response::new(StatusCode::TOO_MANY_REQUESTS),
            |r| r.header("Retry-After", retry_after_secs.to_string()),
        );
    }
    let outcome = match gh_realm::authenticate(&db, &request.username, &request.password).await {
        Ok(outcome) => outcome,
        Err(err) => {
            quench_log::error!("Failed to authenticate {}: {:?}", request.username, err);
            return Response::new(StatusCode::INTERNAL_SERVER_ERROR);
        }
    };
    let user = match outcome {
        AuthOutcome::Success(user) => user,
        AuthOutcome::MfaRequired { pending } => {
            let Some(code) = request
                .code
                .as_deref()
                .map(str::trim)
                .filter(|code| !code.is_empty())
            else {
                return LoginError::response("mfa_required");
            };
            match gh_realm::authenticate_mfa(&db, &pending, code).await {
                Ok(AuthOutcome::Success(user)) => user,
                Ok(AuthOutcome::Disabled) => return LoginError::response("account_disabled"),
                Ok(AuthOutcome::Locked) => return LoginError::response("account_locked"),
                Ok(_) => {
                    limiter.login_failed(&ip).await;
                    return LoginError::response("invalid_code");
                }
                Err(err) => {
                    quench_log::error!(
                        "Failed to check a code for {}: {:?}",
                        request.username,
                        err
                    );
                    return Response::new(StatusCode::INTERNAL_SERVER_ERROR);
                }
            }
        }
        AuthOutcome::Disabled => return LoginError::response("account_disabled"),
        AuthOutcome::Locked => return LoginError::response("account_locked"),
        AuthOutcome::EmailUnverified => return LoginError::response("email_unverified"),
        AuthOutcome::NotFound | AuthOutcome::WrongPassword => {
            limiter.login_failed(&ip).await;
            return LoginError::response("invalid_credentials");
        }
    };
    let issued = match request.client.as_deref() {
        None => issue_token_pair(&config, &sessions, &user).await,
        Some(client) if valid_client(client) => {
            issue_client_token_pair(&config, &sessions, &user, client).await
        }
        Some(_) => return Response::new(StatusCode::BAD_REQUEST),
    };
    match issued {
        Ok(tokens) => json_ok(&tokens),
        Err(err) => {
            quench_log::error!("Failed to create authentication session: {}", err);
            Response::new(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// Read directly, since `refresh` needs it even with no JSON body at all.
struct RefreshCookie(Option<String>);

#[async_trait]
impl FromRequest for RefreshCookie {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        Ok(Self(quench_auth::http::domain::cookies::cookie_value(
            req,
            &realm::refresh_cookie_name(),
        )))
    }
}

#[post("/api/v1/auth/refresh")]
async fn refresh(
    quench_http::prelude::Bytes(raw): quench_http::prelude::Bytes,
    RefreshCookie(cookie_refresh_token): RefreshCookie,
    Inject(config): Inject<JwtConfig>,
    Inject(users): Inject<UserDb>,
    Inject(sessions): Inject<SessionDb>,
) -> Response {
    // No body (or unparsable) means "fall back to the cookie", not a 400.
    let body: Option<RefreshRequest> = if raw.is_empty() {
        None
    } else {
        quench_serde::json::from_slice(&raw).ok()
    };
    let cookie_flow = body.is_none() && cookie_refresh_token.is_some();
    let Some(refresh_token) = body
        .map(|request| request.refresh_token)
        .or(cookie_refresh_token)
    else {
        return Response::new(StatusCode::BAD_REQUEST);
    };
    let rotated =
        match rotate_serialized(&sessions, &refresh_token, config.refresh_token_ttl_secs).await {
            Ok(Some(rotated)) => rotated,
            Ok(None) => return Response::new(StatusCode::UNAUTHORIZED),
            Err(err) => {
                quench_log::error!("Failed to rotate refresh token: {}", err);
                return Response::new(StatusCode::INTERNAL_SERVER_ERROR);
            }
        };
    let (session, refresh_token) = rotated;
    let Some(user) = users.get_user(&session.username).await else {
        return Response::new(StatusCode::UNAUTHORIZED);
    };
    match token_response(&config, &user, &session, refresh_token).await {
        Ok(tokens) if cookie_flow => json_ok(&tokens)
            .append_header(
                "set-cookie",
                realm::session_cookie(tokens.access_token.clone()).to_string(),
            )
            .append_header(
                "set-cookie",
                realm::refresh_cookie(tokens.refresh_token.clone()).to_string(),
            ),
        Ok(tokens) => json_ok(&tokens),
        Err(err) => {
            quench_log::error!("Failed to issue access token: {}", err);
            Response::new(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

#[post("/api/v1/auth/logout")]
async fn logout(
    Json(request): Json<RefreshRequest>,
    Inject(sessions): Inject<SessionDb>,
) -> Response {
    match sessions
        .revoke_by_refresh_token(&request.refresh_token)
        .await
    {
        Ok(_) => Response::new(StatusCode::NO_CONTENT),
        Err(err) => {
            quench_log::error!("Failed to revoke session: {}", err);
            Response::new(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

#[derive(Debug, Serialize)]
pub struct UserInfo {
    pub sub: String,
    pub roles: Vec<String>,
    pub audiences: Vec<String>,
    /// `service:action` grants; empty for a wildcard role (`admin` says it all).
    pub permissions: Permissions,
}

struct MaybeAccessClaims(Option<Claims>);

/// Separate from `SubjectClaims` - this only ever accepts a bearer header,
/// never the session cookie or dev-mode bypass.
#[async_trait]
impl FromRequest for MaybeAccessClaims {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        let config = req
            .container()
            .get::<JwtConfig>()
            .map_err(|e| HttpError::status(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let sessions = req
            .container()
            .get::<SessionDb>()
            .map_err(|e| HttpError::status(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

        let Some(token) = super::users::bearer_token(req) else {
            return Ok(Self(None));
        };
        let Ok(claims) = config.decode_claims(&token).await else {
            return Ok(Self(None));
        };
        let Some(session_id) = claims.sid.clone() else {
            return Ok(Self(None));
        };
        let active = sessions
            .is_active(&session_id, &claims.sub)
            .await
            .unwrap_or(false);
        Ok(Self(
            (claims.allows(&config.service_name) && active).then_some(claims),
        ))
    }
}

#[get("/api/v1/auth/userinfo")]
async fn userinfo(MaybeAccessClaims(claims): MaybeAccessClaims) -> Response {
    match claims {
        Some(claims) => json_ok(&UserInfo {
            // Roles only - permissions are reported separately, not mixed in.
            roles: claims
                .roles()
                .into_iter()
                .filter(|entry| !entry.contains(':'))
                .collect(),
            permissions: claims.permissions(),
            sub: claims.sub,
            audiences: claims.aud,
        }),
        None => Response::new(StatusCode::UNAUTHORIZED),
    }
}

pub fn register_routes() {
    let _ = login as fn(_, _, _, _, _, _) -> _;
    let _ = refresh as fn(_, _, _, _, _) -> _;
    let _ = logout as fn(_, _) -> _;
    let _ = userinfo as fn(_) -> _;
}

/// Rotation is take-then-write in the session store, so a second request for the
/// same token that lands between the two finds neither the token nor its
/// recovery entry and is refused. Two tabs whose session watchers fire together
/// do exactly that. Serializing rotations here means the second one always sees
/// the recovery entry the first left behind (the store then hands it the same
/// pair, once).
static ROTATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn rotate_serialized(
    sessions: &SessionDb,
    refresh_token: &str,
    ttl_secs: i64,
) -> quench_core::Result<Option<(Session, String)>> {
    let _one_at_a_time = ROTATION.lock().await;
    sessions
        .rotate_with(
            refresh_token,
            ttl_secs,
            client_ttl_secs(),
            client_rotate_secs(),
        )
        .await
}

/// Renews a session from its refresh token, in-process.
///
/// Gatehouse can't use
/// `sso_client::refresh` on itself: that goes out over HTTP to `GATEHOUSE_URL`,
/// which gatehouse deliberately runs without. `None` for an unknown or expired
/// token, or when the user is gone - the caller falls back to the login form.
pub async fn refresh_session(
    config: &JwtConfig,
    db: &Db,
    sessions: &SessionDb,
    refresh_token: &str,
) -> Option<TokenResponse> {
    let (session, refresh_token) =
        match rotate_serialized(sessions, refresh_token, config.refresh_token_ttl_secs).await {
            Ok(Some(rotated)) => rotated,
            Ok(None) => return None,
            Err(err) => {
                quench_log::error!("Failed to rotate refresh token: {}", err);
                return None;
            }
        };
    let user = gh_realm::get(db, &session.username).await.ok()?;
    match token_response(config, &user, &session, refresh_token).await {
        Ok(tokens) => Some(tokens),
        Err(err) => {
            quench_log::error!("Failed to issue access token: {}", err);
            None
        }
    }
}

pub async fn issue_token_pair(
    config: &JwtConfig,
    sessions: &SessionDb,
    user: &User,
) -> quench_core::Result<TokenResponse> {
    let (session, refresh_token) = sessions
        .create(&user.username, config.refresh_token_ttl_secs)
        .await?;
    Ok(token_response(config, user, &session, refresh_token).await?)
}

/// The pair for an installed app: its one session per user, replacing the app's earlier one.
pub async fn issue_client_token_pair(
    config: &JwtConfig,
    sessions: &SessionDb,
    user: &User,
    client: &str,
) -> quench_core::Result<TokenResponse> {
    let (session, refresh_token) = sessions
        .create_for_client(&user.username, client, client_ttl_secs())
        .await?;
    Ok(token_response(config, user, &session, refresh_token).await?)
}

/// Like `issue_token_pair`, but for `authorization_code` (`api::oauth`):
/// audience narrowed to the requesting client, not every grant the user holds.
pub(crate) async fn issue_token_pair_for_client(
    config: &JwtConfig,
    sessions: &SessionDb,
    user: &User,
    client_audiences: &[String],
) -> quench_core::Result<TokenResponse> {
    let (session, refresh_token) = sessions
        .create(&user.username, config.refresh_token_ttl_secs)
        .await?;
    let access_token = config
        .issue_access_token_for(
            user.username.clone(),
            config.narrow_audiences(client_audiences),
            user_scope(user),
            Some(session.id.clone()),
        )
        .await?;
    Ok(TokenResponse {
        access_token,
        refresh_token,
        token_type: "Bearer".to_string(),
        expires_in: config.access_token_ttl_secs,
    })
}

/// `client_credentials` grant: access-only token for the client itself,
/// scoped to `service`. No session, so no refresh token either.
pub(crate) async fn issue_client_credentials_token(
    config: &JwtConfig,
    client_id: &str,
    audiences: &[String],
) -> quench_core::Result<TokenResponse> {
    let access_token = config
        .issue_access_token_for(
            client_id.to_string(),
            config.narrow_audiences(audiences),
            "service".to_string(),
            None,
        )
        .await?;
    Ok(TokenResponse {
        access_token,
        refresh_token: String::new(),
        token_type: "Bearer".to_string(),
        expires_in: config.access_token_ttl_secs,
    })
}

pub async fn token_response(
    config: &JwtConfig,
    user: &User,
    session: &Session,
    refresh_token: String,
) -> Result<TokenResponse, quench_crypto::jwt::Error> {
    let access_token = config
        .issue_access_token_for(
            user.username.clone(),
            user_audiences(config, user),
            user_scope(user),
            Some(session.id.clone()),
        )
        .await?;
    Ok(TokenResponse {
        access_token,
        refresh_token,
        token_type: "Bearer".to_string(),
        expires_in: config.access_token_ttl_secs,
    })
}

/// Scope claim: roles, then `service:action` per grant (wildcard roles emit the role alone).
#[must_use]
pub fn user_scope(user: &User) -> String {
    let user = &*crate::mfa::effective(user);
    let mut entries: Vec<String> = user
        .get_roles()
        .iter()
        .map(|role| role.as_str().to_string())
        .collect();

    if !user.has_wildcard() {
        for (service, actions) in user.get_permissions() {
            for action in actions {
                entries.push(format!("{service}:{action}"));
            }
        }
    }

    entries.join(" ")
}

/// Audiences this token is valid for; gatehouse itself is always included (serves login/refresh).
#[must_use]
pub fn user_audiences(config: &JwtConfig, user: &User) -> Vec<String> {
    let user = &*crate::mfa::effective(user);
    if user.has_wildcard() {
        return config.audiences.clone();
    }

    let mut wanted: Vec<String> = user.get_permissions().into_keys().collect();
    wanted.push(config.service_name.clone());

    let mut audiences = config.narrow_audiences(&wanted);
    // SERVICE_AUDIENCES need not list gatehouse itself.
    if !audiences.contains(&config.service_name) {
        audiences.push(config.service_name.clone());
    }
    audiences
}

fn json_ok<T: Serialize>(value: &T) -> Response {
    Response::json(StatusCode::OK, value)
        .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}
