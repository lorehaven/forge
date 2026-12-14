//! Signing in to Gatehouse, for the commands whose service asks for a token (the files API of a Warehouse that has its
//! authentication on).
//!
//! The same scheme as `anvil`: `warehouse login` mints a long-lived, revocable application token and keeps it in a
//! git-ignored `.warehouse/secret.toml` (or `.warehouse.secret.toml` when there is no `.warehouse/`); every run
//! exchanges it for a short-lived access token. A CI job with no secret file sets `WAREHOUSE_APP_TOKEN` and
//! `WAREHOUSE_GATEHOUSE_URL`. Without credentials no token is sent, as before: a service with authentication off
//! needs none.

use gatehouse_auth::{Credentials, NewToken};
use quench_core::error::Context;
use quench_core::{Result, bail};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// The name of the secret file's directory: `.warehouse/`.
pub const TOOL: &str = "warehouse";

/// The stored credentials found from `dir` upwards, or - for a job with no secret file - `WAREHOUSE_APP_TOKEN` and
/// `WAREHOUSE_GATEHOUSE_URL` from the environment, which win.
///
/// # Errors
/// When the secret file cannot be read or parsed.
pub fn credentials_from(
    dir: &Path,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Option<Credentials>> {
    let from_env = |name: &str| {
        env(name)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    if let (Some(app_token), Some(gatehouse_url)) = (
        from_env("WAREHOUSE_APP_TOKEN"),
        from_env("WAREHOUSE_GATEHOUSE_URL"),
    ) {
        return Ok(Some(Credentials {
            gatehouse_url,
            app_token,
        }));
    }
    gatehouse_auth::load(TOOL, dir)
}

/// A short-lived access token for the credentials of this directory, or `None` when there are none.
///
/// # Errors
/// When Gatehouse cannot be reached or refuses the application token.
pub async fn access_token() -> Result<Option<String>> {
    let dir = std::env::current_dir().context("finding the working directory")?;
    let Some(credentials) = credentials_from(&dir, |name| std::env::var(name).ok())? else {
        return Ok(None);
    };
    // the Gatehouse client is a blocking one
    let token = tokio::task::spawn_blocking(move || gatehouse_auth::access_token(&credentials))
        .await
        .map_err(|e| quench_core::err!("the Gatehouse request did not finish: {e}"))??;
    Ok(Some(token))
}

/// What `warehouse login` was asked for.
#[derive(Debug, Default)]
pub struct Login {
    pub gatehouse_url: Option<String>,
    pub username: Option<String>,
    pub name: Option<String>,
    pub scope: Vec<String>,
    pub days: Option<i64>,
}

/// Signs in with a username and a password, mints an application token and stores it where the commands find it. The
/// password is used for this one call.
///
/// # Errors
/// When there is no Gatehouse URL, or Gatehouse refuses the login.
pub async fn login(request: Login) -> Result<PathBuf> {
    let dir = std::env::current_dir().context("finding the working directory")?;
    let stored = gatehouse_auth::load(TOOL, &dir)?.map(|stored| stored.gatehouse_url);
    let Some(url) = request.gatehouse_url.or(stored) else {
        bail!(
            "no Gatehouse URL: pass --gatehouse-url (Gatehouse with its base path, e.g. https://host/gatehouse)"
        );
    };
    let username = match request.username {
        Some(username) => username,
        None => prompt("Gatehouse username: ")?,
    };
    let name = request.name.unwrap_or_else(default_token_name);
    let (scope, days) = (request.scope, request.days);
    tokio::task::spawn_blocking(move || -> Result<PathBuf> {
        let password = gatehouse_auth::prompt_password("Password: ")?;
        let new = NewToken {
            name,
            scope,
            expires_in_days: days,
        };
        let credentials =
            gatehouse_auth::login_with_code(&url, &username, &password, &new, || {
                gatehouse_auth::prompt_password("Authenticator code: ")
            })?;
        gatehouse_auth::save(TOOL, &dir, &credentials)
    })
    .await
    .map_err(|e| quench_core::err!("the login did not finish: {e}"))?
}

fn default_token_name() -> String {
    let host = std::env::var("HOSTNAME")
        .ok()
        .filter(|host| !host.is_empty())
        .unwrap_or_else(|| "this machine".to_string());
    format!("warehouse on {host}")
}

fn prompt(label: &str) -> Result<String> {
    print!("{label}");
    io::stdout().flush().context("writing the prompt")?;
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .context("reading the answer")?;
    Ok(line.trim().to_string())
}
