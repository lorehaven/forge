//! The library and the reader. Everything is paged, nothing scrolls: an e-ink screen turns pages far better than it
//! follows a finger.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use quench_ui::prelude::*;
use scriptorium_core::Book;
use scriptorium_core::offline::{Change, Shelf};
use scriptorium_core::reader::{Locator, percent};
use scriptorium_reader::{
    Align, Epub, Item, Page, Run, Screen, page_at, paginate, position, words,
};

use crate::{Msg, Request};

type Measure = Rc<dyn Fn(&str, f32, bool) -> f32>;
type Opener = Rc<dyn Fn(&str) -> Option<Epub>>;
type Painter = Rc<dyn Fn(&str, &[u8])>;

/// What the program gives the app.
pub struct Setup {
    /// The server the sign-in offers.
    pub server: String,
    pub signed_in: bool,
    pub library: Vec<Book>,
    pub shelf: Shelf,
    /// The reader's text size in CSS pixels; 0 for the usual one.
    pub size: u32,
    /// Opens the EPUB of a book on the device.
    pub open: Opener,
    /// Gives the screen a picture by the name the pages use for it.
    pub picture: Painter,
    /// The width of a text at a size, bold or not.
    pub measure: Measure,
    /// Gives the keys back to the window. A button that was tapped keeps them, and once it is redrawn they would reach
    /// nobody.
    pub release: Rc<dyn Fn()>,
    /// The person's language as a tag (`pl-PL`); empty where it is not known. The words of the phone sign-in follow it.
    pub language: String,
    /// Whether the Signet app can be on this device (the Android program): the phone sign-in then offers to
    /// open it (`Request::OpenLink`).
    pub phone_app: bool,
}

impl std::fmt::Debug for Setup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Setup")
            .field("signed_in", &self.signed_in)
            .finish_non_exhaustive()
    }
}

/// The app: its view, where the program's messages go, and what the device's keys do (false: the key is not used,
/// and Back may leave the app).
pub struct Scriptorium {
    pub view: View,
    pub deliver: Rc<dyn Fn(Msg)>,
    pub key: Rc<dyn Fn(&str) -> bool>,
}

impl std::fmt::Debug for Scriptorium {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scriptorium").finish_non_exhaustive()
    }
}

const DEFAULT_SIZE: u32 = 19;
const SIZES: (u32, u32) = (13, 33);
/// The margins of a page of a book, and the line under it.
const SIDE: f32 = 22.0;
const TOP: f32 = 18.0;
const FOOT: f32 = 34.0;
/// What of the library's screen is not rows, and a row.
const HEAD: f32 = 176.0;
const ROW: f32 = 96.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    SignIn,
    Library,
    Reader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Device,
    All,
    Authors,
    Series,
}

/// The books of one author or series.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Group {
    tab: Tab,
    id: String,
    name: String,
}

struct Open {
    id: String,
    epub: Epub,
    chapter: usize,
    pages: Vec<Page>,
    page: usize,
    menu: bool,
}

struct Model {
    library: Vec<Book>,
    shelf: Shelf,
    tab: Tab,
    group: Option<Group>,
    query: String,
    /// Which screenful of the list.
    turn: usize,
    fetching: HashSet<String>,
    covers: HashSet<String>,
    notice: String,
    busy: bool,
    /// Width, height and the insets.
    screen: (f32, f32, [f32; 4]),
    size: u32,
    open: Option<Open>,
}

#[derive(Clone)]
struct App {
    model: Rc<RefCell<Model>>,
    place: Signal<Place>,
    /// Bumped when anything shown has changed.
    changed: Signal<u64>,
    ask: Rc<dyn Fn(Request)>,
    open: Opener,
    picture: Painter,
    measure: Measure,
    release: Rc<dyn Fn()>,
    signing: Signal<bool>,
    sign_in_error: Signal<String>,
    /// The number to type on the phone while a phone sign-in waits; empty otherwise.
    phone_number: Signal<String>,
    /// The link the phone app opens on while a phone sign-in waits; empty otherwise.
    phone_link: Signal<String>,
}

fn ordered(book: &Book) -> (String, String, i32, String) {
    (
        book.authors
            .first()
            .map_or_else(String::new, |a| a.name.to_lowercase()),
        book.series
            .as_ref()
            .map_or_else(String::new, |s| s.name.to_lowercase()),
        book.series_index.unwrap_or(0),
        book.title.to_lowercase(),
    )
}

fn button_(id: impl Into<String>, label: impl Into<String>, on: impl Fn() + 'static) -> Element {
    button()
        .attr("type", "button")
        .attr("id", id.into())
        .class("sm-button")
        .on_click(on)
        .text(label.into())
}

impl App {
    fn redraw(&self) {
        self.changed.update(|n| *n += 1);
    }

    fn change(&self, f: impl FnOnce(&mut Model)) {
        f(&mut self.model.borrow_mut());
        self.redraw();
    }

    /// A change made by a tap.
    fn tapped(&self, f: impl FnOnce(&mut Model)) {
        self.change(f);
        (self.release)();
    }

    fn go(&self, place: Place) {
        self.place.set(place);
        self.redraw();
        (self.release)();
    }

    /// The books the list is narrowed to, in order.
    fn listed(m: &Model) -> Vec<&Book> {
        let query = m.query.to_lowercase();
        let mut books: Vec<&Book> = m
            .library
            .iter()
            // What cannot be read here is not offered.
            .filter(|b| b.formats.iter().any(|f| f == "epub"))
            .filter(|b| match &m.group {
                Some(g) if g.tab == Tab::Authors => b.authors.iter().any(|a| a.id == g.id),
                Some(g) => b.series.as_ref().is_some_and(|s| s.id == g.id),
                None => m.tab != Tab::Device || m.shelf.holds(&b.id),
            })
            .filter(|b| {
                query.is_empty()
                    || b.title.to_lowercase().contains(&query)
                    || b.authors
                        .iter()
                        .any(|a| a.name.to_lowercase().contains(&query))
                    || b.series
                        .as_ref()
                        .is_some_and(|s| s.name.to_lowercase().contains(&query))
            })
            .collect();
        books.sort_by_cached_key(|b| ordered(b));
        books
    }

    /// The names of the Authors or Series tab, with how many books carry each.
    fn names(m: &Model) -> Vec<(String, String, usize)> {
        let query = m.query.to_lowercase();
        let mut found: BTreeMap<(String, String), (String, usize)> = BTreeMap::new();
        for book in m
            .library
            .iter()
            .filter(|b| b.formats.iter().any(|f| f == "epub"))
        {
            let facets: Vec<_> = if m.tab == Tab::Authors {
                book.authors.iter().collect()
            } else {
                book.series.iter().collect()
            };
            for facet in facets {
                if query.is_empty() || facet.name.to_lowercase().contains(&query) {
                    found
                        .entry((facet.name.to_lowercase(), facet.id.clone()))
                        .or_insert_with(|| (facet.name.clone(), 0))
                        .1 += 1;
                }
            }
        }
        found
            .into_iter()
            .map(|((_, id), (name, count))| (id, name, count))
            .collect()
    }

    fn rows(m: &Model) -> usize {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let rows = ((m.screen.1 - HEAD) / ROW).floor() as usize;
        rows.max(1)
    }

    /// Tapping a book: read it when it is here, fetch it when it is not.
    fn choose(&self, id: &str) {
        let here = self.model.borrow().shelf.holds(id);
        if here {
            self.read(id);
        } else if !self.model.borrow().fetching.contains(id) {
            self.tapped(|m| {
                m.fetching.insert(id.to_string());
            });
            (self.ask)(Request::Download(id.to_string()));
        }
    }

    fn screen_for(m: &Model) -> Screen {
        #[allow(clippy::cast_precision_loss)]
        Screen {
            width: SIDE.mul_add(-2.0, m.screen.0),
            height: m.screen.1 - TOP - FOOT,
            size: m.size as f32,
        }
    }

    /// Cuts a chapter of the open book into pages and hands the screen its pictures.
    fn lay(&self, open: &mut Open, chapter: usize) {
        let screen = Self::screen_for(&self.model.borrow());
        let blocks = open.epub.blocks(chapter);
        let epub = &mut open.epub;
        let picture = &self.picture;
        let measure = &self.measure;
        open.pages = paginate(&blocks, screen, &|t, s, b| measure(t, s, b), |name| {
            let bytes = epub.file(name)?;
            let size = scriptorium_reader::epub::image_size(&bytes)?;
            picture(&format!("epub:{name}"), &bytes);
            Some(size)
        });
        open.chapter = chapter;
        open.page = 0;
    }

    fn read(&self, id: &str) {
        let Some(epub) = (self.open)(id) else {
            self.change(|m| {
                m.notice = "This book cannot be opened: remove it and fetch it again".into();
            });
            return;
        };
        let place = self
            .model
            .borrow()
            .shelf
            .books
            .iter()
            .find(|b| b.book_id == id)
            .and_then(|b| b.locator.as_deref())
            .and_then(Locator::parse)
            .filter(|p| p.chapter < epub.chapters.len());
        let mut open = Open {
            id: id.to_string(),
            epub,
            chapter: 0,
            pages: Vec::new(),
            page: 0,
            menu: false,
        };
        self.lay(&mut open, place.map_or(0, |p| p.chapter));
        if let Some(place) = place {
            open.page = page_at(&open.pages, place.at);
        }
        self.model.borrow_mut().open = Some(open);
        self.go(Place::Reader);
    }

    /// Lays the open chapter out again, keeping the place (the text size or the screen changed).
    fn relay(&self) {
        (self.release)();
        let Some(mut open) = self.model.borrow_mut().open.take() else {
            return;
        };
        let at = position(&open.pages, open.page);
        let chapter = open.chapter;
        self.lay(&mut open, chapter);
        open.page = page_at(&open.pages, at);
        self.model.borrow_mut().open = Some(open);
        self.redraw();
    }

    /// One page on or back, into the next chapter when this one ends.
    fn turn(&self, forward: bool) {
        (self.release)();
        let Some(mut open) = self.model.borrow_mut().open.take() else {
            return;
        };
        open.menu = false;
        let moved = if forward && open.page + 1 < open.pages.len() {
            open.page += 1;
            true
        } else if forward && open.chapter + 1 < open.epub.chapters.len() {
            let next = open.chapter + 1;
            self.lay(&mut open, next);
            true
        } else if !forward && open.page > 0 {
            open.page -= 1;
            true
        } else if !forward && open.chapter > 0 {
            let before = open.chapter - 1;
            self.lay(&mut open, before);
            open.page = open.pages.len().saturating_sub(1);
            true
        } else {
            false
        };
        if moved {
            self.keep_place(&open);
        }
        self.model.borrow_mut().open = Some(open);
        self.redraw();
    }

    fn keep_place(&self, open: &Open) {
        let status = self
            .model
            .borrow()
            .shelf
            .books
            .iter()
            .find(|b| b.book_id == open.id)
            .map(|b| b.status.clone())
            .unwrap_or_default();
        // Reading a finished book again leaves it finished.
        if status == "read" {
            return;
        }
        let place = Locator {
            chapter: open.chapter,
            at: position(&open.pages, open.page),
        };
        let done =
            open.chapter + 1 == open.epub.chapters.len() && open.page + 1 == open.pages.len();
        let change = Change {
            status: Some(if done { "read" } else { "reading" }.into()),
            percent: Some(if done {
                100
            } else {
                percent(place, &open.epub.weights).min(99)
            }),
            locator: Some(place.format()),
        };
        (self.ask)(Request::Read {
            book: open.id.clone(),
            change,
        });
    }

    fn mark(&self, status: &str) {
        let Some(id) = self.model.borrow().open.as_ref().map(|o| o.id.clone()) else {
            return;
        };
        (self.ask)(Request::Read {
            book: id,
            change: Change {
                status: Some(status.into()),
                ..Change::default()
            },
        });
    }

    fn resize(&self, by: i32) {
        let size = self
            .model
            .borrow()
            .size
            .saturating_add_signed(by)
            .clamp(SIZES.0, SIZES.1);
        self.model.borrow_mut().size = size;
        (self.ask)(Request::Size(size));
        self.relay();
    }

    fn close(&self) {
        self.model.borrow_mut().open = None;
        (self.ask)(Request::Sync);
        self.go(Place::Library);
    }

    /// A key of the device: the page buttons turn pages, Back (Escape) closes what is open.
    fn key(&self, key: &str) -> bool {
        match self.place.get_untracked() {
            Place::Reader => match key {
                "PageDown" | "ArrowRight" | "ArrowDown" | " " => self.turn(true),
                "PageUp" | "ArrowLeft" | "ArrowUp" => self.turn(false),
                "Escape" => self.close(),
                _ => return false,
            },
            Place::Library => {
                let grouped = self.model.borrow().group.is_some();
                match key {
                    "Escape" if grouped => self.change(|m| {
                        m.group = None;
                        m.turn = 0;
                    }),
                    "PageDown" => self.change(|m| m.turn += 1),
                    "PageUp" => self.change(|m| m.turn = m.turn.saturating_sub(1)),
                    _ => return false,
                }
            }
            Place::SignIn => return false,
        }
        true
    }

    fn take(&self, msg: Msg) {
        match msg {
            Msg::SignedIn => {
                self.phone_number.set(String::new());
                self.phone_link.set(String::new());
                self.signing.set(false);
                self.sign_in_error.set(String::new());
                self.go(Place::Library);
                (self.ask)(Request::Refresh);
            }
            Msg::PhoneNumber { number, link } => {
                self.phone_link.set(link);
                self.phone_number.set(number);
            }
            Msg::SignInFailed(why) => {
                self.phone_number.set(String::new());
                self.phone_link.set(String::new());
                self.signing.set(false);
                self.sign_in_error.set(why);
            }
            Msg::SignedOut => {
                self.model.borrow_mut().open = None;
                self.go(Place::SignIn);
            }
            Msg::Library(books) => self.change(|m| m.library = books),
            Msg::Shelf(held) => {
                self.model.borrow_mut().shelf = held;
                // A page being read is not drawn again for this: it shows nothing of the shelf unless its menu is open.
                if self.model.borrow().open.as_ref().is_none_or(|o| o.menu) {
                    self.redraw();
                }
            }
            Msg::Fetching(id) => self.change(|m| {
                m.fetching.insert(id);
            }),
            Msg::Fetched(id) => self.change(|m| {
                m.fetching.remove(&id);
            }),
            Msg::Busy(busy) => {
                if self.place.get_untracked() == Place::Library {
                    self.change(|m| m.busy = busy);
                } else {
                    self.model.borrow_mut().busy = busy;
                }
            }
            Msg::Notice(text) => {
                let same = self.model.borrow().notice == text;
                if !same && self.place.get_untracked() == Place::Library {
                    self.change(|m| m.notice = text);
                } else {
                    self.model.borrow_mut().notice = text;
                }
            }
            Msg::Cover(_) => {
                if self.place.get_untracked() == Place::Library {
                    self.redraw();
                }
            }
            Msg::Screen {
                width,
                height,
                insets,
            } => {
                let screen = (width, height, insets);
                if self.model.borrow().screen != screen {
                    self.model.borrow_mut().screen = screen;
                    if self.model.borrow().open.is_some() {
                        self.relay();
                    } else {
                        self.redraw();
                    }
                }
            }
        }
    }
}

fn sign_in(app: &App, server: &str, language: &str, phone_app: bool) -> View {
    let ask = Rc::clone(&app.ask);
    let phone = {
        let (start_ask, cancel_ask) = (Rc::clone(&app.ask), Rc::clone(&app.ask));
        let ended = app.signing.clone();
        let open_ask = Rc::clone(&app.ask);
        forge_signin::Phone {
            text: forge_signin::PhoneText::for_language(language),
            link: app.phone_link.clone(),
            open: phone_app.then(|| {
                Rc::new(move |url| open_ask(Request::OpenLink(url))) as Rc<dyn Fn(String)>
            }),
            number: app.phone_number.clone(),
            start: Rc::new(move |server| start_ask(Request::PhoneSignIn { server })),
            cancel: Rc::new(move || {
                cancel_ask(Request::PhoneCancel);
                ended.set(false);
            }),
        }
    };
    forge_signin::form_with_phone(
        forge_signin::SignIn {
            app: "Scriptorium",
            server,
            ask_server: true,
        },
        app.signing.clone(),
        app.sign_in_error.clone(),
        Rc::new(move |c: forge_signin::Credentials| {
            ask(Request::SignIn {
                server: c.server,
                username: c.username,
                password: c.password,
                code: c.code,
            });
        }),
        Some(phone),
    )
}

fn row(app: &App, m: &Model, book: &Book) -> View {
    let local = m.shelf.books.iter().find(|l| l.book_id == book.id);
    let (status, pct) = local.map_or((book.status.as_str(), book.percent), |l| {
        (l.status.as_str(), l.percent)
    });
    let state = if m.fetching.contains(&book.id) {
        "Downloading…".to_string()
    } else {
        let read = match status {
            "read" => "Read".to_string(),
            "reading" => format!("{pct}%"),
            _ => String::new(),
        };
        match (local.is_some(), read.is_empty()) {
            (true, true) => "On device".into(),
            (true, false) => format!("On device · {read}"),
            (false, _) => read,
        }
    };
    let mut by = book
        .authors
        .first()
        .map_or_else(String::new, |a| a.name.clone());
    if let Some(series) = &book.series {
        by = format!("{by} · {}", series.name);
        if let Some(index) = book.series_index {
            by = format!("{by} #{index}");
        }
    }
    let (chosen, id) = (app.clone(), book.id.clone());
    let cover = if book.has_cover {
        img()
            .class("sm-cover")
            .attr("src", format!("cover:{}", book.id))
            .into_view()
    } else {
        div().class("sm-cover sm-nocover").into_view()
    };
    let remove = local.is_some().then(|| {
        let (app, id) = (app.clone(), book.id.clone());
        button_(format!("remove-{}", book.id), "✕", move || {
            (app.ask)(Request::Delete(id.clone()));
        })
    });
    div()
        .class("sm-row")
        .child(
            div()
                .class("sm-hit")
                .attr("id", format!("book-{}", book.id))
                .on_click(move || chosen.choose(&id))
                .child(cover)
                .child(
                    div()
                        .class("sm-words")
                        .child(div().class("sm-title").text(book.title.clone()))
                        .child(div().class("sm-by").text(by))
                        .child(div().class("sm-state").text(state)),
                ),
        )
        .child(remove)
        .into_view()
}

/// The list and its pager. Drawn again at every change; the search box above it is not, so it keeps the keyboard.
fn list(app: &App) -> View {
    let mut wanted = Vec::new();
    let view = {
        let m = app.model.borrow();
        let per = App::rows(&m);
        let names = m.group.is_none() && matches!(m.tab, Tab::Authors | Tab::Series);
        let (total, rows): (usize, Vec<View>) = if names {
            let found = App::names(&m);
            let turn = m.turn.min(found.len().saturating_sub(1) / per);
            let rows = found
                .iter()
                .skip(turn * per)
                .take(per)
                .map(|(id, name, count)| {
                    let (app, tab) = (app.clone(), m.tab);
                    let group = Group {
                        tab,
                        id: id.clone(),
                        name: name.clone(),
                    };
                    div()
                        .class("sm-row sm-name")
                        .attr("id", format!("group-{id}"))
                        .on_click(move || {
                            let group = group.clone();
                            app.tapped(|m| {
                                m.group = Some(group);
                                m.turn = 0;
                                m.query.clear();
                            });
                        })
                        .child(div().class("sm-title").text(name.clone()))
                        .child(div().class("sm-state").text(count.to_string()))
                        .into_view()
                })
                .collect();
            (found.len(), rows)
        } else {
            let found = App::listed(&m);
            let turn = m.turn.min(found.len().saturating_sub(1) / per);
            let shown: Vec<&&Book> = found.iter().skip(turn * per).take(per).collect();
            wanted.extend(
                shown
                    .iter()
                    .filter(|b| b.has_cover && !m.covers.contains(&b.id))
                    .map(|b| b.id.clone()),
            );
            let rows = shown.iter().map(|b| row(app, &m, b)).collect();
            (found.len(), rows)
        };
        let pages = total.saturating_sub(1) / per + 1;
        let turn = m.turn.min(pages - 1);
        let step = |id: &str, label: &str, to: usize| {
            let app = app.clone();
            button_(id, label, move || app.tapped(|m| m.turn = to))
        };
        let empty = (total == 0).then(|| {
            div().class("sm-empty").text(if m.busy {
                "Loading…"
            } else if m.tab == Tab::Device && m.group.is_none() {
                "No books on this device yet. Open All and tap one to download it."
            } else {
                "Nothing here."
            })
        });
        div()
            .class("sm-list")
            .child(m.group.as_ref().map(|g| {
                let app = app.clone();
                button_("ungroup", format!("‹ {}", g.name), move || {
                    app.tapped(|m| {
                        m.group = None;
                        m.turn = 0;
                    });
                })
            }))
            .child(empty)
            .children(rows)
            .child(
                div()
                    .class("sm-pager")
                    .child(step("prev", "‹ Previous", turn.saturating_sub(1)))
                    .child(span().text(format!("{} / {pages}", turn + 1)))
                    .child(step("next", "Next ›", (turn + 1).min(pages - 1))),
            )
            .into_view()
    };
    for id in wanted {
        app.model.borrow_mut().covers.insert(id.clone());
        (app.ask)(Request::Cover(id));
    }
    view
}

fn library(app: &App) -> View {
    let tabs = {
        let app = app.clone();
        View::dynamic(move || {
            let _ = app.changed.get();
            let current = app.model.borrow().tab;
            let tab = |id: &str, label: &str, tab: Tab| {
                let app = app.clone();
                let button = button_(id, label, move || {
                    app.tapped(|m| {
                        m.tab = tab;
                        m.group = None;
                        m.turn = 0;
                    });
                });
                if current == tab {
                    button.class("sm-on")
                } else {
                    button
                }
            };
            div()
                .class("sm-tabs")
                .child(tab("tab-device", "On device", Tab::Device))
                .child(tab("tab-all", "All", Tab::All))
                .child(tab("tab-authors", "Authors", Tab::Authors))
                .child(tab("tab-series", "Series", Tab::Series))
                .into_view()
        })
    };
    let notice = {
        let app = app.clone();
        View::dynamic(move || {
            let _ = app.changed.get();
            let m = app.model.borrow();
            let text = if m.notice.is_empty() && m.busy {
                "Syncing…".to_string()
            } else {
                m.notice.clone()
            };
            div().class("sm-notice").text(text).into_view()
        })
    };
    let (refresh, leave, typed) = (app.clone(), app.clone(), app.clone());
    let rows = app.clone();
    div()
        .class("sm-library")
        .child(
            div()
                .class("sm-bar")
                .child(h1().class("sm-h").text("Scriptorium"))
                .child(button_("refresh", "Sync", move || {
                    (refresh.ask)(Request::Refresh);
                }))
                .child(button_("sign-out", "Sign out", move || {
                    (leave.ask)(Request::SignOut);
                    leave.go(Place::SignIn);
                })),
        )
        .child(tabs)
        .child(
            input()
                .attr("type", "search")
                .attr("id", "search")
                .class("sm-search")
                .attr("placeholder", "Search")
                .attr("value", app.model.borrow().query.clone())
                .on_input(move |v| {
                    let v = v.to_string();
                    typed.change(|m| {
                        m.query = v;
                        m.turn = 0;
                    });
                }),
        )
        .child(notice)
        .child(View::dynamic(move || {
            let _ = rows.changed.get();
            list(&rows)
        }))
        .into_view()
}

fn face(run: &Run) -> View {
    let mut style = String::new();
    if run.bold {
        style.push_str("font-weight:700;");
    }
    if run.italic {
        style.push_str("font-style:italic;");
    }
    span()
        .attr("style", style)
        .text(run.text.clone())
        .into_view()
}

fn line(item: &Item) -> View {
    match item {
        Item::Line(line) => {
            let class = match line.align {
                Align::Start => "sm-line",
                Align::Center => "sm-line sm-centred",
                Align::End => "sm-line sm-right",
                Align::Justify => "sm-line sm-justified",
            };
            // A justified line is its words, spread over the width.
            let spans: Vec<View> = if line.align == Align::Justify {
                words(&line.spans)
                    .iter()
                    .map(|w| div().children(w.parts.iter().map(face)).into_view())
                    .collect()
            } else {
                line.spans.iter().map(face).collect()
            };
            div()
                .class(class)
                .attr(
                    "style",
                    format!(
                        "height:{}px;line-height:{}px;font-size:{}px;padding-left:{}px",
                        line.height, line.height, line.size, line.indent
                    ),
                )
                .children(spans)
                .into_view()
        }
        Item::Image {
            name,
            width,
            height,
        } => div()
            .class("sm-picture")
            .child(
                img()
                    .attr("src", format!("epub:{name}"))
                    .attr("style", format!("width:{width}px;height:{height}px")),
            )
            .into_view(),
        Item::Gap(height) => div()
            .attr("style", format!("height:{height}px"))
            .into_view(),
    }
}

fn reader(app: &App) -> View {
    let m = app.model.borrow();
    let Some(open) = &m.open else {
        return View::Empty;
    };
    let (width, height, _) = m.screen;
    let text: Vec<View> = open
        .pages
        .get(open.page)
        .map(|p| p.items.iter().map(line).collect())
        .unwrap_or_default();
    let place = Locator {
        chapter: open.chapter,
        at: position(&open.pages, open.page),
    };
    let foot = format!(
        "{}%   ·   page {} of {} in part {} of {}",
        percent(place, &open.epub.weights),
        open.page + 1,
        open.pages.len(),
        open.chapter + 1,
        open.epub.chapters.len()
    );
    // Three places to tap over the page: back on the left, the menu in the middle, on on the right.
    let zone = |id: &str, share: f32, on: Box<dyn Fn()>| {
        div()
            .attr("id", id.to_string())
            .attr(
                "style",
                format!("width:{}px;height:{height}px", (width * share).floor()),
            )
            .on_click(on)
    };
    let (back, middle, on) = (app.clone(), app.clone(), app.clone());
    let zones = div()
        .class("sm-zones")
        .child(zone("back-zone", 0.3, Box::new(move || back.turn(false))))
        .child(zone(
            "menu-zone",
            0.3,
            Box::new(move || {
                middle.tapped(|m| {
                    if let Some(open) = &mut m.open {
                        open.menu = !open.menu;
                    }
                });
            }),
        ))
        .child(zone("on-zone", 0.4, Box::new(move || on.turn(true))));
    let menu = open.menu.then(|| {
        let read = m
            .shelf
            .books
            .iter()
            .any(|b| b.book_id == open.id && b.status == "read");
        let (close, smaller, bigger, mark) = (app.clone(), app.clone(), app.clone(), app.clone());
        div()
            .class("sm-menu")
            // Less its own padding.
            .attr("style", format!("width:{}px", width - 24.0))
            .child(button_("close", "‹ Library", move || close.close()))
            .child(button_("smaller", "A−", move || smaller.resize(-2)))
            .child(button_("bigger", "A+", move || bigger.resize(2)))
            .child(button_(
                "mark",
                if read { "Mark unread" } else { "Mark read" },
                move || {
                    mark.mark(if read { "unread" } else { "read" });
                },
            ))
    });
    div()
        .class("sm-reader")
        .attr("style", format!("width:{width}px;height:{height}px"))
        .child(
            div()
                .class("sm-page")
                .attr(
                    "style",
                    format!(
                        "height:{}px;padding:{TOP}px {SIDE}px 0 {SIDE}px",
                        height - FOOT - TOP
                    ),
                )
                .children(text),
        )
        .child(
            div()
                .class("sm-foot")
                .attr("style", format!("height:{FOOT}px"))
                .text(foot),
        )
        .child(zones)
        .child(menu)
        .into_view()
}

/// The app, started from what is on the device.
#[must_use]
pub fn scriptorium(ask: Rc<dyn Fn(Request)>, setup: Setup) -> Scriptorium {
    let tab = if setup.shelf.books.is_empty() {
        Tab::All
    } else {
        Tab::Device
    };
    let app = App {
        model: Rc::new(RefCell::new(Model {
            library: setup.library,
            shelf: setup.shelf,
            tab,
            group: None,
            query: String::new(),
            turn: 0,
            fetching: HashSet::new(),
            covers: HashSet::new(),
            notice: String::new(),
            busy: false,
            screen: (400.0, 700.0, [0.0; 4]),
            size: if setup.size == 0 {
                DEFAULT_SIZE
            } else {
                setup.size
            },
            open: None,
        })),
        place: create_signal(if setup.signed_in {
            Place::Library
        } else {
            Place::SignIn
        }),
        changed: create_signal(0),
        ask,
        open: setup.open,
        picture: setup.picture,
        measure: setup.measure,
        release: setup.release,
        signing: create_signal(false),
        sign_in_error: create_signal(String::new()),
        phone_number: create_signal(String::new()),
        phone_link: create_signal(String::new()),
    };
    let server = setup.server;
    let (language, phone_app) = (setup.language, setup.phone_app);
    let shown = app.clone();
    let view = View::lazy(move || {
        View::dynamic(move || {
            let place = shown.place.get();
            // The page of a book is drawn again at every change; the other screens keep their fields and only
            // redraw their own changing parts.
            let inner = match place {
                Place::SignIn => sign_in(&shown, &server, &language, phone_app),
                Place::Library => library(&shown),
                Place::Reader => {
                    let shown = shown.clone();
                    View::dynamic(move || {
                        let _ = shown.changed.get();
                        reader(&shown)
                    })
                }
            };
            // Follows the screen: the system's bars are told of after the first screen is up.
            let frame = shown.clone();
            div()
                .attr_fn("style", move || {
                    let _ = frame.changed.get();
                    let [top, right, bottom, left] = frame.model.borrow().screen.2;
                    format!("padding:{top}px {right}px {bottom}px {left}px")
                })
                .child(inner)
                .into_view()
        })
    });
    let (to, keys) = (app.clone(), app);
    Scriptorium {
        view,
        deliver: Rc::new(move |msg| to.take(msg)),
        key: Rc::new(move |key| keys.key(key)),
    }
}
