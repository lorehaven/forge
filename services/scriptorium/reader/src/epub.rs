//! The chapters of an EPUB as a list of blocks: paragraphs, headings, list items and pictures.
//!
//! The book's own styles are not followed: only bold, italic and the kind of block are kept, so every book reads alike.

use std::fs::File;
use std::path::Path;

use quench_archive::zip::Archive;
use quench_html::{Document, Node};
use scriptorium_core::opf;

const LIMIT: u64 = 64 * 1024 * 1024;

/// A stretch of text in one face.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
}

/// What a block of text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Paragraph,
    Heading,
    Item,
    Quote,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Text {
        kind: Kind,
        runs: Vec<Run>,
    },
    /// A picture, by its path inside the book.
    Image(String),
    /// A scene break.
    Rule,
}

/// An EPUB on the device.
pub struct Epub {
    zip: Archive<File>,
    pub title: String,
    /// Paths inside the EPUB, in reading order.
    pub chapters: Vec<String>,
    /// How big each chapter is, to say how far through the book a place is.
    pub weights: Vec<u64>,
}

impl std::fmt::Debug for Epub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Epub")
            .field("title", &self.title)
            .field("chapters", &self.chapters.len())
            .finish_non_exhaustive()
    }
}

impl Epub {
    /// Opens the EPUB at `path`, or none when it is not one that can be read.
    #[must_use]
    pub fn open(path: &Path) -> Option<Self> {
        let mut zip = Archive::new(File::open(path).ok()?).ok()?;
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
        Some(Self {
            zip,
            title: opf::parse(&xml).title.unwrap_or_default(),
            chapters,
            weights,
        })
    }

    /// One file of the book (a picture).
    pub fn file(&mut self, name: &str) -> Option<Vec<u8>> {
        self.zip.read_by_name(name, LIMIT).ok()
    }

    /// The blocks of chapter `index`; none for a chapter that is not there or cannot be read.
    pub fn blocks(&mut self, index: usize) -> Vec<Block> {
        let Some(name) = self.chapters.get(index).cloned() else {
            return Vec::new();
        };
        let Some(bytes) = self.file(&name) else {
            return Vec::new();
        };
        parse(&String::from_utf8_lossy(&bytes), &name)
    }
}

/// The blocks of a chapter's page, whose path in the book is `name` (pictures are named relative to it).
#[must_use]
pub fn parse(html: &str, name: &str) -> Vec<Block> {
    // The head is left out: it holds nothing to read, and an XHTML `<title/>` would swallow the page in an HTML parser.
    let body = html.find("<body").map_or(html, |at| &html[at..]);
    let document = Document::parse(body);
    let mut walk = Walk {
        name,
        blocks: Vec::new(),
        runs: Vec::new(),
        kind: Kind::Paragraph,
    };
    walk.node(document.root(), false, false);
    walk.flush();
    walk.blocks
}

struct Walk<'a> {
    name: &'a str,
    blocks: Vec<Block>,
    runs: Vec<Run>,
    kind: Kind,
}

impl Walk<'_> {
    /// Ends the block being gathered.
    fn flush(&mut self) {
        let mut runs = std::mem::take(&mut self.runs);
        if runs.iter().all(|r| r.text.trim().is_empty()) {
            return;
        }
        if let Some(first) = runs.first_mut() {
            first.text = first.text.trim_start().to_string();
        }
        if let Some(last) = runs.last_mut() {
            last.text.truncate(last.text.trim_end().len());
        }
        runs.retain(|r| !r.text.is_empty());
        self.blocks.push(Block::Text {
            kind: self.kind,
            runs,
        });
    }

    fn text(&mut self, text: &str, bold: bool, italic: bool) {
        // White space is one space, as a browser has it; a no-break space stays.
        let mut out = String::new();
        let mut space = self.runs.last().is_none_or(|r| r.text.ends_with(' '));
        for c in text.chars() {
            if c.is_ascii_whitespace() {
                if !space {
                    out.push(' ');
                }
                space = true;
            } else {
                out.push(c);
                space = false;
            }
        }
        if out.is_empty() {
            return;
        }
        match self.runs.last_mut() {
            Some(last) if last.bold == bold && last.italic == italic => last.text.push_str(&out),
            _ => self.runs.push(Run {
                text: out,
                bold,
                italic,
            }),
        }
    }

    fn picture(&mut self, href: Option<&str>) {
        if let Some(href) = href.filter(|h| !h.starts_with("data:") && !h.contains("://")) {
            self.flush();
            self.blocks
                .push(Block::Image(opf::resolve(self.name, href)));
        }
    }

    fn node(&mut self, node: Node<'_>, bold: bool, italic: bool) {
        if let Some(text) = node.as_text() {
            self.text(text, bold, italic);
            return;
        }
        let tag = node.name().unwrap_or("").to_ascii_lowercase();
        let kind = match tag.as_str() {
            "head" | "style" | "script" | "title" => return,
            "img" => return self.picture(node.attr("src")),
            "image" => {
                return self.picture(node.attr("xlink:href").or_else(|| node.attr("href")));
            }
            "br" => return self.flush(),
            "hr" => {
                self.flush();
                self.blocks.push(Block::Rule);
                return;
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Some(Kind::Heading),
            "li" => Some(Kind::Item),
            "blockquote" => Some(Kind::Quote),
            "p" | "div" | "section" | "article" | "tr" | "pre" | "figure" | "figcaption" | "dt"
            | "dd" | "ul" | "ol" | "table" | "body" => Some(Kind::Paragraph),
            _ => None,
        };
        let bold = bold || matches!(tag.as_str(), "b" | "strong");
        let italic = italic || matches!(tag.as_str(), "i" | "em" | "cite");
        let outer = self.kind;
        if let Some(kind) = kind {
            self.flush();
            // A paragraph inside a quote or a list item is still one.
            if !(kind == Kind::Paragraph && matches!(outer, Kind::Quote | Kind::Item)) {
                self.kind = kind;
            }
        }
        for child in node.children() {
            self.node(child, bold, italic);
        }
        if kind.is_some() {
            self.flush();
            self.kind = outer;
        }
    }
}

/// The width and height of a PNG, JPEG or GIF, from its header.
#[must_use]
pub fn image_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let be16 = |at: usize| {
        Some(u32::from(u16::from_be_bytes([
            *bytes.get(at)?,
            *bytes.get(at + 1)?,
        ])))
    };
    if bytes.starts_with(b"\x89PNG") {
        return Some((be16(16)? << 16 | be16(18)?, be16(20)? << 16 | be16(22)?));
    }
    if bytes.starts_with(b"GIF8") {
        let le16 = |at: usize| {
            Some(u32::from(u16::from_le_bytes([
                *bytes.get(at)?,
                *bytes.get(at + 1)?,
            ])))
        };
        return Some((le16(6)?, le16(8)?));
    }
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2;
    while *bytes.get(at)? == 0xFF {
        let marker = *bytes.get(at + 1)?;
        // A start of frame says the size; the other segments are stepped over.
        if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            return Some((be16(at + 7)?, be16(at + 5)?));
        }
        at += 2 + usize::try_from(be16(at + 2)?).ok()?;
    }
    None
}
