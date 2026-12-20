//! The app against a host.
//!
//! It asks for the data and for every change (`Request`) and is told what came (`Msg`). The host does the talking to the
//! service; the app owns the routes (`{base}/ui/home`, `/ui/books`, `/ui/books/{id}`, `/ui/authors`, `/ui/series`,
//! `/ui/tags`, `/ui/metadata`), the sidebar with the library chosen, and the language.

use std::cell::RefCell;
use std::rc::Rc;

use quench_ui::i18n::I18n;
use quench_ui::prelude::*;
use quench_ui::router::{History, RouteContext, Router, Routes};
use scriptorium_core::{
    Author, Book, BookDevice, BookPage, BookQuery, Device, DeviceDetail, Facet, Job, NewDevice,
    Progress, ReaderInfo, SeriesCard, SetProgress, StartJob,
};

use crate::screens::{self, Env};

/// Which list of names a request is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Authors,
    Series,
    Collections,
    Tags,
}

/// What the app asks its host for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Who the person is: once, when the app starts.
    Startup,
    /// The page of books a query names.
    Books(BookQuery),
    Book(String),
    /// The chapters of a book's EPUB and where the person was.
    Reader(String),
    /// The lists books are browsed by, of one library (a collection; "" is all of them).
    Facets(Kind, String),
    /// Put a picture the person chose (JPEG or PNG) as the cover of a book.
    SetCover {
        book: String,
        bytes: Vec<u8>,
    },
    /// Take off the cover of a book that was found online or chosen.
    RemoveCover(String),
    /// Put an author's name right by hand.
    RenameAuthor {
        id: String,
        given: String,
        surname: String,
    },
    /// The background job and its log from this offset.
    Job {
        from: u64,
    },
    /// Start the metadata sync.
    StartJob(StartJob),
    /// The person's devices.
    Devices,
    /// One device and its books.
    Device(String),
    /// Each device and whether it has this book.
    BookDevices(String),
    AddDevice(NewDevice),
    RemoveDevice(String),
    /// Put a book on a device's queue.
    Queue {
        device: String,
        book: String,
    },
    /// Take a book off a device, or off its queue.
    Unqueue {
        device: String,
        book: String,
    },
    /// The person reports a state or a position for a book.
    Progress {
        book: String,
        body: SetProgress,
    },
    /// The person chose a language (the host keeps it for next time).
    Language(String),
    /// The person chose a library (a collection; "" is all of them): the host keeps it for next time.
    Library(String),
}

/// What the host tells the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Msg {
    Me(String),
    Books(Box<BookPage>),
    Book(Box<Book>),
    Reader(Box<ReaderInfo>),
    /// Collections or tags (the authors and the series have messages of their own).
    Facets(Kind, Vec<Facet>),
    Authors(Vec<Author>),
    /// An author after their name was put right.
    Author(Box<Author>),
    Series(Vec<SeriesCard>),
    Job(Box<Job>),
    /// Whether the job was started (not when one is running already).
    Started(bool),
    Devices(Vec<Device>),
    Device(Box<DeviceDetail>),
    /// The devices and whether each has the book of this id.
    BookDevices(String, Vec<BookDevice>),
    /// A change of state was recorded.
    Progress(Box<Progress>),
    /// The service refused or failed a change; the text is for the person.
    Rejected(String),
    /// There is no such book.
    NotFound,
    /// The service could not be reached, or answered something else.
    Failed(String),
    /// The session ended: the person has to sign in again.
    SignedOut,
}

/// What the host knows that the app needs.
#[derive(Clone)]
pub struct Setup {
    /// The service's path prefix (`/scriptorium`), empty when it has none.
    pub base: String,
    /// The language to start in (`en-US`, `pl-PL`).
    pub language: String,
    /// The library chosen last time ("" is all of them).
    pub library: String,
    /// Where signing in starts (a full page load, not a route of the app).
    pub login_url: String,
    pub history: Rc<dyn History>,
}

impl std::fmt::Debug for Setup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Setup")
            .field("base", &self.base)
            .field("language", &self.language)
            .field("login_url", &self.login_url)
            .finish_non_exhaustive()
    }
}

/// The app and the function that feeds it.
pub struct Scriptorium {
    pub view: View,
    /// Hand every message from the host to this, on the thread of the views.
    pub deliver: Rc<dyn Fn(Msg)>,
}

impl std::fmt::Debug for Scriptorium {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scriptorium").finish_non_exhaustive()
    }
}

/// The languages, each with the name it is chosen by. The first is the fallback.
pub const LANGUAGES: [(&str, &str); 2] = [("en-US", "English"), ("pl-PL", "Polski")];

const CODES: [&str; 2] = ["en-US", "pl-PL"];

const LOCALES: [(&str, &str); 2] = [
    ("en-US", include_str!("../../service/i18n/en-US.ftl")),
    ("pl-PL", include_str!("../../service/i18n/pl-PL.ftl")),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Problem {
    Failed(String),
    SignedOut,
    NotFound,
}

/// What the screens read; the host's messages write it.
#[derive(Clone)]
pub(crate) struct State {
    pub me: Signal<String>,
    pub books: Signal<Option<BookPage>>,
    pub book: Signal<Option<Book>>,
    pub reader: Signal<Option<ReaderInfo>>,
    pub authors: Signal<Option<Vec<Author>>>,
    pub series: Signal<Option<Vec<SeriesCard>>>,
    pub job: Signal<Job>,
    pub job_log: Signal<String>,
    pub job_offset: Signal<u64>,
    pub collections: Signal<Option<Vec<Facet>>>,
    pub tags: Signal<Option<Vec<Facet>>>,
    pub devices: Signal<Option<Vec<Device>>>,
    pub device: Signal<Option<DeviceDetail>>,
    pub book_devices: Signal<Option<(String, Vec<BookDevice>)>>,
    pub problem: Signal<Option<Problem>>,
    /// A refused change, until the person does something else.
    pub notice: Signal<Option<String>>,
}

type Inbox = Rc<RefCell<Option<Rc<dyn Fn(Msg)>>>>;

/// Builds the app. The views are built when they are mounted.
#[must_use]
pub fn scriptorium(requests: Rc<dyn Fn(Request)>, setup: Setup) -> Scriptorium {
    let inbox: Inbox = Rc::default();
    let forward = Rc::clone(&inbox);
    let deliver: Rc<dyn Fn(Msg)> = Rc::new(move |m| {
        if let Some(f) = forward.borrow().clone() {
            f(m);
        }
    });
    let view = View::lazy(move || shell(&requests, &setup, &inbox));
    Scriptorium { view, deliver }
}

fn receive(state: &State, m: Msg) {
    match m {
        Msg::Me(name) => state.me.set(name),
        Msg::Books(page) => {
            state.problem.set(None);
            state.books.set(Some(*page));
        }
        Msg::Book(book) => {
            state.problem.set(None);
            state.notice.set(None);
            state.book.set(Some(*book));
        }
        Msg::Reader(info) => {
            state.problem.set(None);
            state.reader.set(Some(*info));
        }
        Msg::Devices(list) => {
            state.problem.set(None);
            state.devices.set(Some(list));
        }
        Msg::Device(detail) => {
            state.problem.set(None);
            state.notice.set(None);
            state.device.set(Some(*detail));
        }
        Msg::BookDevices(book, list) => state.book_devices.set(Some((book, list))),
        Msg::Facets(kind, list) => {
            state.problem.set(None);
            match kind {
                Kind::Collections => state.collections.set(Some(list)),
                Kind::Tags => state.tags.set(Some(list)),
                // Answered by `Msg::Authors` and `Msg::Series`.
                Kind::Authors | Kind::Series => {}
            }
        }
        Msg::Authors(list) => {
            state.problem.set(None);
            state.authors.set(Some(list));
        }
        Msg::Author(author) => {
            state.problem.set(None);
            state.notice.set(None);
            state.authors.update(|list| {
                if let Some(list) = list {
                    if let Some(slot) = list.iter_mut().find(|a| a.id == author.id) {
                        *slot = *author;
                    }
                    list.sort_by_cached_key(|a| {
                        (
                            a.surname.to_lowercase(),
                            a.given.to_lowercase(),
                            a.name.to_lowercase(),
                        )
                    });
                }
            });
        }
        Msg::Series(list) => {
            state.problem.set(None);
            state.series.set(Some(list));
        }
        Msg::Job(job) => {
            state.problem.set(None);
            let mut job = *job;
            if job.offset < state.job_offset.get_untracked() {
                state.job_log.set(std::mem::take(&mut job.log));
            } else if !job.log.is_empty() {
                let chunk = std::mem::take(&mut job.log);
                state.job_log.update(|log| log.push_str(&chunk));
            }
            state.job_offset.set(job.offset);
            state.job.set(job);
        }
        // The job is shown by `Msg::Job`; one that was running already is shown the same way.
        Msg::Started(_) => {}
        Msg::Progress(progress) => {
            state.notice.set(None);
            let apply = |book: &mut Book| {
                if book.id == progress.book_id {
                    book.status.clone_from(&progress.status);
                    book.percent = progress.percent;
                }
            };
            state.book.update(|book| {
                if let Some(book) = book.as_mut() {
                    apply(book);
                }
            });
            state.books.update(|page| {
                if let Some(page) = page.as_mut() {
                    page.books.iter_mut().for_each(apply);
                }
            });
        }
        Msg::Rejected(why) => state.notice.set(Some(why)),
        Msg::NotFound => state.problem.set(Some(Problem::NotFound)),
        Msg::Failed(why) => state.problem.set(Some(Problem::Failed(why))),
        Msg::SignedOut => state.problem.set(Some(Problem::SignedOut)),
    }
}

#[allow(clippy::too_many_lines)]
fn shell(requests: &Rc<dyn Fn(Request)>, setup: &Setup, inbox: &Inbox) -> View {
    let i18n = Rc::new(I18n::new(&LOCALES, &setup.language).expect("the translations parse"));
    let state = State {
        me: create_signal(String::new()),
        books: create_signal(None),
        book: create_signal(None),
        reader: create_signal(None),
        authors: create_signal(None),
        series: create_signal(None),
        job: create_signal(Job::default()),
        job_log: create_signal(String::new()),
        job_offset: create_signal(0),
        collections: create_signal(None),
        tags: create_signal(None),
        devices: create_signal(None),
        device: create_signal(None),
        book_devices: create_signal(None),
        problem: create_signal(None),
        notice: create_signal(None),
    };
    let router = Router::new(Rc::clone(&setup.history));
    router.provide();
    let base = setup.base.clone();

    {
        let state = state.clone();
        *inbox.borrow_mut() = Some(Rc::new(move |m: Msg| receive(&state, m)));
    }
    requests(Request::Startup);

    let env = Env {
        t: Rc::clone(&i18n),
        base: base.clone(),
        ask: Rc::clone(requests),
        scope: create_signal(setup.library.clone()),
    };
    // The libraries to choose from.
    requests(Request::Facets(Kind::Collections, String::new()));

    let library = {
        let (env, state) = (env.clone(), state.clone());
        move |ctx: &RouteContext| -> View {
            state.notice.set(None);
            screens::library(&env, &state, ctx.router())
        }
    };
    let book = {
        let (env, state) = (env.clone(), state.clone());
        move |ctx: &RouteContext| -> View {
            let id = ctx.param("id").unwrap_or_default();
            state.problem.set(None);
            state.notice.set(None);
            state.book.set(None);
            state.book_devices.set(None);
            (env.ask)(Request::Book(id.clone()));
            (env.ask)(Request::BookDevices(id.clone()));
            screens::book(&env, &state, id)
        }
    };
    let read = {
        let (env, state) = (env.clone(), state.clone());
        move |ctx: &RouteContext| -> View {
            let id = ctx.param("id").unwrap_or_default();
            state.problem.set(None);
            state.notice.set(None);
            state.reader.set(None);
            (env.ask)(Request::Reader(id.clone()));
            screens::reader(&env, &state, id)
        }
    };
    let devices = {
        let (env, state) = (env.clone(), state.clone());
        move |_: &RouteContext| -> View {
            state.problem.set(None);
            state.notice.set(None);
            (env.ask)(Request::Devices);
            crate::devices::devices(&env, &state)
        }
    };
    let device = {
        let (env, state) = (env.clone(), state.clone());
        move |ctx: &RouteContext| -> View {
            let id = ctx.param("id").unwrap_or_default();
            state.problem.set(None);
            state.notice.set(None);
            state.device.set(None);
            (env.ask)(Request::Device(id.clone()));
            crate::devices::device(&env, &state, ctx.router(), id)
        }
    };
    let metadata = {
        let (env, state) = (env.clone(), state.clone());
        move |_: &RouteContext| -> View {
            state.problem.set(None);
            state.notice.set(None);
            state.job_log.set(String::new());
            state.job_offset.set(0);
            screens::metadata(&env, &state)
        }
    };
    let facets = |kind: Kind| {
        let (env, state) = (env.clone(), state.clone());
        move |_: &RouteContext| -> View {
            state.problem.set(None);
            state.notice.set(None);
            // Asks again when another library is chosen.
            let (env, state) = (env.clone(), state.clone());
            View::dynamic(move || {
                (env.ask)(Request::Facets(kind, env.scope.get()));
                match kind {
                    Kind::Authors => state.authors.set(None),
                    Kind::Series => state.series.set(None),
                    Kind::Collections | Kind::Tags => state.tags.set(None),
                }
                screens::facets(&env, &state, kind)
            })
        }
    };
    let pages = Routes::new()
        .route(&format!("{base}/ui/home"), library.clone())
        .route(&format!("{base}/ui/home/"), library.clone())
        .route(&format!("{base}/ui"), library.clone())
        .route(&format!("{base}/ui/"), library.clone())
        .route(&format!("{base}/ui/books"), library)
        .route(&format!("{base}/ui/books/:id"), book)
        .route(&format!("{base}/ui/read/:id"), read)
        .route(&format!("{base}/ui/devices"), devices)
        .route(&format!("{base}/ui/devices/:id"), device)
        .route(&format!("{base}/ui/authors"), facets(Kind::Authors))
        .route(&format!("{base}/ui/series"), facets(Kind::Series))
        .route(&format!("{base}/ui/tags"), facets(Kind::Tags))
        .route(&format!("{base}/ui/metadata"), metadata)
        .not_found({
            let env = env.clone();
            move |_| screens::not_found(&env)
        });

    let bar = forge_shell::Bar {
        brand: forge_shell::Brand {
            name: "Scriptorium",
            icon: "archive",
        },
        image: Some(format!("{base}/ui/assets/favicon.png")),
        home: format!("{base}/ui/home"),
        spa: true,
        account: true,
        brand_in_bar: false,
        logout: format!("{base}/ui/logout"),
        on_logout: None,
        dashboard: true,
        languages: &CODES,
        on_language: {
            let requests = Rc::clone(requests);
            Rc::new(move |code| requests(Request::Language(code.to_string())))
        },
    };
    let top = {
        let (bar, i18n) = (bar.clone(), Rc::clone(&i18n));
        move || -> View { forge_shell::topbar(&bar, &i18n).into_view() }
    };

    let banner = {
        let (problem, notice, login) = (
            state.problem.clone(),
            state.notice.clone(),
            setup.login_url.clone(),
        );
        View::dynamic(move || match (problem.get(), notice.get()) {
            (Some(Problem::Failed(why)), _) => p()
                .attr("id", "problem")
                .class("fui-notice fui-notice-error")
                .text(why)
                .into_view(),
            (Some(Problem::SignedOut), _) => p()
                .attr("id", "problem")
                .class("fui-notice fui-notice-error")
                .child(span().text("Your session ended. "))
                .child(
                    a().attr("id", "sign-in")
                        .attr("href", login.clone())
                        .text("Sign in"),
                )
                .into_view(),
            (_, Some(why)) => p()
                .attr("id", "notice")
                .class("fui-notice fui-notice-error")
                .text(why)
                .into_view(),
            _ => View::Empty,
        })
    };

    div()
        .attr("id", "scriptorium")
        .class("fui-app fui-client")
        .child(forge_shell::sidebar(
            &bar,
            vec![screens::sidebar(&env, &state, &router)],
        ))
        .child(
            div()
                .class("fui-client-col")
                .child(View::dynamic(top))
                .child(
                    main()
                        .class("sc-main")
                        .child(banner)
                        .child(pages.view(&router)),
                ),
        )
        .into_view()
}
