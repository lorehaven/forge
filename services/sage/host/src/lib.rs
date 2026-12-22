//! Sage on a device, minus the screen: signs in to gatehouse, makes the app's requests as calls to the service with the
//! bearer, and reads the answer of a turn as it is written.
//!
//! Every request runs on a thread of its own and its messages go to the program through the function it gave
//! ([`Host::new`]); the program carries them to the thread of the views.

pub mod sse;
pub mod store;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gatehouse_client::{Error, Session};
use quench_client::multipart::{Form, Part};
use quench_client::transport::{Client, Method};
use quench_core::future::block_on;
use quench_core::stream::StreamExt;
use sage_app::{Msg, Request};
use sage_client::{Boxed, HttpRequest, HttpResponse, Transport};
use sage_core::StreamEvent;

pub use store::{Settings, Store};

/// Where Sage is under the server (`https://host/sage`).
pub const PREFIX: &str = "/sage";

/// The name gatehouse keeps this app's session under: one session per user and app, renewed rarely.
/// How often a waiting phone sign-in asks whether the phone has answered.
const PHONE_POLL: Duration = Duration::from_secs(2);

const CLIENT: &str = if cfg!(target_os = "android") {
    "sage-android"
} else {
    "sage-desktop"
};

/// How often a stream that is quiet looks at whether the person left.
const LOOK_MS: u64 = 250;

type Shared = Arc<Mutex<Option<Session>>>;
type Deliver = Arc<dyn Fn(Msg) + Send + Sync>;

fn lock(session: &Shared) -> std::sync::MutexGuard<'_, Option<Session>> {
    session.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A session that keeps its refresh token in `store`.
fn session_for(store: &Store, server: &str, token: &str) -> Session {
    let (keep, follow) = (store.clone(), store.clone());
    Session::resume(server, token)
        .keeping_tokens(move |t| keep.set_token(t))
        .following(move || follow.token())
}

/// Sends the client's requests with the session's bearer.
struct Bearer {
    session: Shared,
}

impl Bearer {
    fn call(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        let mut guard = lock(&self.session);
        let Some(session) = guard.as_mut() else {
            return Ok(HttpResponse {
                status: 401,
                body: String::new(),
            });
        };
        let url = format!("{}{PREFIX}{}", session.base(), request.path);
        let method = Method::from_bytes(request.method.as_bytes()).map_err(|e| e.to_string())?;
        let sent = session.call(request.method, &request.path, false, |client, token| {
            let call = client.request(method.clone(), &url).bearer_auth(token);
            match &request.body {
                Some(body) => call
                    .header("content-type", "application/json")
                    .body(body.clone())
                    .send(),
                None => call.send(),
            }
        });
        // The body is read after the session is let go: another request need not wait for it.
        drop(guard);
        match sent {
            Ok(response) => {
                // `Session::call` has already renewed the token and tried again: a 401 that is left is this route
                // refusing the call, not the session being over (that is `Error::Unauthorized`, below). Saying
                // "signed out" for it would send the person to the sign-in again and again.
                let status = match response.status().as_u16() {
                    401 => 403,
                    other => other,
                };
                Ok(HttpResponse {
                    status,
                    body: response.text().unwrap_or_default(),
                })
            }
            Err(Error::Unauthorized) => Ok(HttpResponse {
                status: 401,
                body: String::new(),
            }),
            Err(e) => Err(e.to_string()),
        }
    }
}

impl Transport for Bearer {
    fn send(&self, request: HttpRequest) -> Boxed<'_, Result<HttpResponse, String>> {
        // The call blocks the thread the request runs on, which is what that thread is for.
        let answer = self.call(&request);
        Box::pin(async move { answer })
    }
}

/// The program's side of Sage.
pub struct Host {
    store: Store,
    session: Shared,
    deliver: Deliver,
    /// Set to end the turn's stream that is being read.
    reading: Mutex<Arc<AtomicBool>>,
    /// Set to stop the phone sign-in that is waiting.
    phone_stop: Mutex<Arc<AtomicBool>>,
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host")
            .field("store", &self.store)
            .finish_non_exhaustive()
    }
}

impl Host {
    /// With the session an earlier run left, if there is one. `deliver` is called from other threads with what the app is to be
    /// told.
    pub fn new(store: Store, deliver: impl Fn(Msg) + Send + Sync + 'static) -> Arc<Self> {
        let settings = store.settings();
        let session = match store.token() {
            Some(token) if !settings.server.is_empty() => {
                Some(session_for(&store, &settings.server, &token))
            }
            _ => None,
        };
        Arc::new(Self {
            store,
            session: Arc::new(Mutex::new(session)),
            deliver: Arc::new(deliver),
            reading: Mutex::new(Arc::new(AtomicBool::new(true))),
            phone_stop: Mutex::new(Arc::new(AtomicBool::new(true))),
        })
    }

    /// Whether anyone is signed in.
    #[must_use]
    pub fn signed_in(&self) -> bool {
        lock(&self.session).is_some()
    }

    #[must_use]
    pub fn settings(&self) -> Settings {
        self.store.settings()
    }

    fn tell(&self, msg: Msg) {
        (self.deliver)(msg);
    }

    /// The whole address of a page of the service (`path` is below its prefix), as a person outside the app would open it.
    #[must_use]
    pub fn public_url(&self, path: &str) -> Option<String> {
        let guard = lock(&self.session);
        guard
            .as_ref()
            .map(|session| format!("{}{PREFIX}{path}", session.base()))
    }

    /// Does what the app asks, off the calling thread; the answers come through `deliver`.
    pub fn request(self: &Arc<Self>, request: Request) {
        match request {
            Request::Language(code) => {
                let mut settings = self.store.settings();
                settings.language = code;
                self.store.set_settings(&settings);
            }
            Request::StopStream => self.stop_reading(),
            Request::SignOut => {
                self.stop_reading();
                *lock(&self.session) = None;
                self.store.clear_token();
            }
            Request::SignIn {
                server,
                username,
                password,
                code,
            } => {
                let host = Arc::clone(self);
                std::thread::spawn(move || host.sign_in(&server, &username, &password, &code));
            }
            Request::PhoneSignIn { server } => {
                // One at a time: a new try ends the one still waiting.
                let stop = Arc::new(AtomicBool::new(false));
                {
                    let mut current = self
                        .phone_stop
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    current.store(true, Ordering::SeqCst);
                    *current = Arc::clone(&stop);
                }
                let host = Arc::clone(self);
                std::thread::spawn(move || host.phone_sign_in(&server, &stop));
            }
            Request::PhoneCancel => self
                .phone_stop
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .store(true, Ordering::SeqCst),
            other => {
                let host = Arc::clone(self);
                std::thread::spawn(move || host.run(other));
            }
        }
    }

    fn phone_sign_in(&self, server: &str, stop: &AtomicBool) {
        let result = gatehouse_client::phone_sign_in(
            server,
            CLIENT,
            |request| {
                self.tell(Msg::PhoneNumber {
                    number: request.number.clone(),
                    link: request.link.clone(),
                });
            },
            || stop.load(Ordering::SeqCst),
            PHONE_POLL,
        );
        match result {
            Ok(session) => {
                let name = session.username().unwrap_or_default().to_string();
                self.signed_in_with(session, &name);
            }
            // Giving up is not a failure to explain.
            Err(_) if stop.load(Ordering::SeqCst) => self.tell(Msg::SignInFailed(String::new())),
            Err(e) => self.tell(Msg::SignInFailed(e.to_string())),
        }
    }

    fn sign_in(&self, server: &str, username: &str, password: &str, code: &str) {
        match gatehouse_client::login_with_code(server, username, password, Some(CLIENT), code) {
            Ok(session) => self.signed_in_with(session, username),
            Err(e) => self.tell(Msg::SignInFailed(e.to_string())),
        }
    }

    /// Keeps the session of a sign-in that worked, however it was made (`username` empty only when nobody said who signed in).
    fn signed_in_with(&self, session: gatehouse_client::Session, username: &str) {
        self.store.set_token(session.refresh_token());
        let mut settings = self.store.settings();
        settings.server = session.base().to_string();
        if !username.is_empty() {
            settings.user = username.to_string();
        }
        self.store.set_settings(&settings);
        let (keep, follow) = (self.store.clone(), self.store.clone());
        *lock(&self.session) = Some(
            session
                .keeping_tokens(move |t| keep.set_token(t))
                .following(move || follow.token()),
        );
        self.tell(Msg::SignedIn);
    }

    /// One request of the app, and the turn it starts, if it starts one.
    fn run(self: &Arc<Self>, request: Request) {
        let client = sage_client::Client::new(Bearer {
            session: Arc::clone(&self.session),
        });
        for msg in block_on(client.execute(request)) {
            let started = match &msg {
                Msg::TurnStarted(id) => Some(id.clone()),
                _ => None,
            };
            if matches!(msg, Msg::SignedOut) {
                *lock(&self.session) = None;
                self.store.clear_token();
            }
            self.tell(msg);
            if let Some(id) = started {
                self.read_turn(id);
            }
        }
    }

    /// Uploads a file picked on the device to the composer (`POST /api/v1/files/staged`, multipart), and tells the app how it went.
    pub fn upload(
        self: &Arc<Self>,
        conversation_id: String,
        project_id: Option<String>,
        name: String,
        mime: String,
        bytes: Vec<u8>,
    ) {
        let host = Arc::clone(self);
        std::thread::spawn(move || {
            let msg = host.send_file(
                &conversation_id,
                project_id.as_deref(),
                &name,
                &mime,
                &bytes,
            );
            host.tell(msg);
        });
    }

    fn send_file(
        &self,
        conversation_id: &str,
        project_id: Option<&str>,
        name: &str,
        mime: &str,
        bytes: &[u8],
    ) -> Msg {
        let mut guard = lock(&self.session);
        let Some(session) = guard.as_mut() else {
            return Msg::SignedOut;
        };
        let url = format!("{}{PREFIX}/api/v1/files/staged", session.base());
        let sent = session.call("POST", "/api/v1/files/staged", true, |client, token| {
            let mut form = Form::new().text("conversation_id", conversation_id).part(
                "file",
                Part::bytes(bytes.to_vec()).file_name(name).mime_str(mime),
            );
            if let Some(project) = project_id {
                form = form.text("project_id", project);
            }
            client.post(&url).bearer_auth(token).multipart(form).send()
        });
        drop(guard);
        match sent {
            Ok(response) => {
                let status = response.status().as_u16();
                let body = response.text().unwrap_or_default();
                match status {
                    200..=201 => quench_serde::json::from_str(&body).map_or_else(
                        |_| Msg::Rejected(format!("{name}: the answer is unreadable")),
                        Msg::Attached,
                    ),
                    _ if body.trim().starts_with("api_error_") => {
                        Msg::Rejected(body.trim().to_string())
                    }
                    _ => Msg::Rejected(format!("{name}: the service answered {status}")),
                }
            }
            Err(Error::Unauthorized) => Msg::SignedOut,
            Err(e) => Msg::Failed(e.to_string()),
        }
    }

    fn stop_reading(&self) {
        self.reading
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .store(true, Ordering::SeqCst);
    }

    /// Reads the answer of a turn as it comes, on a thread of its own. An earlier stream still being read ends.
    fn read_turn(self: &Arc<Self>, id: String) {
        let mine = Arc::new(AtomicBool::new(false));
        {
            let mut slot = self.reading.lock().unwrap_or_else(PoisonError::into_inner);
            slot.store(true, Ordering::SeqCst);
            *slot = Arc::clone(&mine);
        }
        let host = Arc::clone(self);
        std::thread::spawn(move || {
            let outcome = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime.block_on(host.stream(&id, &mine)),
                Err(e) => Err(Problem::Other(format!("could not start the reader: {e}"))),
            };
            match outcome {
                Ok(Ended::Told | Ended::Left) => {}
                Ok(Ended::Closed) => host.tell(Msg::StreamEnded),
                Err(Problem::SignedOut) => host.tell(Msg::SignedOut),
                Err(Problem::Other(why)) => host.tell(Msg::Failed(why)),
            }
        });
    }

    /// The access token, renewed if it has run out.
    fn token(&self) -> Result<(String, String), Problem> {
        let mut guard = lock(&self.session);
        let session = guard.as_mut().ok_or(Problem::SignedOut)?;
        let token = session.fresh_token().map_err(|e| match e {
            Error::Unauthorized => Problem::SignedOut,
            other => Problem::Other(other.to_string()),
        })?;
        let base = session.base().to_string();
        drop(guard);
        Ok((base, token))
    }

    async fn stream(&self, id: &str, left: &AtomicBool) -> Result<Ended, Problem> {
        let (base, token) = self.token()?;
        let url = format!("{base}{PREFIX}/api/v1/turns/{id}/stream");
        let response = Client::new()
            .get(&url)
            .bearer_auth(&token)
            .header("accept", "text/event-stream")
            .send_streaming()
            .await
            .map_err(|e| Problem::Other(format!("cannot reach the service: {e}")))?;
        match response.status().as_u16() {
            200..=299 => {}
            401 => return Err(Problem::SignedOut),
            status => return Err(Problem::Other(format!("the service answered {status}"))),
        }
        let mut bytes = response.bytes_stream();
        let mut frames = sse::Frames::default();
        loop {
            if left.load(Ordering::SeqCst) {
                return Ok(Ended::Left);
            }
            let next =
                tokio::time::timeout(Duration::from_millis(LOOK_MS), StreamExt::next(&mut bytes))
                    .await;
            let chunk = match next {
                Err(_) => continue,
                Ok(None) => return Ok(Ended::Closed),
                Ok(Some(Ok(chunk))) => chunk,
                Ok(Some(Err(e))) => {
                    return Err(Problem::Other(format!("the answer was cut off: {e}")));
                }
            };
            for event in frames.push(&chunk) {
                let last = matches!(event, StreamEvent::Done(_) | StreamEvent::Failure(_));
                self.tell(Msg::Stream(event));
                if last {
                    return Ok(Ended::Told);
                }
            }
        }
    }
}

/// How a stream came to an end.
enum Ended {
    /// `done` or `failure` came.
    Told,
    /// The person left.
    Left,
    /// The connection closed without either.
    Closed,
}

enum Problem {
    SignedOut,
    Other(String),
}
