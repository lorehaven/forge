//! The chapters of an EPUB as a list of blocks: paragraphs, headings, list items and pictures.
//!
//! The book's stylesheets are followed for what a reader shows: bold, italic, the size, alignment, indent and spacing
//! of a block, and `display: none`. Fonts, colours and widths are the reader's own.

use std::fs::File;
use std::path::Path;

use quench_archive::zip::Archive;
use quench_css::{
    Cascade, ComputedStyle, Display, Element, MediaEnv, State, Units, Value, parse_declarations,
    parse_length,
};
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

/// Which side the lines of a block keep to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
    Justify,
}

/// How a block is set, as the book asks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub align: Align,
    /// The size of its text, running text being 1.
    pub scale: f32,
    /// The indent of the first line, in running text sizes; none when the book does not say.
    pub indent: Option<f32>,
    /// The space above and below, in running text sizes.
    pub before: f32,
    pub after: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Text {
        kind: Kind,
        runs: Vec<Run>,
        style: Style,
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
        let html = String::from_utf8_lossy(&bytes);
        let mut css = String::new();
        for sheet in stylesheets(&html, &name) {
            if let Some(bytes) = self.file(&sheet) {
                css.push_str(&String::from_utf8_lossy(&bytes));
                css.push('\n');
            }
        }
        parse_styled(&html, &name, &css)
    }
}

/// What an element is like before the book has its say.
const DEFAULTS: &str = "head,style,script,title{display:none}
    p,div,section,article,tr,pre,figure,figcaption,dt,dd,ul,ol,table,body,li,blockquote{display:block}
    b,strong{font-weight:bold}
    i,em,cite{font-style:italic}
    big{font-size:larger}
    small,sub,sup{font-size:smaller}
    center{text-align:center}
    li,blockquote{text-indent:0}
    h1,h2,h3,h4,h5,h6{display:block;font-size:1.3em;font-weight:bold;text-align:center;text-indent:0;margin:1em 0}";

/// The size the sheets are computed against.
const BASE: f32 = 16.0;

/// The paths of the stylesheets a chapter names.
fn stylesheets(html: &str, name: &str) -> Vec<String> {
    let head = html.find("<body").map_or("", |at| &html[..at]);
    head.split("<link")
        .skip(1)
        .filter_map(|rest| {
            let tag = format!("<link{}", &rest[..=rest.find('>')?]);
            let document = Document::parse(&tag);
            let href = document
                .root()
                .descendants()
                .find(|n| n.name() == Some("link"))?
                .attr("href")?;
            let css = href.to_ascii_lowercase().ends_with(".css") && !href.contains("://");
            css.then(|| opf::resolve(name, href))
        })
        .collect()
}

/// The rules written in the chapter's own head.
fn inline_sheets(html: &str) -> String {
    let head = html.find("<body").map_or("", |at| &html[..at]);
    head.split("<style")
        .skip(1)
        .filter_map(|rest| {
            let body = &rest[rest.find('>')? + 1..];
            Some(&body[..body.find("</style>")?])
        })
        .collect()
}

/// The style engine knows neither of these (nor `justify`); as custom properties they are kept and inherited.
fn keep(css: &str) -> String {
    css.replace("text-align", "--text-align")
        .replace("text-indent", "--text-indent")
}

#[derive(Clone, Copy)]
struct El<'a>(Node<'a>);

impl Element for El<'_> {
    fn tag(&self) -> String {
        self.0.name().unwrap_or("").to_ascii_lowercase()
    }
    fn id(&self) -> Option<String> {
        self.0.id().map(str::to_string)
    }
    fn has_class(&self, class: &str) -> bool {
        self.0.has_class(class)
    }
    fn attribute(&self, name: &str) -> Option<String> {
        self.0.attr(name).map(str::to_string)
    }
    fn parent(&self) -> Option<Self> {
        self.0.parent().filter(Node::is_element).map(Self)
    }
    fn previous_sibling(&self) -> Option<Self> {
        self.0.prev_element().map(Self)
    }
    fn state(&self, _: State) -> bool {
        false
    }
}

/// The blocks of a chapter's page, whose path in the book is `name` (pictures are named relative to it).
#[must_use]
pub fn parse(html: &str, name: &str) -> Vec<Block> {
    parse_styled(html, name, "")
}

/// [`parse`], following `css` (the sheets the chapter names) and the rules in its head.
#[must_use]
pub fn parse_styled(html: &str, name: &str, css: &str) -> Vec<Block> {
    let mut cascade = Cascade::new(MediaEnv::default());
    for sheet in [DEFAULTS, css, &inline_sheets(html)] {
        cascade.add(&quench_css::parse(&keep(sheet)));
    }
    // The head is left out: it holds nothing to read, and an XHTML `<title/>` would swallow the page in an HTML parser.
    let body = html.find("<body").map_or(html, |at| &html[at..]);
    let document = Document::parse(body);
    let mut walk = Walk {
        name,
        cascade,
        base: BASE,
        blocks: Vec::new(),
        runs: Vec::new(),
        size: 0.0,
        kind: Kind::Paragraph,
        block: ComputedStyle::default(),
    };
    walk.node(document.root(), None);
    walk.flush();
    walk.blocks
}

struct Walk<'a> {
    name: &'a str,
    cascade: Cascade,
    /// The size of the body's text, which the sizes of blocks are told against.
    base: f32,
    blocks: Vec<Block>,
    runs: Vec<Run>,
    /// The largest text of the block being gathered.
    size: f32,
    kind: Kind,
    /// The style of the element the block being gathered belongs to.
    block: ComputedStyle,
}

impl Walk<'_> {
    /// Ends the block being gathered.
    fn flush(&mut self) {
        let mut runs = std::mem::take(&mut self.runs);
        let size = std::mem::take(&mut self.size);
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
        let style = self.style(size);
        self.blocks.push(Block::Text {
            kind: self.kind,
            runs,
            style,
        });
    }

    fn style(&self, size: f32) -> Style {
        let block = &self.block;
        let word = |name: &str| block.custom.get(name).and_then(|v| v.first());
        let align = match word("--text-align") {
            Some(Value::Ident(w)) => match w.to_ascii_lowercase().as_str() {
                "center" => Align::Center,
                "right" | "end" => Align::End,
                "justify" => Align::Justify,
                _ => Align::Start,
            },
            _ => Align::Start,
        };
        let units = Units {
            font_size: block.font_size,
            ..Units::default()
        };
        // A hanging indent is not drawn, so it is none.
        let indent = word("--text-indent")
            .and_then(|v| parse_length(v, &units))
            .map(|l| (l.resolve(0.0) / BASE).clamp(0.0, 4.0));
        let space = |side: usize| {
            block.margin[side]
                .as_ref()
                .map_or(0.0, |l| (l.resolve(0.0) / BASE).clamp(0.0, 3.0))
        };
        Style {
            align,
            scale: (size / self.base).clamp(0.75, 2.0),
            indent,
            before: space(0),
            after: space(2),
        }
    }

    fn text(&mut self, text: &str, style: &ComputedStyle) {
        let (bold, italic) = (style.font_weight >= 600, style.italic);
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
        if !out.trim().is_empty() {
            self.size = self.size.max(style.font_size);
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

    fn node(&mut self, node: Node<'_>, parent: Option<&ComputedStyle>) {
        if let Some(text) = node.as_text() {
            if let Some(style) = parent {
                self.text(text, style);
            }
            return;
        }
        if !node.is_element() {
            for child in node.children() {
                self.node(child, parent);
            }
            return;
        }
        let inline = node
            .attr("style")
            .map(|s| parse_declarations(&keep(s)))
            .unwrap_or_default();
        let style = self.cascade.compute_with(&El(node), parent, BASE, &inline);
        if style.display == Display::None {
            return;
        }
        let tag = node.name().unwrap_or("").to_ascii_lowercase();
        let kind = match tag.as_str() {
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
            _ => matches!(style.display, Display::Block).then_some(Kind::Paragraph),
        };
        if tag == "body" {
            self.base = style.font_size;
        }
        let outer = self.kind;
        let around = kind.map(|kind| {
            self.flush();
            // A paragraph inside a quote or a list item is still one.
            if !(kind == Kind::Paragraph && matches!(outer, Kind::Quote | Kind::Item)) {
                self.kind = kind;
            }
            std::mem::replace(&mut self.block, style.clone())
        });
        for child in node.children() {
            self.node(child, Some(&style));
        }
        if let Some(around) = around {
            self.flush();
            self.block = around;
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
