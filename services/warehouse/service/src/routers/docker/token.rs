use crate::docker_token::{DockerClaims, DockerTokenConfig};
use crate::routers::docker::access::HELD_ONLY;
use quench_auth::domain::auth::{Permissions, Role, User, UserDb};
use quench_auth::domain::jwt::JwtConfig;
use quench_auth::domain::realm;
use quench_core::async_trait;
use quench_core::time::{Duration, Time};
use quench_http::prelude::{
    FromRequest, HttpError, Inject, Query, Request, Response, get, http::StatusCode,
};
use quench_serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The raw `Authorization` header, read via a local extractor (quench-http has none built in).
#[derive(Debug)]
pub struct AuthorizationHeader(pub Option<String>);

#[async_trait]
impl FromRequest for AuthorizationHeader {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        Ok(Self(req.header("authorization").map(str::to_string)))
    }
}

/// Every `scope` parameter, joined with spaces: a docker client repeats it, once for each repository it needs (a mount
/// across repositories takes two), and a struct field takes only one.
#[derive(Debug)]
pub struct Scopes(Option<String>);

#[async_trait]
impl FromRequest for Scopes {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        // Decoded a pair at a time: as one map, the repeats would be refused.
        let scopes: Vec<String> = req
            .uri()
            .query()
            .unwrap_or_default()
            .split('&')
            .filter_map(|pair| {
                quench_serde::urlencoded::from_str::<HashMap<String, String>>(pair)
                    .ok()?
                    .remove("scope")
            })
            .collect();
        Ok(Self((!scopes.is_empty()).then(|| scopes.join(" "))))
    }
}

#[derive(Debug, Deserialize)]
pub struct TokenQuery {
    pub service: String,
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
    Inject(jwt): Inject<JwtConfig>,
    Query(query): Query<TokenQuery>,
    Scopes(scope): Scopes,
) -> Response {
    // Validate Basic authentication (or allow anonymous if disabled)
    let Some((username, user)) =
        validate_basic(authorization.as_deref(), &config, &user_db, &jwt).await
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
        scope: granted_scope(scope.as_deref(), user.as_ref()),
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
/// `pull` needs `warehouse:read` or `warehouse:write`, every other action (`push`, `delete`, `*`) needs `warehouse:write`;
/// or, for one repository, `warehouse:repository:<name>:read` or `:write`. What only a per-repository grant gives is
/// marked [`HELD_ONLY`], so that it reaches no other repository's content.
///
/// The whole catalog (`registry:catalog:*`) goes with the blanket `pull`; someone with per-repository grants alone gets
/// those repositories instead, which the catalog then lists. No scope asked means the catalog, which is how
/// `warehouse docker catalog` asks. Without a user (auth disabled) the request is granted as asked.
#[must_use]
pub fn granted_scope(requested: Option<&str>, user: Option<&User>) -> String {
    let Some(user) = user else {
        return requested.unwrap_or("docker").to_string();
    };
    let grants = Grants::of(user);
    let Some(requested) = requested else {
        let catalog = grants.catalog().join(" ");
        return if catalog.is_empty() {
            "docker".to_string()
        } else {
            catalog
        };
    };

    requested
        .split_whitespace()
        .flat_map(|entry| grants.entry(entry))
        .collect::<Vec<_>>()
        .join(" ")
}

/// What a user holds in warehouse, as the registry reads it.
struct Grants {
    read: bool,
    write: bool,
    own: Permissions,
}

impl Grants {
    fn of(user: &User) -> Self {
        let write = user.can("warehouse", "write");
        Self {
            read: write || user.can("warehouse", "read"),
            write,
            own: user.get_permissions(),
        }
    }

    fn blanket(&self, action: &str) -> bool {
        if action == "pull" {
            self.read
        } else {
            self.write
        }
    }

    /// A per-repository grant. `*` is not a repository: all of them take the blanket grant.
    fn on(&self, repository: &str, action: &str) -> bool {
        let holds = |level: &str| {
            self.own.get("warehouse").is_some_and(|actions| {
                actions.contains(&format!("repository:{repository}:{level}"))
            })
        };
        repository != "*" && (holds("write") || action == "pull" && holds("read"))
    }

    /// The scope entries one requested entry becomes.
    fn entry(&self, entry: &str) -> Vec<String> {
        if entry == CATALOG_SCOPE {
            return self.catalog();
        }
        let mut parts = entry.splitn(3, ':');
        let (Some("repository"), Some(name), Some(actions)) =
            (parts.next(), parts.next(), parts.next())
        else {
            return Vec::new();
        };
        let granted: Vec<&str> = actions
            .split(',')
            .filter(|action| self.blanket(action) || self.on(name, action))
            .collect();
        if granted.is_empty() {
            return Vec::new();
        }
        let mut entries = vec![format!("repository:{name}:{}", granted.join(","))];
        let limited: Vec<&str> = granted
            .into_iter()
            .filter(|action| !self.blanket(action))
            .collect();
        if !limited.is_empty() {
            entries.push(format!("{HELD_ONLY}:{name}:{}", limited.join(",")));
        }
        entries
    }

    fn catalog(&self) -> Vec<String> {
        if self.read {
            return vec![CATALOG_SCOPE.to_string()];
        }
        let mut names: Vec<&str> = self
            .own
            .get("warehouse")
            .into_iter()
            .flatten()
            .filter_map(|action| action.strip_prefix("repository:")?.rsplit_once(':'))
            .map(|(name, _)| name)
            .collect();
        names.sort_unstable();
        names.dedup();
        names
            .into_iter()
            .flat_map(|name| self.entry(&format!("repository:{name}:pull")))
            .collect()
    }
}

/// Basic auth only - a docker client never carries the realm session cookie.
///
/// The password is either the account's own or a Gatehouse application token of that account.
async fn validate_basic(
    authorization: Option<&str>,
    config: &DockerTokenConfig,
    user_db: &UserDb,
    jwt: &JwtConfig,
) -> Option<(String, Option<User>)> {
    if !config.auth_enabled {
        return Some(("anonymous".to_string(), None));
    }

    let encoded = authorization?.strip_prefix("Basic ")?;
    let (username, secret) = basic_pair(encoded)?;
    let user = if secret.starts_with(APP_TOKEN_PREFIX) {
        let Some(gatehouse) = realm::gatehouse_url() else {
            quench_log::error!("GATEHOUSE_URL is not set: application tokens cannot be checked");
            return None;
        };
        validate_app_token(&gatehouse, &username, &secret, jwt, user_db).await?
    } else {
        validate_password(&username, &secret, user_db).await?
    };
    Some((user.username.clone(), Some(user)))
}

/// What Gatehouse starts every application token with.
const APP_TOKEN_PREFIX: &str = "lht_";

fn basic_pair(encoded: &str) -> Option<(String, String)> {
    let decoded = quench_core::base64::STANDARD.decode(encoded).ok()?;
    let creds = String::from_utf8(decoded).ok()?;
    let (username, secret) = creds.split_once(':')?;
    Some((username.to_string(), secret.to_string()))
}

pub async fn validate_basic_encoded(encoded: &str, user_db: &UserDb) -> Option<User> {
    let (username, password) = basic_pair(encoded)?;
    validate_password(&username, &password, user_db).await
}

/// The account's password, where a password is enough.
///
/// An account with MFA is refused: docker cannot ask for a code, and Gatehouse would not let the password alone in either.
/// While `GATEHOUSE_REQUIRE_ADMIN_MFA` is on, an administrator without MFA is no administrator here, as in Gatehouse.
async fn validate_password(username: &str, password: &str, user_db: &UserDb) -> Option<User> {
    let mut user = user_db.validate(username, password).await?;
    if user.mfa_enabled {
        quench_log::warn!(
            "docker login for {username} refused: the account has MFA, use an application token as the password"
        );
        return None;
    }
    if quench_core::env::is_or("GATEHOUSE_REQUIRE_ADMIN_MFA", false) {
        let mut roles = user.get_roles();
        if roles.contains(&Role::Admin) {
            roles.retain(|role| *role != Role::Admin);
            user.roles = quench_serde::to_value(&roles);
        }
    }
    Some(user)
}

#[derive(Deserialize)]
struct Exchanged {
    access_token: String,
}

/// An application token, exchanged at Gatehouse, which alone knows whether it still counts and what it may do.
///
/// The account that comes back holds what the exchanged token holds, not all its owner holds.
pub async fn validate_app_token(
    gatehouse: &str,
    username: &str,
    secret: &str,
    jwt: &JwtConfig,
    user_db: &UserDb,
) -> Option<User> {
    let claims = match exchange(gatehouse, secret).await {
        Ok(access_token) => jwt.decode_claims(&access_token).await.ok()?,
        Err(err) => {
            quench_log::warn!(
                "docker login for {username} with an application token failed: {err}"
            );
            return None;
        }
    };
    // The token must be the named account's: docker is told a name, and logs should be able to believe it.
    if claims.sub != username {
        return None;
    }
    let mut user = user_db.get_user(username).await?;
    if user.is_disabled() {
        return None;
    }
    let roles: Vec<Role> = claims
        .roles()
        .iter()
        .filter_map(|entry| Role::parse(entry))
        .collect();
    user.roles = quench_serde::to_value(&roles);
    user.permissions = quench_serde::to_value(&claims.permissions());
    Some(user)
}

async fn exchange(gatehouse: &str, secret: &str) -> quench_core::Result<String> {
    let tls_verify = quench_core::env::is_or("GATEHOUSE_TLS_VERIFY", true);
    let response = quench_client::transport::Client::builder()
        .danger_accept_invalid_certs(!tls_verify)
        .timeout(std::time::Duration::from_secs(10))
        .build()?
        .post(format!("{}/api/v1/token", gatehouse.trim_end_matches('/')))
        .form(&[("grant_type", "app_token"), ("app_token", secret)])
        .send()
        .await?;
    quench_core::ensure!(
        response.status().is_success(),
        "gatehouse answered {}",
        response.status()
    );
    Ok(response.json::<Exchanged>().await?.access_token)
}

pub fn register_routes() {
    let _ = handle as fn(_, _, _, _, _, _) -> _;
}
