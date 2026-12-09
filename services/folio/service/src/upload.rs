//! Reading an upload: a document, as the `file` field of a `multipart/form-data` body (what the forge shell's
//! `<input type="file" data-upload-url>` sends).

use forge_docs::extract::{is_image_mime, is_readable_mime, mime_for_name};
use quench_http::multipart::Multipart;
use quench_http::prelude::http::StatusCode;
use quench_http::prelude::*;

/// What an upload may weigh, in megabytes, when `FOLIO_MAX_UPLOAD_MB` does not say.
const DEFAULT_UPLOAD_MB: usize = 300;

/// What an upload may weigh, in bytes (`FOLIO_MAX_UPLOAD_MB`, default 300). A book of 600 pages in a scanned-quality PDF is
/// 100 MB; the ingress in front of the service has to allow as much.
#[must_use]
pub fn max_upload() -> usize {
    quench_core::env::get_or("FOLIO_MAX_UPLOAD_MB", "")
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|mb| *mb > 0)
        .unwrap_or(DEFAULT_UPLOAD_MB)
        * 1024
        * 1024
}

/// A refusal for a body that went over `max_upload`: 413, in words, instead of the parser's.
#[must_use]
pub fn too_big(problem: &str) -> Refused {
    if problem.contains("exceeds") || problem.contains("too large") || problem.contains("limit") {
        Refused::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "The file is larger than {} MB, the most Folio takes. Split it, or add the chapters you need.",
                max_upload() / (1024 * 1024)
            ),
        )
    } else {
        Refused::new(StatusCode::BAD_REQUEST, problem)
    }
}

/// The file that was uploaded.
#[derive(Debug)]
pub struct Upload {
    pub name: String,
    pub mime: String,
    pub data: Vec<u8>,
}

/// Why an upload cannot be used.
#[derive(Debug, PartialEq, Eq)]
pub struct Refused {
    pub status: StatusCode,
    pub message: String,
}

impl Refused {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

/// The MIME type to read a file as: what its name says, else what the browser sent. `None` for a kind we cannot read.
#[must_use]
pub fn mime_of(name: &str, sent: &str) -> Option<String> {
    let by_name = mime_for_name(name).map(str::to_string);
    let sent = sent
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let mime = by_name
        .or_else(|| (!sent.is_empty() && sent != "application/octet-stream").then_some(sent))?;
    (is_readable_mime(&mime) || is_image_mime(&mime)).then_some(mime)
}

/// The `file` field of the body.
///
/// # Errors
/// When the body is not a multipart form, has no `file` field, is empty, or is a kind of file Folio cannot read.
pub async fn read(req: &mut Request) -> Result<Upload, Refused> {
    use quench_http::extract::FromRequest;
    let mut form = Multipart::from_request(req)
        .await
        .map_err(|e| too_big(&e.to_string()))?;
    let mut found: Option<(String, String, Vec<u8>)> = None;
    loop {
        match form.next_field().await {
            Ok(Some(field)) if field.name() == Some("file") => {
                let name = field.file_name().unwrap_or("document").to_string();
                let sent = field
                    .content_type()
                    .map(ToString::to_string)
                    .unwrap_or_default();
                let bytes = field.bytes().await.map_err(|e| too_big(&e.to_string()))?;
                found = Some((name, sent, bytes.to_vec()));
            }
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(e) => return Err(too_big(&e.to_string())),
        }
    }
    let Some((name, sent, data)) = found else {
        return Err(Refused::new(
            StatusCode::BAD_REQUEST,
            "no `file` field in the upload",
        ));
    };
    if data.is_empty() {
        return Err(Refused::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The file is empty.",
        ));
    }
    let Some(mime) = mime_of(&name, &sent) else {
        return Err(Refused::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Folio reads PDF, Word, PowerPoint, Markdown, text, HTML, CSV and pictures (PNG, JPEG, WebP).",
        ));
    };
    Ok(Upload { name, mime, data })
}

/// The request's upload, or why it cannot be used: for a route that answers the refusal itself, as JSON.
#[derive(Debug)]
pub struct Incoming(pub Result<Upload, Refused>);

#[quench_core::async_trait]
impl quench_http::extract::FromRequest for Incoming {
    async fn from_request(req: &mut Request) -> Result<Self, HttpError> {
        Ok(Self(read(req).await))
    }
}
