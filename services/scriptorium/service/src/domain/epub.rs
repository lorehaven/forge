//! Showing an EPUB in the browser: its chapters, any file inside it, and a chapter's page with the reading tracker added.
//!
//! An EPUB is a zip of web pages. Each chapter is served as it is, from a path that keeps its place inside the book, so the
//! images and styles it names by relative path resolve on their own. What the book holds is not trusted: scripts are never
//! served from it, and every file goes out under a policy that lets only the tracker run.

use quench_archive::zip::Archive;
use scriptorium_core::opf;
use std::path::Path;

const LIMIT: u64 = 64 * 1024 * 1024;

/// The chapters of a book, in order, and how big each is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub title: String,
    /// Paths inside the EPUB.
    pub chapters: Vec<String>,
    pub weights: Vec<u64>,
}

fn open(path: &Path) -> Option<Archive<std::fs::File>> {
    Archive::new(std::fs::File::open(path).ok()?).ok()
}

/// Reads the chapters of the EPUB at `path`.
#[must_use]
pub fn load(path: &Path) -> Option<Package> {
    let mut zip = open(path)?;
    let container =
        String::from_utf8(zip.read_by_name("META-INF/container.xml", LIMIT).ok()?).ok()?;
    let package = opf::rootfile(&container)?;
    let xml = String::from_utf8_lossy(&zip.read_by_name(&package, LIMIT).ok()?).into_owned();
    let chapters = opf::spine(&xml, &package);
    if chapters.is_empty() {
        return None;
    }
    let weights = chapters
        .iter()
        .map(|c| zip.index_of(c).map_or(0, |i| zip.entries()[i].size))
        .collect();
    Some(Package {
        title: opf::parse(&xml).title.unwrap_or_default(),
        chapters,
        weights,
    })
}

/// One file of the EPUB, or none when it is not there or cannot be read.
#[must_use]
pub fn entry(path: &Path, name: &str) -> Option<Vec<u8>> {
    open(path)?.read_by_name(name, LIMIT).ok()
}

/// Whether a path inside a book may be shown at all: no climbing out of it, and nothing that would run.
#[must_use]
pub fn servable(name: &str) -> bool {
    let lower = name.to_lowercase();
    !name.is_empty()
        && !name.split('/').any(|part| part == ".." || part.is_empty())
        && ![".js", ".mjs", ".php", ".swf"]
            .iter()
            .any(|ext| lower.ends_with(ext))
}

/// What a file is, by its name.
#[must_use]
pub fn content_type(name: &str) -> &'static str {
    match name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "xhtml" | "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => "application/octet-stream",
    }
}

/// What the page of a chapter tells the tracker.
#[derive(Debug, Clone)]
pub struct Tracker {
    /// The service's address for the API, with its path prefix (`/scriptorium/api/v1`).
    pub api: String,
    /// Where the tracker's script is served from.
    pub script: String,
    pub book: String,
    pub chapter: usize,
    pub chapters: usize,
    /// Where the chapter starts in the book and how much of it that is, in percent.
    pub base: f64,
    pub span: f64,
    /// Where to scroll to, 0 to 1.
    pub at: f32,
    /// The pages before and after, to link to; empty at the ends.
    pub previous: String,
    pub next: String,
}

fn attr(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

const STYLE: &str = "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><style>\
body{max-width:42rem;margin:0 auto;padding:1rem 1.25rem 4rem;line-height:1.6;font-family:Georgia,serif;overflow-wrap:anywhere}\
img,svg{max-width:100%;height:auto}\
@media (prefers-color-scheme:dark){html{background:#14161a}body{color:#d8dbe0}a{color:#8ab4f8}}\
</style>";

/// The page of a chapter with a base style and the tracker script added, the way a reader needs it.
#[must_use]
pub fn page(html: &str, tracker: &Tracker) -> String {
    let script = format!(
        "<script src=\"{}\" data-api=\"{}\" data-book=\"{}\" data-chapter=\"{}\" data-chapters=\"{}\" \
         data-base=\"{:.3}\" data-span=\"{:.3}\" data-at=\"{:.4}\" data-previous=\"{}\" data-next=\"{}\"></script>",
        attr(&tracker.script),
        attr(&tracker.api),
        attr(&tracker.book),
        tracker.chapter,
        tracker.chapters,
        tracker.base,
        tracker.span,
        tracker.at,
        attr(&tracker.previous),
        attr(&tracker.next),
    );
    let head = insert_before(html, "</head>", STYLE).unwrap_or_else(|| format!("{STYLE}{html}"));
    insert_before(&head, "</body>", &script).unwrap_or_else(|| format!("{head}{script}"))
}

/// `text` with `add` put before the last `tag` (any case), or none when it has no such tag. A page whose lowercase form is
/// longer than itself keeps no byte offsets, so it is left alone.
fn insert_before(text: &str, tag: &str, add: &str) -> Option<String> {
    let lower = text.to_lowercase();
    if lower.len() != text.len() {
        return None;
    }
    let at = lower.rfind(tag)?;
    Some(format!("{}{add}{}", &text[..at], &text[at..]))
}

/// The policy every file of a book goes out under: the tracker's script and nothing else may run, and nothing may be
/// loaded from another site.
#[must_use]
pub fn policy(script: &str) -> String {
    format!(
        "default-src 'none'; script-src {script}; img-src 'self' data:; style-src 'self' 'unsafe-inline'; \
         font-src 'self' data:; media-src 'self'; connect-src 'self'; frame-ancestors 'self'; base-uri 'none'; form-action 'none'"
    )
}
