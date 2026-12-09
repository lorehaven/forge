#![allow(clippy::too_long_first_doc_paragraph)]
//! A public web page as text. The address is checked before it is fetched, and again at every redirect: loopback, private,
//! link-local and cluster-internal targets are refused, so a link someone adds cannot make a service read the network it
//! runs in.

use std::net::IpAddr;
use std::time::Duration;

use crate::extract::Segment;

/// The largest page body read, in bytes.
const MAX_BYTES: usize = 8_000_000;
/// Redirect hops followed by hand, so each is checked.
const MAX_HOPS: usize = 4;

/// A page: its title and the text of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub url: String,
    pub title: String,
    pub text: String,
}

fn client() -> quench_client::transport::Client {
    quench_client::transport::Client::builder()
        .redirect(quench_client::transport::Redirect::None)
        .max_response_bytes(MAX_BYTES)
        .build()
        .unwrap_or_else(|_| quench_client::transport::Client::new())
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || (o[0] == 100 && (64..128).contains(&o[1]))
                || o[0] == 0)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_ip(IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80)
        }
    }
}

/// `(host, port)` of an http(s) URL; `None` for another scheme, credentials, or no host.
fn host_and_port(url: &str) -> Option<(String, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let default = match scheme.to_ascii_lowercase().as_str() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let (h, after) = inner.split_once(']')?;
        (h, after.strip_prefix(':'))
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        }
    };
    let port = match port {
        Some(p) => p.parse().ok()?,
        None => default,
    };
    Some((host.to_ascii_lowercase(), port))
}

/// Whether `url` may be fetched: http(s), and a public name or address.
#[must_use]
pub fn is_public_url(url: &str) -> bool {
    let Some((host, _)) = host_and_port(url) else {
        return false;
    };
    if let Ok(ip) = host.parse::<IpAddr>() {
        return is_public_ip(ip);
    }
    let host = host.trim_end_matches('.');
    if !host.contains('.') {
        return false;
    }
    ![
        ".local",
        ".localhost",
        ".internal",
        ".svc",
        ".cluster",
        ".lan",
        ".home.arpa",
        ".arda",
    ]
    .iter()
    .any(|suffix| host.ends_with(suffix))
}

/// Development and the tests fetch from loopback servers: `FETCH_ALLOW_PRIVATE=true` switches the address check off. Never
/// set it on a deployed service.
fn allow_private() -> bool {
    quench_core::env::is_or("FETCH_ALLOW_PRIVATE", false)
}

/// [`is_public_url`], and every address the name resolves to is public too.
async fn resolves_public(url: &str) -> bool {
    if allow_private() {
        return host_and_port(url).is_some();
    }
    if !is_public_url(url) {
        return false;
    }
    let Some((host, port)) = host_and_port(url) else {
        return false;
    };
    if host.parse::<IpAddr>().is_ok() {
        return true;
    }
    tokio::net::lookup_host((host.as_str(), port))
        .await
        .is_ok_and(|addrs| {
            let addrs: Vec<_> = addrs.collect();
            !addrs.is_empty() && addrs.iter().all(|a| is_public_ip(a.ip()))
        })
}

/// The absolute URL a `Location` header points at.
#[must_use]
pub fn redirect_target(current: &str, location: &str) -> Option<String> {
    if location.starts_with("http://") || location.starts_with("https://") {
        return Some(location.to_string());
    }
    let (scheme, rest) = current.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if let Some(path) = location.strip_prefix('/') {
        if path.starts_with('/') {
            return None;
        }
        return Some(format!("{scheme}://{authority}/{path}"));
    }
    let base = current.split(['?', '#']).next()?;
    let dir = base.rsplit_once('/').map(|(d, _)| d)?;
    if dir.len() < scheme.len() + 3 + authority.len() {
        return Some(format!("{scheme}://{authority}/{location}"));
    }
    Some(format!("{dir}/{location}"))
}

/// What a fetch brought: the body, and the type the server said it was.
struct Body {
    text: String,
    content_type: String,
}

async fn get(url: &str) -> Result<Body, String> {
    let client = client();
    let mut current = url.to_string();
    for _ in 0..=MAX_HOPS {
        if !resolves_public(&current).await {
            return Err("Not a public web address".to_string());
        }
        let response = client
            .get(&current)
            .header(
                "User-Agent",
                "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Folio",
            )
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(|e| format!("The page could not be fetched: {e}"))?;
        let status = response.status();
        if status.is_redirection() {
            let next = response
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .and_then(|loc| redirect_target(&current, loc));
            match next {
                Some(next) => {
                    current = next;
                    continue;
                }
                None => {
                    return Err(format!(
                        "HTTP {}: a redirect that goes nowhere",
                        status.as_u16()
                    ));
                }
            }
        }
        if !status.is_success() {
            return Err(format!("HTTP {}", status.as_u16()));
        }
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let text = response
            .text()
            .await
            .map_err(|e| format!("The page could not be read: {e}"))?;
        return Ok(Body { text, content_type });
    }
    Err("Too many redirects".to_string())
}

/// The page at `url` as text: its title and its readable paragraphs. HTML is flattened by the extractor; plain text and
/// markdown are taken as they are.
///
/// # Errors
/// When the address is not public, the page cannot be fetched, or it has no readable text.
pub async fn page(url: &str) -> Result<Page, String> {
    let url = url.trim();
    let body = get(url).await?;
    let (title, text) =
        if body.content_type.contains("html") || body.text.trim_start().starts_with('<') {
            let segments = crate::extract::extract_segments("text/html", body.text.as_bytes())?;
            let title = segments
                .first()
                .map(Segment::locator)
                .filter(|t| !t.is_empty())
                .unwrap_or_default();
            let text = segments
                .into_iter()
                .map(|s| s.text)
                .collect::<Vec<_>>()
                .join("\n\n");
            (title, text)
        } else if body.content_type.starts_with("text/") || body.content_type.is_empty() {
            (String::new(), body.text)
        } else {
            return Err(format!(
                "The address is {}, not a page: add the file itself instead",
                body.content_type
                    .split(';')
                    .next()
                    .unwrap_or("something else")
            ));
        };
    if text.trim().is_empty() {
        return Err("The page has no readable text".to_string());
    }
    let title = if title.is_empty() {
        url.trim_start_matches("https://")
            .trim_start_matches("http://")
            .to_string()
    } else {
        title
    };
    Ok(Page {
        url: url.to_string(),
        title,
        text,
    })
}
