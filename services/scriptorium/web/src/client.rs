//! The app's requests as calls to the API, and the answers as messages. Over whatever sends a request (the browser's
//! `fetch`, or a test's stand-in).

use std::future::Future;
use std::pin::Pin;

use quench_serde::json;
use quench_serde::{Deserialize, Serialize};
use scriptorium_app::live::Kind;
use scriptorium_app::{Msg, Request};
use scriptorium_core::{
    Author, Book, BookDevice, BookPage, Device, DeviceDetail, Facet, Job, Me, Progress, QueueBook,
    ReaderInfo, SeriesCard, Started,
};

/// A request to send, under the service's prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: &'static str,
    /// Under the service (`/api/v1/books`); the transport adds the prefix.
    pub path: String,
    pub body: Option<String>,
    /// A file to send as it is (a picture), instead of a JSON body.
    pub upload: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// A future that is not sent between threads: a page has one.
pub type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

/// What sends a request.
pub trait Transport {
    /// # Errors
    /// The reason it could not be sent (no network).
    fn send(&self, request: HttpRequest) -> Boxed<'_, Result<HttpResponse, String>>;
}

/// One path segment, percent-encoded.
#[must_use]
pub fn segment(s: &str) -> String {
    scriptorium_core::encode(s)
}

/// The service's path prefix from the page's own path: `/scriptorium/ui/home` is `/scriptorium`, `/ui/home` is no prefix.
#[must_use]
pub fn base_of(path: &str) -> String {
    let at = path
        .find("/ui/")
        .or_else(|| path.strip_suffix("/ui").map(str::len));
    at.map_or_else(String::new, |i| path[..i].trim_end_matches('/').to_string())
}

/// What went wrong with a call, as the app says it.
enum Failure {
    SignedOut,
    NotFound,
    Other(u16, String),
    Offline(String),
}

impl Failure {
    /// A read that did not work.
    fn read(self) -> Msg {
        match self {
            Self::SignedOut => Msg::SignedOut,
            Self::NotFound => Msg::NotFound,
            Self::Other(403, _) => Msg::Failed(
                "this account may not see Scriptorium: ask for access in gatehouse".into(),
            ),
            Self::Other(status, _) => Msg::Failed(format!("the service answered {status}")),
            Self::Offline(why) => Msg::Failed(format!("cannot reach the service: {why}")),
        }
    }

    /// A change that did not work: the service's own words when it gave some.
    fn write(self) -> Msg {
        match self {
            Self::SignedOut => Msg::SignedOut,
            Self::NotFound => Msg::Rejected("it is gone: someone removed it".into()),
            Self::Other(status, body) => Msg::Rejected(
                error_text(&body).unwrap_or_else(|| format!("the service answered {status}")),
            ),
            Self::Offline(why) => Msg::Failed(format!("cannot reach the service: {why}")),
        }
    }
}

#[derive(Deserialize)]
struct ApiError {
    error: String,
}

/// The `error` of the API's `{"error": "..."}`.
fn error_text(body: &str) -> Option<String> {
    json::from_str::<ApiError>(body).ok().map(|e| e.error)
}

/// The calls of one page.
pub struct Client<T: Transport> {
    transport: T,
}

impl<T: Transport> std::fmt::Debug for Client<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").finish_non_exhaustive()
    }
}

#[allow(
    clippy::future_not_send,
    reason = "a page runs on the browser's one thread: `Transport::send` answers a `Boxed` future, which is not `Send`"
)]
impl<T: Transport> Client<T> {
    pub const fn new(transport: T) -> Self {
        Self { transport }
    }

    async fn call(
        &self,
        method: &'static str,
        path: String,
        body: Option<String>,
    ) -> Result<String, Failure> {
        self.call_with(method, path, body, None).await
    }

    async fn call_with(
        &self,
        method: &'static str,
        path: String,
        body: Option<String>,
        upload: Option<Vec<u8>>,
    ) -> Result<String, Failure> {
        let response = self
            .transport
            .send(HttpRequest {
                method,
                path,
                body,
                upload,
            })
            .await
            .map_err(Failure::Offline)?;
        match response.status {
            200..=299 => Ok(response.body),
            401 => Err(Failure::SignedOut),
            404 => Err(Failure::NotFound),
            status => Err(Failure::Other(status, response.body)),
        }
    }

    async fn get<R: Deserialize>(&self, path: String) -> Result<R, Failure> {
        let body = self.call("GET", path, None).await?;
        json::from_str(&body)
            .map_err(|e| Failure::Offline(format!("the answer is unreadable: {e}")))
    }

    async fn send<B: Serialize, R: Deserialize>(
        &self,
        method: &'static str,
        path: String,
        body: &B,
    ) -> Result<R, Failure> {
        let text = self.call(method, path, Some(json::to_string(body))).await?;
        json::from_str(&text)
            .map_err(|e| Failure::Offline(format!("the answer is unreadable: {e}")))
    }

    /// A list of what books are browsed by.
    async fn facets(&self, kind: Kind, library: &str) -> Msg {
        let scope = if library.is_empty() {
            String::new()
        } else {
            format!("?collection={}", segment(library))
        };
        match kind {
            Kind::Authors => match self
                .get::<Vec<Author>>(format!("/api/v1/authors{scope}"))
                .await
            {
                Ok(list) => Msg::Authors(list),
                Err(failure) => failure.read(),
            },
            Kind::Series => match self
                .get::<Vec<SeriesCard>>(format!("/api/v1/series{scope}"))
                .await
            {
                Ok(list) => Msg::Series(list),
                Err(failure) => failure.read(),
            },
            Kind::Collections | Kind::Tags => {
                let path = if kind == Kind::Collections {
                    "/api/v1/collections".to_string()
                } else {
                    format!("/api/v1/tags{scope}")
                };
                match self.get::<Vec<Facet>>(path).await {
                    Ok(list) => Msg::Facets(kind, list),
                    Err(failure) => failure.read(),
                }
            }
        }
    }

    /// A cover put on a book, or taken off: the book as it is after.
    async fn change_cover(&self, request: Request) -> Msg {
        let done = match request {
            Request::SetCover { book, bytes } => {
                let path = format!("/api/v1/books/{}/cover", segment(&book));
                self.call_with("PUT", path, None, Some(bytes)).await
            }
            Request::RemoveCover(book) => {
                let path = format!("/api/v1/books/{}/cover", segment(&book));
                self.call("DELETE", path, None).await
            }
            _ => return Msg::Failed("not a change of cover".into()),
        };
        match done {
            Ok(text) => json::from_str::<Book>(&text).map_or_else(
                |e| Msg::Failed(format!("the answer is unreadable: {e}")),
                |book| Msg::Book(Box::new(book)),
            ),
            Err(failure) => failure.write(),
        }
    }

    async fn devices(&self) -> Msg {
        match self.get::<Vec<Device>>("/api/v1/devices".into()).await {
            Ok(list) => Msg::Devices(list),
            Err(failure) => failure.read(),
        }
    }

    /// The detail of a device, after a change to it.
    async fn device(&self, id: &str) -> Msg {
        match self
            .get::<DeviceDetail>(format!("/api/v1/devices/{}", segment(id)))
            .await
        {
            Ok(detail) => Msg::Device(Box::new(detail)),
            Err(failure) => failure.read(),
        }
    }

    async fn book_devices(&self, book: &str) -> Msg {
        match self
            .get::<Vec<BookDevice>>(format!("/api/v1/books/{}/devices", segment(book)))
            .await
        {
            Ok(list) => Msg::BookDevices(book.to_string(), list),
            Err(failure) => failure.read(),
        }
    }

    /// A change to the devices or to what one holds, and what the person sees of it after.
    async fn change_devices(&self, request: Request) -> Vec<Msg> {
        match request {
            Request::AddDevice(new) => {
                match self
                    .send::<_, Device>("POST", "/api/v1/devices".into(), &new)
                    .await
                {
                    Ok(_) => vec![self.devices().await],
                    Err(failure) => vec![failure.write()],
                }
            }
            Request::RemoveDevice(id) => {
                match self
                    .call("DELETE", format!("/api/v1/devices/{}", segment(&id)), None)
                    .await
                {
                    Ok(_) => vec![self.devices().await],
                    Err(failure) => vec![failure.write()],
                }
            }
            Request::Queue { device, book } => {
                let path = format!("/api/v1/devices/{}/books", segment(&device));
                let body = QueueBook {
                    book_id: book.clone(),
                    format: None,
                };
                match self
                    .send::<_, scriptorium_core::Holding>("POST", path, &body)
                    .await
                {
                    Ok(_) => vec![self.book_devices(&book).await, self.device(&device).await],
                    Err(failure) => vec![failure.write()],
                }
            }
            Request::Unqueue { device, book } => {
                let path = format!(
                    "/api/v1/devices/{}/books/{}",
                    segment(&device),
                    segment(&book)
                );
                match self.call("DELETE", path, None).await {
                    Ok(_) => vec![self.book_devices(&book).await, self.device(&device).await],
                    Err(failure) => vec![failure.write()],
                }
            }
            _ => vec![],
        }
    }

    /// What the host tells the app about a request. `Language` is the browser's own business.
    pub async fn execute(&self, request: Request) -> Vec<Msg> {
        match request {
            Request::Language(_) | Request::Library(_) => vec![],
            Request::Startup => match self.get::<Me>("/api/v1/me".into()).await {
                Ok(me) => vec![Msg::Me(me.username)],
                Err(Failure::SignedOut) => vec![Msg::SignedOut],
                Err(_) => vec![],
            },
            Request::Books(query) => {
                let q = query.to_query();
                let size = 48;
                let page = query.page.max(1);
                let paging = format!("page={page}&per_page={size}");
                let path = if q.is_empty() {
                    format!("/api/v1/books?{paging}")
                } else {
                    // `page` is in `q` already when it is not the first.
                    let q: String = q
                        .split('&')
                        .filter(|p| !p.starts_with("page="))
                        .collect::<Vec<_>>()
                        .join("&");
                    if q.is_empty() {
                        format!("/api/v1/books?{paging}")
                    } else {
                        format!("/api/v1/books?{q}&{paging}")
                    }
                };
                vec![match self.get::<BookPage>(path).await {
                    Ok(page) => Msg::Books(Box::new(page)),
                    Err(failure) => failure.read(),
                }]
            }
            Request::Book(id) => vec![match self
                .get::<Book>(format!("/api/v1/books/{}", segment(&id)))
                .await
            {
                Ok(book) => Msg::Book(Box::new(book)),
                Err(failure) => failure.read(),
            }],
            Request::Reader(id) => vec![match self
                .get::<ReaderInfo>(format!("/api/v1/books/{}/epub", segment(&id)))
                .await
            {
                Ok(info) => Msg::Reader(Box::new(info)),
                Err(failure) => failure.read(),
            }],
            Request::Facets(kind, library) => vec![self.facets(kind, &library).await],
            cover @ (Request::SetCover { .. } | Request::RemoveCover(_)) => {
                vec![self.change_cover(cover).await]
            }
            Request::RenameAuthor { id, given, surname } => vec![match self
                .send::<_, Author>(
                    "PUT",
                    format!("/api/v1/authors/{}", segment(&id)),
                    &scriptorium_core::RenameAuthor { given, surname },
                )
                .await
            {
                Ok(author) => Msg::Author(Box::new(author)),
                Err(failure) => failure.write(),
            }],
            Request::Job { from } => vec![match self
                .get::<Job>(format!("/api/v1/job?from={from}"))
                .await
            {
                Ok(job) => Msg::Job(Box::new(job)),
                Err(failure) => failure.read(),
            }],
            Request::StartJob(job) => vec![match self
                .send::<_, Started>("POST", "/api/v1/jobs".into(), &job)
                .await
            {
                Ok(started) => Msg::Started(started.started),
                // One is running already.
                Err(Failure::Other(409, _)) => Msg::Started(false),
                Err(failure) => failure.write(),
            }],
            Request::Devices => vec![self.devices().await],
            Request::Device(id) => vec![self.device(&id).await],
            Request::BookDevices(book) => vec![self.book_devices(&book).await],
            change @ (Request::AddDevice(_)
            | Request::RemoveDevice(_)
            | Request::Queue { .. }
            | Request::Unqueue { .. }) => self.change_devices(change).await,
            Request::Progress { book, body } => {
                let path = format!("/api/v1/books/{}/progress", segment(&book));
                vec![match self.send::<_, Progress>("PUT", path, &body).await {
                    Ok(progress) => Msg::Progress(Box::new(progress)),
                    Err(failure) => failure.write(),
                }]
            }
        }
    }
}
