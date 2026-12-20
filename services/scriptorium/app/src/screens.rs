//! The screens, as functions from the state to a view.

use std::cell::Cell;
use std::rc::Rc;

use quench_ui::i18n::I18n;
use quench_ui::prelude::*;
use quench_ui::router::{Router, link};
use scriptorium_core::{
    Author, Book, BookQuery, Facet, STATUSES, SeriesCard, SetProgress, StartJob, encode,
};

use crate::live::{Kind, Problem, Request, State};

/// What every screen needs of the app.
#[derive(Clone)]
pub struct Env {
    pub t: Rc<I18n>,
    pub base: String,
    pub ask: Rc<dyn Fn(Request)>,
    /// The library chosen (a collection; "" is all of them): what the lists and the books are of.
    pub scope: Signal<String>,
}

impl std::fmt::Debug for Env {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Env")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl Env {
    pub(crate) fn path(&self, rest: &str) -> String {
        format!("{}/ui{rest}", self.base)
    }

    pub(crate) fn api(&self, rest: &str) -> String {
        format!("{}/api/v1{rest}", self.base)
    }

    /// A list of books narrowed by `query`, as the address of the library screen.
    fn library(&self, query: &BookQuery) -> String {
        let q = query.to_query();
        if q.is_empty() {
            self.path("/books")
        } else {
            self.path(&format!("/books?{q}"))
        }
    }
}

pub(crate) fn waiting(env: &Env) -> View {
    p().attr("id", "waiting")
        .class("fui-empty")
        .text(env.t.t("ui_loading"))
        .into_view()
}

#[must_use]
pub fn not_found(env: &Env) -> View {
    div()
        .class("sc-page")
        .child(
            p().attr("id", "not-found")
                .class("fui-empty")
                .text(env.t.t("ui_not_found")),
        )
        .child(link(&env.path("/home")).text(env.t.t("ui_nav_library")))
        .into_view()
}

/// What goes under the brand in the side panel: the ways to browse.
#[must_use]
pub(crate) fn sidebar(env: &Env, state: &State, router: &Router) -> View {
    let (env, state, router) = (env.clone(), state.clone(), router.clone());
    View::dynamic(move || {
        let libraries = state.collections.get().unwrap_or_default();
        // A library that is gone (renamed, removed) is not kept as the choice.
        let chosen = env.scope.get_untracked();
        if !chosen.is_empty() && !libraries.is_empty() && !libraries.iter().any(|c| c.id == chosen)
        {
            env.scope.set(String::new());
            (env.ask)(Request::Library(String::new()));
        }
        let picker = {
            let (pick_env, scope) = (env.clone(), env.scope.clone());
            select()
                .attr("id", "library")
                .attr("aria-label", env.t.t("ui_library_label"))
                .class("sc-input sc-library")
                .on_input(move |v| {
                    pick_env.scope.set(v.to_string());
                    (pick_env.ask)(Request::Library(v.to_string()));
                })
                .child(
                    option()
                        .attr("value", "")
                        .attr_bool("selected", {
                            let scope = scope.clone();
                            move || scope.get().is_empty()
                        })
                        .text(env.t.t("ui_all_libraries")),
                )
                .children(libraries.iter().map(|c| {
                    let (id, scope) = (c.id.clone(), scope.clone());
                    option()
                        .attr("value", c.id.clone())
                        .attr_bool("selected", move || scope.get() == id)
                        .text(format!("{} ({})", c.name, c.count))
                        .into_view()
                }))
        };
        let here = router.location().path;
        let item = |path: &str, icon: &str, key: &str| {
            let href = env.path(path);
            let mut entry = link(&href)
                .class("fui-nav-item")
                .attr("data-nav", path.trim_start_matches('/').to_string())
                .child(forge_shell::icon(icon))
                .child(span().text(env.t.t(key)));
            if here == href || (path == "/books" && here == env.path("/home")) {
                entry = entry.attr("aria-current", "page").class("sc-current");
            }
            entry
        };
        div()
            .child(div().class("sc-picker").child(picker))
            .child(item("/books", "grid", "ui_nav_library"))
            .child(item("/authors", "users", "ui_nav_authors"))
            .child(item("/series", "layers", "ui_nav_series"))
            .child(item("/tags", "star", "ui_nav_tags"))
            .child(item("/devices", "cpu", "ui_nav_devices"))
            .child(item("/metadata", "refresh", "ui_nav_metadata"))
            .into_view()
    })
}

pub(crate) fn status_label(env: &Env, status: &str) -> String {
    env.t.t(&format!("ui_status_{status}"))
}

pub(crate) fn status_tone(status: &str) -> &'static str {
    match status {
        "read" => "green",
        "reading" => "blue",
        _ => "gray",
    }
}

pub(crate) fn badge(text: &str, tone: &str) -> Element {
    span()
        .class(format!("sc-badge sc-{tone}"))
        .text(text.to_string())
}

/// Where a book's cover is: with the time it was set where it is one found online or chosen, so a changed picture is not the old
/// one from the browser's cache.
fn cover_address(env: &Env, book: &Book) -> String {
    let base = env.api(&format!("/books/{}/cover", book.id));
    if book.cover_rev > 0 {
        format!("{base}?v={}", book.cover_rev)
    } else {
        base
    }
}

/// The buttons to choose a cover of one's own, and to take off one that was found online or chosen.
fn cover_tools(env: &Env, book: &Book) -> Element {
    let (ask, id) = (Rc::clone(&env.ask), book.id.clone());
    let choose = button()
        .attr("id", "change-cover")
        .attr("type", "button")
        .class("sc-btn")
        .text(env.t.t("ui_change_cover"))
        .on_click(move || {
            let (ask, id) = (Rc::clone(&ask), id.clone());
            // Must be asked for in the click itself, or the browser does not show the picker.
            quench_ui::platform::pick_files("image/jpeg,image/png", false, move |files| {
                if let Some(file) = files.into_iter().next() {
                    ask(Request::SetCover {
                        book: id,
                        bytes: file.bytes,
                    });
                }
            });
        });
    let mut tools = div().class("sc-actions sc-cover-tools").child(choose);
    if book.cover_rev > 0 {
        let (ask, id) = (Rc::clone(&env.ask), book.id.clone());
        tools = tools.child(
            button()
                .attr("id", "remove-cover")
                .attr("type", "button")
                .class("sc-btn")
                .text(env.t.t("ui_remove_cover"))
                .on_click(move || ask(Request::RemoveCover(id.clone()))),
        );
    }
    tools
}

fn cover(env: &Env, book: &Book, class: &str) -> Element {
    if book.has_cover {
        img()
            .class(format!("sc-cover {class}"))
            .attr("src", cover_address(env, book))
            .attr("alt", book.title.clone())
            .attr("loading", "lazy")
    } else {
        div()
            .class(format!("sc-cover sc-nocover {class}"))
            .child(span().text(book.title.chars().take(1).collect::<String>()))
    }
}

/// `Surname, G.` names of the authors of a book, each a link to that author's books.
fn author_links(env: &Env, book: &Book) -> Element {
    let mut line = span().class("sc-authors");
    for (i, author) in book.authors.iter().enumerate() {
        if i > 0 {
            line = line.child(span().text(", "));
        }
        let href = env.library(&BookQuery::default().with("author", &author.id));
        line = line.child(link(&href).class("sc-quiet").text(author.name.clone()));
    }
    line
}

fn series_label(book: &Book) -> Option<String> {
    let series = book.series.as_ref()?;
    Some(
        book.series_index
            .map_or_else(|| series.name.clone(), |n| format!("{} #{n}", series.name)),
    )
}

fn card(env: &Env, book: &Book) -> Element {
    let href = env.path(&format!("/books/{}", book.id));
    div()
        .class("sc-card")
        .attr("data-book", book.id.clone())
        .child(
            link(&href)
                .class("sc-card-cover")
                .attr("aria-label", book.title.clone())
                .child(cover(env, book, "")),
        )
        .child(
            div()
                .class("sc-card-body")
                .child(link(&href).class("sc-card-title").text(book.title.clone()))
                .child(author_links(env, book))
                .child(series_label(book).map(|s| p().class("sc-muted").text(s)))
                .child(progress_line(env, book)),
        )
}

fn progress_line(env: &Env, book: &Book) -> Element {
    let mut line = div().class("sc-progress-line");
    match book.status.as_str() {
        "unread" => {}
        status => line = line.child(badge(&status_label(env, status), status_tone(status))),
    }
    if book.status == "reading" {
        line = line.child(
            div()
                .class("sc-bar")
                .attr("role", "progressbar")
                .attr("aria-valuenow", book.percent.to_string())
                .child(
                    div()
                        .class("sc-bar-fill")
                        .attr("style", format!("width:{}%", book.percent)),
                ),
        );
    }
    line
}

// ── Library ──────────────────────────────────────────────────────────────────

/// The books, narrowed by what the address says (`?author=..&status=..&q=..&page=..`).
#[must_use]
pub(crate) fn library(env: &Env, state: &State, router: &Router) -> View {
    let (env, state, router) = (env.clone(), state.clone(), router.clone());
    // Follows the address: a new query asks again, and the list below follows the answer.
    View::dynamic(move || {
        let location = router.location();
        let query = BookQuery::from_pairs(&location.query_pairs());
        // The library chosen narrows the books, unless the address names a collection itself.
        let mut asked = query.clone();
        if asked.collection.is_empty() {
            asked.collection = env.scope.get();
        }
        (env.ask)(Request::Books(asked));
        state.books.set(None);
        let (env, state, router) = (env.clone(), state.clone(), router.clone());
        let shown = query.clone();
        div()
            .class("sc-page")
            .child(filters(&env, &router, &shown))
            .child(View::dynamic(move || results(&env, &state, &query)))
            .into_view()
    })
}

fn filters(env: &Env, router: &Router, query: &BookQuery) -> View {
    let search = {
        let (go_env, go_router, go_query) = (env.clone(), router.clone(), query.clone());
        let typed = create_signal(query.q.clone());
        let on_type = typed.clone();
        form()
            .attr("id", "search")
            .class("sc-search")
            .on_submit(move || {
                go_router
                    .navigate(&go_env.library(&go_query.with("q", typed.get_untracked().trim())));
            })
            .child(
                input()
                    .attr("type", "search")
                    .attr("id", "search-text")
                    .attr("name", "q")
                    .attr("value", query.q.clone())
                    .attr("placeholder", env.t.t("ui_search"))
                    .class("sc-input")
                    .on_input(move |v| on_type.set(v.to_string())),
            )
    };
    let mut chips = div().class("sc-chips");
    for (value, key) in [
        ("", "ui_status_all"),
        (STATUSES[1], "ui_status_reading"),
        (STATUSES[0], "ui_status_unread"),
        (STATUSES[2], "ui_status_read"),
    ] {
        let href = env.library(&query.with("status", value));
        let mut chip = link(&href)
            .class("sc-chip")
            .attr("data-status", if value.is_empty() { "all" } else { value })
            .text(env.t.t(key));
        if query.status == value {
            chip = chip.class("sc-chip-on").attr("aria-current", "true");
        }
        chips = chips.child(chip);
    }
    let mut head = div()
        .class("sc-head")
        .child(h1().text(env.t.t("ui_nav_library")))
        .child(search);
    if has_narrowing(query) {
        head = head.child(
            link(&env.library(&BookQuery::default()))
                .attr("id", "clear")
                .class("sc-quiet")
                .text(env.t.t("ui_clear_filters")),
        );
    }
    div().child(head).child(chips).into_view()
}

fn has_narrowing(query: &BookQuery) -> bool {
    [
        &query.q,
        &query.author,
        &query.series,
        &query.collection,
        &query.tag,
        &query.status,
    ]
    .iter()
    .any(|v| !v.is_empty())
}

const PER_PAGE: i64 = 48;

fn results(env: &Env, state: &State, query: &BookQuery) -> View {
    if state.problem.get() == Some(Problem::NotFound) {
        return not_found(env);
    }
    let Some(page) = state.books.get() else {
        return waiting(env);
    };
    if page.books.is_empty() {
        return p()
            .attr("id", "no-books")
            .class("fui-empty")
            .text(env.t.t("ui_no_books"))
            .into_view();
    }
    let cards = page.books.iter().map(|b| card(env, b).into_view());
    let last = ((page.total + PER_PAGE - 1) / PER_PAGE).max(1);
    let mut pager = div().class("sc-pager");
    if query.page > 1 {
        let mut before = query.clone();
        before.page = query.page - 1;
        pager = pager.child(
            link(&env.library(&before))
                .attr("id", "prev")
                .class("sc-btn")
                .text(env.t.t("ui_prev")),
        );
    }
    pager = pager.child(
        span()
            .class("sc-muted")
            .text(format!("{} / {}  ·  {}", query.page, last, page.total)),
    );
    if query.page < last {
        let mut after = query.clone();
        after.page = query.page + 1;
        pager = pager.child(
            link(&env.library(&after))
                .attr("id", "next")
                .class("sc-btn")
                .text(env.t.t("ui_next")),
        );
    }
    div()
        .child(div().class("sc-grid").children(cards))
        .child(pager)
        .into_view()
}

// ── Authors, series, collections, tags ───────────────────────────────────────

/// A list of names with how many books each holds, each a link to those books.
#[must_use]
pub(crate) fn facets(env: &Env, state: &State, kind: Kind) -> View {
    match kind {
        Kind::Authors => return authors(env, state),
        Kind::Series => return series(env, state),
        Kind::Collections | Kind::Tags => {}
    }
    let (env, state) = (env.clone(), state.clone());
    let (title_key, name) = ("ui_nav_tags", "tag");
    let list = {
        let env = env.clone();
        move || -> View {
            let Some(items) = state.tags.get() else {
                return waiting(&env);
            };
            if items.is_empty() {
                return p()
                    .class("fui-empty")
                    .text(env.t.t("ui_nothing_here"))
                    .into_view();
            }
            let rows = items.iter().map(|facet: &Facet| {
                let href = env.library(&BookQuery::default().with(name, &facet.id));
                link(&href)
                    .class("sc-facet")
                    .attr("data-facet", facet.id.clone())
                    .child(span().text(facet.name.clone()))
                    .child(span().class("sc-muted").text(facet.count.to_string()))
                    .into_view()
            });
            div().class("sc-facets").children(rows).into_view()
        }
    };
    div()
        .class("sc-page")
        .child(div().class("sc-head").child(h1().text(env.t.t(title_key))))
        .child(View::dynamic(list))
        .into_view()
}

// ── Reading ──────────────────────────────────────────────────────────────────

/// A chapter of a book's EPUB as the address the frame shows it from, starting `at` of the way down (0 to 1).
fn chapter_address(env: &Env, book: &str, path: &str, at: f64) -> String {
    let path: Vec<String> = path.split('/').map(encode).collect();
    env.api(&format!(
        "/books/{}/epub/{}?at={at}",
        encode(book),
        path.join("/")
    ))
}

/// The EPUB, a chapter at a time, in a frame. What the person has read is kept by the page inside the frame (see
/// `domain::epub` in the service), so this screen only chooses the chapter.
#[must_use]
pub(crate) fn reader(env: &Env, state: &State, id: String) -> View {
    let (env, state) = (env.clone(), state.clone());
    View::dynamic(move || {
        if state.problem.get() == Some(Problem::NotFound) {
            return not_found(&env);
        }
        let Some(info) = state.reader.get() else {
            return waiting(&env);
        };
        let current = create_signal((info.chapter, f64::from(info.at) / 1000.0));
        let jump = current.clone();
        let in_frame = current.clone();
        let options = info.chapters.iter().enumerate().map(|(index, _)| {
            let shown = current.clone();
            option()
                .attr("value", index.to_string())
                .attr_bool("selected", move || shown.get().0 == index)
                .text(format!("{} {}", env.t.t("ui_chapter"), index + 1))
                .into_view()
        });
        let chapters = info.chapters.clone();
        let (frame_env, book) = (env.clone(), id.clone());
        let frame = element("iframe")
            .attr("id", "reader-frame")
            .class("sc-frame")
            .attr("title", info.title.clone())
            .attr_fn("src", move || {
                let (index, at) = in_frame.get();
                chapters.get(index).map_or_else(String::new, |path| {
                    chapter_address(&frame_env, &book, path, at)
                })
            });
        div()
            .class("sc-reader")
            .child(
                div()
                    .class("sc-reader-bar")
                    .child(
                        link(&env.path(&format!("/books/{id}")))
                            .attr("id", "reader-back")
                            .class("sc-quiet")
                            .text(env.t.t("ui_back_to_book")),
                    )
                    .child(strong().class("sc-reader-title").text(info.title.clone()))
                    .child(
                        select()
                            .attr("id", "chapter")
                            .attr("aria-label", env.t.t("ui_jump_to"))
                            .class("sc-input sc-chapter")
                            .on_input(move |value| {
                                if let Ok(index) = value.parse::<usize>() {
                                    jump.set((index, 0.0));
                                }
                            })
                            .children(options),
                    ),
            )
            .child(frame)
            .into_view()
    })
}

// ── One book ─────────────────────────────────────────────────────────────────

fn report(env: &Env, book: &str, status: &str, id: &str, label: String, primary: bool) -> Element {
    let (ask, book, status) = (Rc::clone(&env.ask), book.to_string(), status.to_string());
    button()
        .attr("type", "button")
        .attr("id", id.to_string())
        .class(if primary {
            "sc-btn sc-primary"
        } else {
            "sc-btn"
        })
        .on_click(move || {
            ask(Request::Progress {
                book: book.clone(),
                body: SetProgress {
                    status: Some(status.clone()),
                    ..SetProgress::default()
                },
            });
        })
        .text(label)
}

#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "builds the whole book screen (facts, state, actions, downloads) as one view tree"
)]
pub(crate) fn book(env: &Env, state: &State, id: String) -> View {
    let (env, state) = (env.clone(), state.clone());
    View::dynamic(move || {
        if state.problem.get() == Some(Problem::NotFound) {
            return not_found(&env);
        }
        let Some(book) = state.book.get().filter(|b| b.id == id) else {
            return waiting(&env);
        };
        let mut facts = div().class("sc-facts");
        facts = facts.child(
            div()
                .child(span().class("sc-muted").text(env.t.t("ui_by")))
                .child(author_links(&env, &book)),
        );
        if let (Some(series), Some(label)) = (&book.series, series_label(&book)) {
            let href = env.library(&BookQuery::default().with("series", &series.id));
            facts = facts.child(
                div()
                    .child(span().class("sc-muted").text(env.t.t("ui_series")))
                    .child(link(&href).class("sc-quiet").text(label)),
            );
        }
        facts = facts.child(
            div()
                .child(span().class("sc-muted").text(env.t.t("ui_collection")))
                .child(span().text(book.collection.name.clone())),
        );
        if let Some(year) = book.year {
            facts = facts.child(
                div()
                    .child(span().class("sc-muted").text(env.t.t("ui_year")))
                    .child(span().text(year.to_string())),
            );
        }
        let tags = book.tags.iter().map(|tag| {
            link(&env.library(&BookQuery::default().with("tag", tag)))
                .class("sc-tag")
                .text(tag.clone())
                .into_view()
        });
        let downloads = book.formats.iter().map(|format| {
            a().class("sc-btn")
                .attr("data-format", format.clone())
                .attr(
                    "href",
                    env.api(&format!("/books/{}/file/{format}", book.id)),
                )
                .attr("download", "")
                .text(format!(
                    "{} {}",
                    env.t.t("ui_download"),
                    format.to_uppercase()
                ))
                .into_view()
        });
        let mut actions = div().class("sc-actions");
        if book.formats.iter().any(|f| f == "epub") {
            actions = actions.child(
                link(&env.path(&format!("/read/{}", book.id)))
                    .attr("id", "read")
                    .class("sc-btn sc-primary")
                    .text(env.t.t(if book.status == "reading" {
                        "ui_continue"
                    } else {
                        "ui_read"
                    })),
            );
        }
        if book.formats.iter().any(|f| f == "pdf") {
            actions = actions.child(
                a().attr("id", "open-pdf")
                    .class("sc-btn")
                    .attr(
                        "href",
                        env.api(&format!("/books/{}/file/pdf?inline=1", book.id)),
                    )
                    .attr("target", "_blank")
                    .attr("rel", "noopener")
                    .text(env.t.t("ui_open_pdf")),
            );
        }
        match book.status.as_str() {
            "read" => {
                actions = actions.child(report(
                    &env,
                    &book.id,
                    "unread",
                    "mark-unread",
                    env.t.t("ui_mark_unread"),
                    false,
                ));
            }
            "reading" => {
                actions = actions
                    .child(report(
                        &env,
                        &book.id,
                        "read",
                        "mark-read",
                        env.t.t("ui_mark_read"),
                        true,
                    ))
                    .child(report(
                        &env,
                        &book.id,
                        "unread",
                        "mark-unread",
                        env.t.t("ui_mark_unread"),
                        false,
                    ));
            }
            _ => {
                actions = actions
                    .child(report(
                        &env,
                        &book.id,
                        "reading",
                        "start-reading",
                        env.t.t("ui_start_reading"),
                        true,
                    ))
                    .child(report(
                        &env,
                        &book.id,
                        "read",
                        "mark-read",
                        env.t.t("ui_mark_read"),
                        false,
                    ));
            }
        }
        div()
            .class("sc-page sc-book")
            .attr("data-book", book.id.clone())
            .child(
                div().class("sc-crumbs").child(
                    link(&env.path("/books"))
                        .class("sc-quiet")
                        .text(env.t.t("ui_back")),
                ),
            )
            .child(
                div()
                    .class("sc-detail")
                    .child(cover(&env, &book, "sc-cover-large"))
                    .child(
                        div()
                            .class("sc-detail-body")
                            .child(h1().attr("id", "book-title").text(book.title.clone()))
                            .child(facts)
                            .child(
                                div()
                                    .class("sc-state")
                                    .attr("id", "book-state")
                                    .attr("data-status", book.status.clone())
                                    .child(badge(
                                        &status_label(&env, &book.status),
                                        status_tone(&book.status),
                                    ))
                                    .child((book.status == "reading").then(|| {
                                        span().class("sc-muted").text(format!("{}%", book.percent))
                                    })),
                            )
                            .child(actions)
                            .child(div().class("sc-tags").children(tags))
                            .child(div().class("sc-downloads").children(downloads))
                            .child(cover_tools(&env, &book))
                            .child(crate::devices::on_book(&env, &state, &book.id)),
                    ),
            )
            .into_view()
    })
}

/// Percent-encodes a value for use inside an address the app builds itself.
#[must_use]
pub fn quote(text: &str) -> String {
    encode(text)
}

// ── Authors and series ───────────────────────────────────────────────────────

/// The first letters of the given name and of the surname: what stands where there is no photo.
fn initials(author: &Author) -> String {
    let first = |text: &str| text.chars().next();
    let parts = [first(&author.given), first(&author.surname)];
    let letters: String = parts
        .into_iter()
        .flatten()
        .flat_map(char::to_uppercase)
        .collect();
    if letters.is_empty() {
        author
            .name
            .chars()
            .take(1)
            .flat_map(char::to_uppercase)
            .collect()
    } else {
        letters
    }
}

/// A text box that narrows a list as it is typed in. The words typed are in the signal.
fn filter_box(env: &Env, typed: &Signal<String>, placeholder_key: &str) -> Element {
    let on_type = typed.clone();
    input()
        .attr("type", "search")
        .attr("id", "filter")
        .attr("placeholder", env.t.t(placeholder_key))
        .class("sc-input sc-filter")
        .on_input(move |v| on_type.set(v.to_lowercase()))
}

fn photo(env: &Env, author: &Author) -> Element {
    if author.has_photo {
        img()
            .class("sc-photo")
            .attr("src", env.api(&format!("/authors/{}/photo", author.id)))
            .attr("alt", author.name.clone())
            .attr("loading", "lazy")
    } else {
        div()
            .class("sc-photo sc-nophoto")
            .child(span().text(initials(author)))
    }
}

/// An author's card with the name as two boxes to put right, and a button to keep it.
fn author_form(env: &Env, author: &Author) -> Element {
    let given = create_signal(author.given.clone());
    let surname = create_signal(author.surname.clone());
    let ask = Rc::clone(&env.ask);
    let id = author.id.clone();
    let (send_given, send_surname) = (given.clone(), surname.clone());
    form()
        .class("sc-card sc-person sc-person-edit")
        .attr("data-author-edit", author.id.clone())
        .on_submit(move || {
            ask(Request::RenameAuthor {
                id: id.clone(),
                given: send_given.get_untracked(),
                surname: send_surname.get_untracked(),
            });
        })
        .child(div().class("sc-card-cover").child(photo(env, author)))
        .child(
            input()
                .attr("type", "text")
                .attr("name", "surname")
                .attr("aria-label", env.t.t("ui_surname"))
                .attr("placeholder", env.t.t("ui_surname"))
                .attr("value", author.surname.clone())
                .class("sc-input")
                .on_input(move |v| surname.set(v.to_string())),
        )
        .child(
            input()
                .attr("type", "text")
                .attr("name", "given")
                .attr("aria-label", env.t.t("ui_given_names"))
                .attr("placeholder", env.t.t("ui_given_names"))
                .attr("value", author.given.clone())
                .class("sc-input")
                .on_input(move |v| given.set(v.to_string())),
        )
        .child(
            button()
                .attr("type", "submit")
                .class("sc-btn sc-primary")
                .text(env.t.t("ui_save")),
        )
}

fn author_card(env: &Env, author: &Author) -> Element {
    let href = env.library(&BookQuery::default().with("author", &author.id));
    let picture = photo(env, author);
    link(&href)
        .class("sc-card sc-person")
        .attr("data-author", author.id.clone())
        .child(div().class("sc-card-cover").child(picture))
        .child(
            div()
                .class("sc-card-body sc-person-body")
                .child(span().class("sc-card-title").text(author.name.clone()))
                .child(
                    p().class("sc-muted").text(
                        env.t
                            .tr("ui_books_n", &[("n", author.count.to_string().into())]),
                    ),
                ),
        )
}

/// The button that turns the cards into forms for the names, and back.
fn edit_toggle(env: &Env, editing: &Signal<bool>) -> Element {
    let (on, label) = (editing.clone(), editing.clone());
    let t = Rc::clone(&env.t);
    button()
        .attr("id", "edit-names")
        .attr("type", "button")
        .class("sc-btn")
        .on_click(move || on.set(!on.get_untracked()))
        .text_fn(move || {
            t.t(if label.get() {
                "ui_done"
            } else {
                "ui_edit_names"
            })
        })
}

/// The authors as cards, by surname, narrowed by what is typed.
pub(crate) fn authors(env: &Env, state: &State) -> View {
    let (env, state) = (env.clone(), state.clone());
    let typed = create_signal(String::new());
    let editing = create_signal(false);
    let list = {
        let (env, typed, editing) = (env.clone(), typed.clone(), editing.clone());
        move || -> View {
            let Some(items) = state.authors.get() else {
                return waiting(&env);
            };
            let words = typed.get();
            let shown: Vec<&Author> = items
                .iter()
                .filter(|a| words.is_empty() || a.name.to_lowercase().contains(words.trim()))
                .collect();
            if shown.is_empty() {
                return p()
                    .class("fui-empty")
                    .text(env.t.t("ui_nothing_here"))
                    .into_view();
            }
            div()
                .class("sc-grid sc-grid-people")
                .children(shown.into_iter().map(|a| {
                    if editing.get() {
                        author_form(&env, a).into_view()
                    } else {
                        author_card(&env, a).into_view()
                    }
                }))
                .into_view()
        }
    };
    div()
        .class("sc-page")
        .child(
            div()
                .class("sc-head")
                .child(h1().text(env.t.t("ui_nav_authors")))
                .child(filter_box(&env, &typed, "ui_filter_authors"))
                .child(edit_toggle(&env, &editing)),
        )
        .child(View::dynamic({
            let (env, editing) = (env.clone(), editing.clone());
            move || {
                if editing.get() {
                    p().class("sc-muted")
                        .text(env.t.t("ui_edit_names_help"))
                        .into_view()
                } else {
                    View::Empty
                }
            }
        }))
        .child(View::dynamic(list))
        .into_view()
}

/// The picture of a series: up to three of its covers laid over each other, the first on top.
fn stack(env: &Env, series: &SeriesCard) -> Element {
    let mut pile = div().class("sc-stack").attr("aria-hidden", "true");
    if series.covers.is_empty() {
        return pile.child(
            div()
                .class("sc-cover sc-nocover sc-stack-0")
                .child(span().text(series.name.chars().take(1).collect::<String>())),
        );
    }
    for (i, id) in series.covers.iter().enumerate().rev() {
        pile = pile.child(
            img()
                .class(format!("sc-cover sc-stack-{i}"))
                .attr("src", env.api(&format!("/books/{id}/cover")))
                .attr("alt", "")
                .attr("loading", "lazy"),
        );
    }
    pile
}

fn series_card(env: &Env, series: &SeriesCard) -> Element {
    let href = env.library(&BookQuery::default().with("series", &series.id));
    let mut body = div()
        .class("sc-card-body")
        .child(link(&href).class("sc-card-title").text(series.name.clone()));
    if let Some(author) = &series.author {
        let to = env.library(&BookQuery::default().with("author", &author.id));
        body = body.child(link(&to).class("sc-quiet").text(author.name.clone()));
    }
    body = body.child(
        p().class("sc-muted").text(
            env.t
                .tr("ui_books_n", &[("n", series.count.to_string().into())]),
        ),
    );
    div()
        .class("sc-card sc-series")
        .attr("data-series", series.id.clone())
        .child(
            link(&href)
                .class("sc-card-cover")
                .attr("aria-label", series.name.clone())
                .child(stack(env, series)),
        )
        .child(body)
}

/// The series as cards, by name, narrowed by what is typed (in the name or the author's).
pub(crate) fn series(env: &Env, state: &State) -> View {
    let (env, state) = (env.clone(), state.clone());
    let typed = create_signal(String::new());
    let list = {
        let (env, typed) = (env.clone(), typed.clone());
        move || -> View {
            let Some(items) = state.series.get() else {
                return waiting(&env);
            };
            let words = typed.get();
            let shown: Vec<&SeriesCard> = items
                .iter()
                .filter(|s| {
                    words.is_empty()
                        || s.name.to_lowercase().contains(words.trim())
                        || s.author
                            .as_ref()
                            .is_some_and(|a| a.name.to_lowercase().contains(words.trim()))
                })
                .collect();
            if shown.is_empty() {
                return p()
                    .class("fui-empty")
                    .text(env.t.t("ui_nothing_here"))
                    .into_view();
            }
            div()
                .class("sc-grid")
                .children(shown.into_iter().map(|s| series_card(&env, s).into_view()))
                .into_view()
        }
    };
    div()
        .class("sc-page")
        .child(
            div()
                .class("sc-head")
                .child(h1().text(env.t.t("ui_nav_series")))
                .child(filter_box(&env, &typed, "ui_filter_series")),
        )
        .child(View::dynamic(list))
        .into_view()
}

// ── Metadata ─────────────────────────────────────────────────────────────────

/// Asks about the job now and again until the page is left; faster while it runs.
fn watch_job(env: &Env, state: &State) {
    fn tick(env: Env, state: State, alive: Rc<Cell<bool>>) {
        (env.ask)(Request::Job {
            from: state.job_offset.get_untracked(),
        });
        let wait = if state.job.get_untracked().running {
            1500
        } else {
            6000
        };
        let _ = quench_ui::platform::after(wait, move || {
            if alive.get() {
                tick(env, state, alive);
            }
        });
    }
    let alive = Rc::new(Cell::new(true));
    let gone = Rc::clone(&alive);
    on_cleanup(move || gone.set(false));
    tick(env.clone(), state.clone(), alive);
}

/// The metadata sync: what it does, a button to run it, and its log while it runs.
pub(crate) fn metadata(env: &Env, state: &State) -> View {
    watch_job(env, state);
    let start = |env: &Env, retry: bool| {
        let ask = Rc::clone(&env.ask);
        move || {
            ask(Request::StartJob(StartJob {
                name: "metadata".to_string(),
                retry,
            }));
            ask(Request::Job { from: 0 });
        }
    };
    let status = {
        let (env, job) = (env.clone(), state.job.clone());
        move || -> View {
            let job = job.get();
            match (job.running, &job.error, &job.name) {
                (true, _, _) => badge(&env.t.t("ui_job_running"), "blue").into_view(),
                (false, Some(why), _) => p()
                    .class("fui-notice fui-notice-error")
                    .text(why.clone())
                    .into_view(),
                (false, None, Some(_)) => badge(&env.t.t("ui_job_finished"), "green").into_view(),
                (false, None, None) => badge(&env.t.t("ui_job_idle"), "gray").into_view(),
            }
        }
    };
    let log = {
        let log = state.job_log.clone();
        move || -> View {
            let text = log.get();
            if text.is_empty() {
                View::Empty
            } else {
                pre()
                    .attr("id", "job-log")
                    .class("sc-log")
                    .text(text)
                    .into_view()
            }
        }
    };
    let busy = state.job.clone();
    div()
        .class("sc-page")
        .child(
            div()
                .class("sc-head")
                .child(h1().text(env.t.t("ui_nav_metadata"))),
        )
        .child(p().class("sc-muted").text(env.t.t("ui_metadata_help")))
        .child(
            div()
                .class("sc-actions")
                .child(
                    button()
                        .attr("id", "run-metadata")
                        .class("sc-btn sc-primary")
                        .attr_bool("disabled", move || busy.get().running)
                        .text(env.t.t("ui_metadata_run"))
                        .on_click(start(env, false)),
                )
                .child(
                    button()
                        .attr("id", "retry-metadata")
                        .class("sc-btn")
                        .text(env.t.t("ui_metadata_retry"))
                        .on_click(start(env, true)),
                )
                .child(View::dynamic(status)),
        )
        .child(View::dynamic(log))
        .into_view()
}
