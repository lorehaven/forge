use crate::domain::{RegistryConfig, service_url};
use quench_client::transport::RequestBuilder;
use quench_client::transport::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use quench_core::{Context, Result, bail};
use quench_serde::Deserialize;
use std::fmt::Write as _;
use std::path::Path;

#[derive(Debug, Deserialize)]
pub struct FileStorageInfo {
    pub name: String,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub quota_bytes: Option<u64>,
    #[serde(default)]
    pub used_bytes: Option<u64>,
    #[serde(default)]
    pub sync_enabled: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct DirectoryEntry {
    pub name: String,
    pub path: String,
    pub kind: String,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct ListResponse {
    pub storage: String,
    pub prefix: String,
    pub entries: Vec<DirectoryEntry>,
}

#[derive(Debug)]
pub struct FilesApi {
    client: quench_client::transport::Client,
    /// A Gatehouse access token, sent as `Authorization: Bearer` when there is one.
    token: Option<String>,
}

impl FilesApi {
    pub fn new(registry: &RegistryConfig) -> Result<Self> {
        let insecure = registry.docker.insecure_tls || registry.crates.insecure_tls;
        let client = quench_client::transport::Client::builder()
            .danger_accept_invalid_certs(insecure)
            .build()
            .context("failed to build HTTP client")?;
        Ok(Self {
            client,
            token: None,
        })
    }

    /// The access token the service wants when its authentication is on (see [`crate::auth`]).
    #[must_use]
    pub fn with_token(mut self, token: Option<String>) -> Self {
        self.token = token;
        self
    }

    fn authorize(&self, request: RequestBuilder) -> RequestBuilder {
        match &self.token {
            Some(token) => request.bearer_auth(token),
            None => request,
        }
    }

    pub async fn storages(&self, registry: &RegistryConfig) -> Result<Vec<FileStorageInfo>> {
        let url = base_url(registry, "/api/v1/files")?;
        let response = self.authorize(self.client.get(&url)).send().await?;
        ensure_success(&response, &url)?;
        Ok(response.json().await?)
    }

    /// One level of a folder. The service answers in pages (500 entries unless asked otherwise) and says there is
    /// another with a `Link: ...; rel="next"` header: the pages are followed, so a long folder is listed whole.
    pub async fn list(
        &self,
        registry: &RegistryConfig,
        storage: &str,
        prefix: &str,
    ) -> Result<ListResponse> {
        let mut all: Option<ListResponse> = None;
        let mut last: Option<String> = None;
        loop {
            let mut endpoint = format!(
                "/api/v1/files/{storage}?prefix={}",
                url_encode(prefix, true)
            );
            if let Some(last) = &last {
                let _ = write!(endpoint, "&last={}", url_encode(last, false));
            }
            let url = base_url(registry, &endpoint)?;
            let response = self.authorize(self.client.get(&url)).send().await?;
            ensure_success(&response, &url)?;
            let more = response
                .headers()
                .get("link")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.contains("rel=\"next\""));
            let page: ListResponse = response.json().await?;
            let next = page.entries.last().map(|entry| entry.path.clone());
            match &mut all {
                Some(all) => all.entries.extend(page.entries),
                None => all = Some(page),
            }
            // the cursor must move, or a service that repeats itself would keep this running
            match next {
                Some(next) if more && last.as_ref() != Some(&next) => last = Some(next),
                _ => break,
            }
        }
        all.context("the service sent no listing")
    }

    pub async fn upload(
        &self,
        registry: &RegistryConfig,
        storage: &str,
        remote_path: &str,
        bytes: Vec<u8>,
    ) -> Result<()> {
        let url = base_url(
            registry,
            &format!(
                "/api/v1/files/{storage}/file?path={}",
                url_encode(remote_path, false)
            ),
        )?;
        let response = self
            .authorize(
                self.client
                    .put(&url)
                    .header(CONTENT_TYPE, "application/octet-stream"),
            )
            .body(bytes)
            .send()
            .await?;
        ensure_success(&response, &url)
    }

    pub async fn preview(
        &self,
        registry: &RegistryConfig,
        storage: &str,
        path: &str,
    ) -> Result<Vec<u8>> {
        let url = base_url(
            registry,
            &format!(
                "/api/v1/files/{storage}/file?path={}&disposition=inline",
                url_encode(path, false)
            ),
        )?;
        let response = self.authorize(self.client.get(&url)).send().await?;
        ensure_success(&response, &url)?;
        Ok(response.bytes().await?.to_vec())
    }

    pub async fn delete_file(
        &self,
        registry: &RegistryConfig,
        storage: &str,
        path: &str,
    ) -> Result<()> {
        let url = base_url(
            registry,
            &format!(
                "/api/v1/files/{storage}/file?path={}",
                url_encode(path, false)
            ),
        )?;
        let response = self.authorize(self.client.delete(&url)).send().await?;
        ensure_success(&response, &url)
    }

    pub async fn download(
        &self,
        registry: &RegistryConfig,
        storage: &str,
        path: &str,
    ) -> Result<(Vec<u8>, Option<String>)> {
        let url = base_url(
            registry,
            &format!(
                "/api/v1/files/{storage}/file?path={}",
                url_encode(path, false)
            ),
        )?;
        let response = self.authorize(self.client.get(&url)).send().await?;
        ensure_success(&response, &url)?;
        let filename = filename_from_content_disposition(
            response
                .headers()
                .get(&CONTENT_DISPOSITION)
                .and_then(|value| value.to_str().ok()),
        );
        let data = response.bytes().await?.to_vec();
        Ok((data, filename))
    }
}

#[must_use]
pub fn filename_from_content_disposition(value: Option<&str>) -> Option<String> {
    let value = value?;
    for part in value.split(';') {
        let part = part.trim();
        if let Some(name) = part.strip_prefix("filename=") {
            return Some(name.trim_matches('"').to_string());
        }
    }
    None
}

fn ensure_success(response: &quench_client::transport::Response, url: &str) -> Result<()> {
    if response.status().is_success() {
        return Ok(());
    }
    let status = response.status().as_u16();
    let hint = if status == 401 || status == 403 {
        "\nthe service wants a sign-in for this: `warehouse login` (see `warehouse login --help`)"
    } else {
        ""
    };
    bail!("request failed: {} {}{hint}", response.status(), url)
}

pub fn base_url(registry: &RegistryConfig, endpoint: &str) -> Result<String> {
    let base = if !registry.files.url.trim().is_empty() {
        registry.files.url.as_str()
    } else if !registry.docker.url.trim().is_empty() {
        registry.docker.url.as_str()
    } else if !registry.crates.url.trim().is_empty() {
        registry.crates.url.as_str()
    } else {
        bail!("registry URL is empty");
    };
    service_url(base, &registry.base_path, endpoint)
}

#[must_use]
pub fn url_encode(value: &str, keep_slash: bool) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b'/' if keep_slash => out.push('/'),
            b' ' => out.push_str("%20"),
            _ => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

pub fn remote_path_for_upload(local_path: &str, remote_dir: Option<&str>) -> Result<String> {
    let filename = Path::new(local_path)
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| quench_core::err!("cannot determine filename for {}", local_path))?;

    let path = remote_dir.map_or_else(
        || filename.to_string(),
        |dir| {
            let dir = dir.trim().trim_matches('/');
            if dir.is_empty() {
                filename.to_string()
            } else {
                format!("{dir}/{filename}")
            }
        },
    );

    Ok(path)
}
