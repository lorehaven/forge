//! The screens, as functions from the state to a view.

use std::rc::Rc;

use quench_ui::i18n::I18n;
use quench_ui::prelude::*;
use quench_ui::router::{Router, link};
use scriptorium_core::{Book, BookQuery, Facet, STATUSES, SetProgress, encode};

use crate::live::{Kind, Problem, Request, State};

/// What every screen needs of the app.
#[derive(Clone)]
pub struct Env {
    pub t: Rc<I18n>,
    pub base: String,
    pub ask: Rc<dyn Fn(Request)>,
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
pub(crate) fn sidebar(env: &Env, router: &Router) -> View {
    let (env, router) = (env.clone(), router.clone());
    View::dynamic(move || {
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
            .child(item("/books", "grid", "ui_nav_library"))
            .child(item("/authors", "users", "ui_nav_authors"))
            .child(item("/series", "layers", "ui_nav_series"))
            .child(item("/collections", "folder", "ui_nav_collections"))
            .child(item("/tags", "star", "ui_nav_tags"))
            .child(item("/devices", "cpu", "ui_nav_devices"))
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

fn cover(env: &Env, book: &Book, class: &str) -> Element {
    if book.has_cover {
        img()
            .class(format!("sc-cover {class}"))
            .attr("src", env.api(&format!("/books/{}/cover", book.id)))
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
        (env.ask)(Request::Books(query.clone()));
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
    let (env, state) = (env.clone(), state.clone());
    let (title_key, name) = match kind {
        Kind::Authors => ("ui_nav_authors", "author"),
        Kind::Series => ("ui_nav_series", "series"),
        Kind::Collections => ("ui_nav_collections", "collection"),
        Kind::Tags => ("ui_nav_tags", "tag"),
    };
    let list = {
        let env = env.clone();
        move || -> View {
            let signal = match kind {
                Kind::Authors => &state.authors,
                Kind::Series => &state.series,
                Kind::Collections => &state.collections,
                Kind::Tags => &state.tags,
            };
            let Some(items) = signal.get() else {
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
        let href = env.library(&BookQuery::default().with("collection", &book.collection.id));
        facts = facts.child(
            div()
                .child(span().class("sc-muted").text(env.t.t("ui_collection")))
                .child(
                    link(&href)
                        .class("sc-quiet")
                        .text(book.collection.name.clone()),
                ),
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
