use crate::docker_token::{DockerClaims, DockerTokenConfig};
use quench_auth::domain::auth::{User, UserDb};
use quench_core::async_trait;
use quench_core::time::{Duration, Time};
use quench_http::prelude::{
    FromRequest, HttpError, Inject, Query, Request, Response, get, http::StatusCode,
};
use quench_serde::{Deserialize, Serialize};

/// The raw `Authorization` header, read via a local extractor (quench-http has none built in).
#[derive(Debug)]
pub struct AuthorizationHeader(pub Option<String>);

#[async_trait]
impl FromRequest for AuthorizationHeader {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        Ok(Self(req.header("authorization").map(str::to_string)))
    }
}

#[derive(Debug, Deserialize)]
pub struct TokenQuery {
    pub service: String,
    pub scope: Option<String>,
    pub account: Option<String>,
    pub client_id: Option<String>,
    pub offline_token: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct TokenResponse {
    pub token: String,
    pub expires_in: usize,
    pub issued_at: String,
}

#[get("/token")]
pub async fn handle(
    AuthorizationHeader(authorization): AuthorizationHeader,
    Inject(config): Inject<DockerTokenConfig>,
    Inject(user_db): Inject<UserDb>,
    Query(query): Query<TokenQuery>,
) -> Response {
    // Validate Basic authentication (or allow anonymous if disabled)
    let Some((username, user)) = validate_basic(authorization.as_deref(), &config, &user_db).await
    else {
        return Response::new(StatusCode::UNAUTHORIZED)
            .header("www-authenticate", "Basic realm=\"registry\"");
    };

    // Validate service
    if query.service != config.service_name {
        return Response::new(StatusCode::BAD_REQUEST);
    }

    let now = Time::now();
    let exp = now + Duration::minutes(10);

    // Single-audience: this endpoint only, no realm-wide `aud` list.
    let claims = DockerClaims {
        sub: username,
        service: query.service.clone(),
        scope: granted_scope(query.scope.as_deref(), user.as_ref()),
        iat: usize::try_from(now.timestamp()).unwrap_or_default(),
        exp: usize::try_from(exp.timestamp()).unwrap_or_default(),
    };

    let token = config.encode(&claims).unwrap();

    Response::json(
        StatusCode::OK,
        &TokenResponse {
            token,
            expires_in: 600,
            issued_at: now.to_rfc3339(),
        },
    )
    .unwrap_or_else(|_| Response::new(StatusCode::INTERNAL_SERVER_ERROR))
}

/// The scope that lists every repository.
pub const CATALOG_SCOPE: &str = "registry:catalog:*";

/// Narrows the requested registry scope to what the caller's realm grants allow.
///
/// `pull` needs `warehouse:read` or `warehouse:write`, every other action (`push`, `delete`, `*`)
/// needs `warehouse:write`; the whole catalog (`registry:catalog:*`) goes with `pull`. A reader who asks for no scope gets
/// the catalog, which is how `warehouse docker catalog` asks. Without a user (auth disabled) the request is granted as
/// asked.
#[must_use]
pub fn granted_scope(requested: Option<&str>, user: Option<&User>) -> String {
    let Some(user) = user else {
        return requested.unwrap_or("docker").to_string();
    };
    let write = user.can("warehouse", "write");
    let read = write || user.can("warehouse", "read");
    let Some(requested) = requested else {
        return if read { CATALOG_SCOPE } else { "docker" }.to_string();
    };

    requested
        .split_whitespace()
        .filter_map(|entry| {
            let mut parts = entry.splitn(3, ':');
            let (kind, name, actions) = (parts.next()?, parts.next()?, parts.next()?);
            if entry == CATALOG_SCOPE {
                return read.then(|| entry.to_string());
            }
            if kind != "repository" {
                return None;
            }
            let actions: Vec<&str> = actions
                .split(',')
                .filter(|action| if *action == "pull" { read } else { write })
                .collect();
            (!actions.is_empty()).then(|| format!("{kind}:{name}:{}", actions.join(",")))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Basic auth only - a docker client never carries the realm session cookie.
async fn validate_basic(
    authorization: Option<&str>,
    config: &DockerTokenConfig,
    user_db: &UserDb,
) -> Option<(String, Option<User>)> {
    if !config.auth_enabled {
        return Some(("anonymous".to_string(), None));
    }

    let encoded = authorization?.strip_prefix("Basic ")?;
    let user = validate_basic_encoded(encoded, user_db).await?;
    Some((user.username.clone(), Some(user)))
}

pub async fn validate_basic_encoded(encoded: &str, user_db: &UserDb) -> Option<User> {
    let decoded = quench_core::base64::STANDARD.decode(encoded).ok()?;
    let creds = String::from_utf8(decoded).ok()?;
    let (username, password) = creds.split_once(':')?;

    user_db.validate(username, password).await
}

pub fn register_routes() {
    let _ = handle as fn(_, _, _, _) -> _;
}
