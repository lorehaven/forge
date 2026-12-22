//! Scriptorium on a device, minus the screen. Everything the app shows comes first from the files on the device; the
//! service is asked on a thread of its own, and no failure to reach it ever signs the person out.

// `shelf` is the domain's word, and reads nothing like `self`.
#![allow(clippy::similar_names)]

pub mod store;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gatehouse_client::{Error, Session};
use quench_client::blocking::Response;
use quench_client::transport::Method;
use quench_serde::{DeserializeOwned, Serialize};
use scriptorium_core::offline::Change;
use scriptorium_core::reader::Locator;
use scriptorium_core::{Book, BookPage, Device, NewDevice, ReaderInfo, SyncReply, Wanted};
use scriptorium_mobile::{Msg, Request};

pub use store::{Settings, Store};

/// Where Scriptorium is under the server.
pub const PREFIX: &str = "/scriptorium";

/// How often a waiting phone sign-in asks whether the phone has answered.
const PHONE_POLL: Duration = Duration::from_secs(2);

/// The name gatehouse keeps this app's session under.
const CLIENT: &str = if cfg!(target_os = "android") {
    "scriptorium-android"
} else {
    "scriptorium-desktop"
};

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

/// Why a call did not give what was asked.
#[derive(Debug)]
enum Failure {
    /// Gatehouse no longer takes the session.
    SignedOut,
    /// No network, or the service is down: try again later.
    Offline,
    Status(u16),
}

/// What kind of device this is, as the service names them, and what to call it.
#[derive(Debug, Clone)]
pub struct DeviceName {
    pub kind: String,
    pub name: String,
}

type Deliver = Box<dyn Fn(Msg) + Send + Sync>;

struct Shared {
    store: Store,
    session: Mutex<Option<Session>>,
    /// Held while the shelf is read, changed and written back.
    shelf: Mutex<()>,
    device: DeviceName,
    deliver: Deliver,
    /// Set to stop the phone sign-in that is waiting.
    phone_stop: Mutex<Arc<AtomicBool>>,
}

impl Shared {
    fn tell(&self, msg: Msg) {
        (self.deliver)(msg);
    }

    fn session_for(&self, session: Session) -> Session {
        let (keep, follow) = (self.store.clone(), self.store.clone());
        session
            .keeping_tokens(move |t| keep.set_token(t))
            .following(move || follow.token())
    }

    fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&str>,
        transfer: bool,
    ) -> Result<Response, Failure> {
        let mut guard = lock(&self.session);
        let Some(session) = guard.as_mut() else {
            return Err(Failure::SignedOut);
        };
        let url = format!("{}{PREFIX}{path}", session.base());
        let verb = Method::from_bytes(method.as_bytes()).map_err(|_| Failure::Status(0))?;
        let sent = session.call(method, path, transfer, |client, token| {
            let call = client.request(verb.clone(), &url).bearer_auth(token);
            match &body {
                Some(body) => call
                    .header("content-type", "application/json")
                    .body((*body).to_string())
                    .send(),
                None => call.send(),
            }
        });
        drop(guard);
        match sent {
            Ok(response) => match response.status().as_u16() {
                200..=299 => Ok(response),
                502..=504 => Err(Failure::Offline),
                other => Err(Failure::Status(other)),
            },
            Err(Error::Unauthorized) => Err(Failure::SignedOut),
            Err(_) => Err(Failure::Offline),
        }
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, Failure> {
        let text = self
            .call("GET", path, None, false)?
            .text()
            .map_err(|_| Failure::Offline)?;
        quench_serde::json::from_str(&text).map_err(|_| Failure::Status(200))
    }

    fn post<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T, Failure> {
        let body = quench_serde::json::to_string(body);
        let text = self
            .call("POST", path, Some(&body), false)?
            .text()
            .map_err(|_| Failure::Offline)?;
        quench_serde::json::from_str(&text).map_err(|_| Failure::Status(200))
    }

    fn bytes(&self, path: &str) -> Result<Vec<u8>, Failure> {
        self.call("GET", path, None, true)?
            .bytes()
            .map(|b| b.to_vec())
            .map_err(|_| Failure::Offline)
    }

    fn failed(&self, failure: &Failure) {
        match failure {
            Failure::SignedOut => {
                *lock(&self.session) = None;
                self.store.clear_token();
                self.tell(Msg::SignedOut);
            }
            Failure::Offline => {
                self.tell(Msg::Notice("Offline: showing what is on the device".into()));
            }
            Failure::Status(status) => {
                self.tell(Msg::Notice(format!("The service answered {status}")));
            }
        }
    }

    fn library(&self) -> Result<(), Failure> {
        let mut books: Vec<Book> = Vec::new();
        for page in 1..=50 {
            let found: BookPage = self.get(&format!("/api/v1/books?per_page=200&page={page}"))?;
            let empty = found.books.is_empty();
            books.extend(found.books);
            if empty || i64::try_from(books.len()).unwrap_or(i64::MAX) >= found.total {
                break;
            }
        }
        self.store.set_library(&books);
        self.tell(Msg::Library(books));
        Ok(())
    }

    /// This device's id, registering it the first time.
    fn device(&self) -> Result<String, Failure> {
        let mut settings = self.store.settings();
        if settings.device.is_empty() {
            let device: Device = self.post(
                "/api/v1/devices",
                &NewDevice {
                    name: self.device.name.clone(),
                    kind: self.device.kind.clone(),
                },
            )?;
            settings.device = device.id;
            self.store.set_settings(&settings);
        }
        Ok(settings.device)
    }

    fn forget_device(&self) {
        let mut settings = self.store.settings();
        settings.device.clear();
        self.store.set_settings(&settings);
    }

    /// Tells the service what the device holds and what was read, then does what it asks.
    fn sync(&self) -> Result<(), Failure> {
        let device = self.device()?;
        let (request, pending) = {
            let _held = lock(&self.shelf);
            self.store.shelf().begin_sync()
        };
        let reply: SyncReply = match self.post(&format!("/api/v1/devices/{device}/sync"), &request)
        {
            // Taken off the list on the web: register again next time.
            Err(Failure::Status(404)) => {
                self.forget_device();
                return Err(Failure::Status(404));
            }
            other => other?,
        };
        let work = {
            let _held = lock(&self.shelf);
            let mut shelf = self.store.shelf();
            let work = shelf.finish_sync(&pending, &reply, now());
            for id in &work.remove {
                shelf.remove(id);
                let _ = std::fs::remove_file(self.store.book(id));
            }
            self.store.set_shelf(&shelf);
            self.tell(Msg::Shelf(shelf));
            work
        };
        for Wanted {
            book_id, format, ..
        } in work.download
        {
            if format == "epub" {
                self.download(&book_id)?;
            }
        }
        Ok(())
    }

    /// Takes over what the person did elsewhere, for the books on the device with nothing waiting to be sent.
    fn follow(&self) -> Result<(), Failure> {
        let library = self.store.library();
        let stale: Vec<(String, String, i32)> = {
            let _held = lock(&self.shelf);
            self.store
                .shelf()
                .books
                .iter()
                .filter(|local| local.at.is_none())
                .filter_map(|local| {
                    let book = library.iter().find(|b| b.id == local.book_id)?;
                    (book.status != local.status || book.percent != local.percent)
                        .then(|| (book.id.clone(), book.status.clone(), book.percent))
                })
                .collect()
        };
        for (id, status, percent) in stale {
            let locator = if status == "reading" {
                Some(self.place(&id)?)
            } else {
                None
            };
            let _held = lock(&self.shelf);
            let mut shelf = self.store.shelf();
            if let Some(local) = shelf
                .books
                .iter_mut()
                .find(|b| b.book_id == id && b.at.is_none())
            {
                local.status = status;
                local.percent = percent;
                local.locator = locator;
            }
            self.store.set_shelf(&shelf);
            self.tell(Msg::Shelf(shelf));
        }
        Ok(())
    }

    /// Where the service says the person is in a book, as a locator.
    fn place(&self, id: &str) -> Result<String, Failure> {
        let info: ReaderInfo = self.get(&format!("/api/v1/books/{id}/epub"))?;
        #[allow(clippy::cast_precision_loss)]
        let at = info.at as f32 / 1000.0;
        Ok(Locator {
            chapter: info.chapter,
            at,
        }
        .format())
    }

    fn download(&self, id: &str) -> Result<(), Failure> {
        self.tell(Msg::Fetching(id.to_string()));
        let done = self.fetch_book(id);
        self.tell(Msg::Fetched(id.to_string()));
        done
    }

    fn fetch_book(&self, id: &str) -> Result<(), Failure> {
        let bytes = self.bytes(&format!("/api/v1/books/{id}/file/epub"))?;
        if let Err(e) = self.store.keep(&self.store.book(id), &bytes) {
            self.tell(Msg::Notice(format!("The book cannot be saved: {e}")));
            return Ok(());
        }
        let known = self.store.library().into_iter().find(|b| b.id == id);
        let locator = match &known {
            Some(book) if book.status == "reading" => Some(self.place(id)?),
            _ => None,
        };
        let _held = lock(&self.shelf);
        let mut shelf = self.store.shelf();
        shelf.add(id, "epub");
        if let (Some(book), Some(local)) = (known, shelf.books.iter_mut().find(|b| b.book_id == id))
        {
            local.status = book.status;
            local.percent = book.percent;
            local.locator = locator;
        }
        self.store.set_shelf(&shelf);
        self.tell(Msg::Shelf(shelf));
        Ok(())
    }

    fn cover(&self, id: &str) {
        let path = self.store.cover(id);
        // A cover that cannot be had is left out, quietly.
        if !path.exists()
            && let Ok(bytes) = self.bytes(&format!("/api/v1/books/{id}/cover"))
            && self.store.keep(&path, &thumbnail(bytes)).is_ok()
        {
            self.tell(Msg::Cover(id.to_string()));
        }
    }

    fn work(&self, job: Job) {
        if lock(&self.session).is_none() {
            return;
        }
        self.tell(Msg::Busy(true));
        self.tell(Msg::Notice(String::new()));
        let done = match job {
            // What was read here goes first, so that the list fetched next already says so.
            Job::Refresh => self
                .sync()
                .and_then(|()| self.library())
                .and_then(|()| self.follow()),
            Job::Download(id) => self.download(&id).and_then(|()| self.sync()),
            Job::Sync => self.sync(),
        };
        if let Err(failure) = done {
            self.failed(&failure);
        }
        self.tell(Msg::Busy(false));
    }
}

/// What is done on the thread that talks to the service, one after another.
enum Job {
    Refresh,
    Download(String),
    Sync,
}

/// The program's side of the app.
pub struct Host {
    shared: Arc<Shared>,
    jobs: Sender<Job>,
    covers: Sender<String>,
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host")
            .field("store", &self.shared.store)
            .finish_non_exhaustive()
    }
}

impl Host {
    /// With the session an earlier run left, if there is one. `deliver` is called with what the app is to be told.
    pub fn new(
        store: Store,
        device: DeviceName,
        deliver: impl Fn(Msg) + Send + Sync + 'static,
    ) -> Self {
        let settings = store.settings();
        let token = store.token().filter(|_| !settings.server.is_empty());
        let shared = Arc::new(Shared {
            store,
            session: Mutex::new(None),
            shelf: Mutex::new(()),
            device,
            deliver: Box::new(deliver),
            phone_stop: Mutex::new(Arc::new(AtomicBool::new(true))),
        });
        if let Some(token) = token {
            let session = shared.session_for(Session::resume(&settings.server, &token));
            *lock(&shared.session) = Some(session);
        }
        let (jobs, todo) = channel::<Job>();
        let (covers, wanted) = channel::<String>();
        let worker = Arc::clone(&shared);
        std::thread::spawn(move || {
            for job in todo {
                worker.work(job);
            }
        });
        let painter = Arc::clone(&shared);
        std::thread::spawn(move || {
            for id in wanted {
                painter.cover(&id);
            }
        });
        Self {
            shared,
            jobs,
            covers,
        }
    }

    #[must_use]
    pub fn signed_in(&self) -> bool {
        lock(&self.shared.session).is_some()
    }

    #[must_use]
    pub fn store(&self) -> &Store {
        &self.shared.store
    }

    fn queue(&self, job: Job) {
        // The worker lives as long as the program.
        let _ = self.jobs.send(job);
    }

    /// Does what the app asks. What touches only the device is done at once; the rest is queued.
    pub fn request(&self, request: Request) {
        let store = &self.shared.store;
        match request {
            Request::SignIn {
                server,
                username,
                password,
                code,
            } => {
                let shared = Arc::clone(&self.shared);
                std::thread::spawn(move || sign_in(&shared, &server, &username, &password, &code));
            }
            Request::PhoneSignIn { server } => {
                // One at a time: a new try ends the one still waiting.
                let stop = Arc::new(AtomicBool::new(false));
                {
                    let mut current = lock(&self.shared.phone_stop);
                    current.store(true, Ordering::SeqCst);
                    *current = Arc::clone(&stop);
                }
                let shared = Arc::clone(&self.shared);
                std::thread::spawn(move || phone_sign_in(&shared, &server, &stop));
            }
            Request::PhoneCancel => lock(&self.shared.phone_stop).store(true, Ordering::SeqCst),
            Request::SignOut => {
                *lock(&self.shared.session) = None;
                store.clear_token();
            }
            Request::Refresh => self.queue(Job::Refresh),
            Request::Download(id) => self.queue(Job::Download(id)),
            Request::Delete(id) => {
                let _held = lock(&self.shared.shelf);
                let mut shelf = store.shelf();
                shelf.remove(&id);
                store.set_shelf(&shelf);
                let _ = std::fs::remove_file(store.book(&id));
                self.shared.tell(Msg::Shelf(shelf));
                self.queue(Job::Sync);
            }
            Request::Read { book, change } => self.record(&book, &change),
            Request::Sync => self.queue(Job::Sync),
            Request::Cover(id) => {
                let _ = self.covers.send(id);
            }
            // Opened by the program that has the screen, which can reach other apps.
            Request::OpenLink(_) => {}
            Request::Size(size) => {
                let mut settings = store.settings();
                settings.size = size;
                store.set_settings(&settings);
            }
        }
    }

    fn record(&self, book: &str, change: &Change) {
        let _held = lock(&self.shared.shelf);
        let mut shelf = self.shared.store.shelf();
        if shelf.record(book, change, now()) {
            self.shared.store.set_shelf(&shelf);
            self.shared.tell(Msg::Shelf(shelf));
        }
    }
}

/// The widest a kept cover is: the list shows it small, and every cover drawn stays in memory.
const THUMB: u32 = 168;

/// A cover shrunk to the size the list shows, as a PNG; as it came when it is small already or cannot be read.
#[must_use]
pub fn thumbnail(bytes: Vec<u8>) -> Vec<u8> {
    let Ok(image) = quench_image::decode(&bytes) else {
        return bytes;
    };
    if image.width <= THUMB {
        return bytes;
    }
    let (from_w, from_h) = (image.width as usize, image.height as usize);
    let width = THUMB as usize;
    let height = (from_h * width / from_w).max(1);
    let mut out = Vec::with_capacity(width * height * 4);
    // Each new pixel is the average of the ones it covers.
    for y in 0..height {
        let (top, bottom) = (
            y * from_h / height,
            ((y + 1) * from_h / height).max(y * from_h / height + 1),
        );
        for x in 0..width {
            let (left, right) = (x * from_w / width, (x + 1) * from_w / width);
            let mut sum = [0_usize; 4];
            for row in top..bottom {
                for pixel in image.rgba[(row * from_w + left) * 4..(row * from_w + right) * 4]
                    .as_chunks::<4>()
                    .0
                {
                    for (total, &value) in sum.iter_mut().zip(pixel) {
                        *total += usize::from(value);
                    }
                }
            }
            let count = (bottom - top) * (right - left);
            out.extend(sum.map(|total| u8::try_from(total / count).unwrap_or(u8::MAX)));
        }
    }
    #[allow(clippy::cast_possible_truncation)]
    quench_image::encode_png(THUMB, height as u32, &out)
}

fn sign_in(shared: &Shared, server: &str, username: &str, password: &str, code: &str) {
    match gatehouse_client::login_with_code(server, username, password, Some(CLIENT), code) {
        Ok(session) => signed_in_with(shared, session, username),
        Err(e) => shared.tell(Msg::SignInFailed(e.to_string())),
    }
}

fn phone_sign_in(shared: &Shared, server: &str, stop: &AtomicBool) {
    let result = gatehouse_client::phone_sign_in(
        server,
        CLIENT,
        |request| {
            shared.tell(Msg::PhoneNumber {
                number: request.number.clone(),
                link: request.link.clone(),
            });
        },
        || stop.load(Ordering::SeqCst),
        PHONE_POLL,
    );
    match result {
        Ok(session) => {
            // The server says who signed in; the old name is kept only where it did not.
            let username = session
                .username()
                .map_or_else(|| shared.store.settings().user, str::to_string);
            signed_in_with(shared, session, &username);
        }
        // Giving up is not a failure to explain.
        Err(_) if stop.load(Ordering::SeqCst) => shared.tell(Msg::SignInFailed(String::new())),
        Err(e) => shared.tell(Msg::SignInFailed(e.to_string())),
    }
}

/// Keeps the session of a sign-in that worked, however it was made.
fn signed_in_with(shared: &Shared, session: Session, username: &str) {
    shared.store.set_token(session.refresh_token());
    let mut settings = shared.store.settings();
    // Another person or server: the old registration is not theirs.
    if settings.user != username || settings.server != session.base() {
        settings.device.clear();
    }
    settings.server = session.base().to_string();
    settings.user = username.to_string();
    shared.store.set_settings(&settings);
    *lock(&shared.session) = Some(shared.session_for(session));
    shared.tell(Msg::SignedIn);
}
