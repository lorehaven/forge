//! Cutting a chapter into pages: lines broken at the width of the screen, stacked until the page is full.

use crate::epub::{Align, Block, Kind, Run, Style};

/// What the text is set on, all in CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub width: f32,
    pub height: f32,
    /// The size of running text.
    pub size: f32,
}

impl Screen {
    #[must_use]
    pub fn line_height(&self, size: f32) -> f32 {
        (size * 1.45).round()
    }
}

/// Part of a line in one face.
pub type Span = Run;

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub spans: Vec<Span>,
    pub size: f32,
    pub height: f32,
    /// The empty space to the left of the text.
    pub indent: f32,
    /// `Justify` only for a line that is to be stretched: the last of a block is `Start`.
    pub align: Align,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Line(Line),
    Image {
        name: String,
        width: f32,
        height: f32,
    },
    /// Empty space between blocks.
    Gap(f32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub items: Vec<Item>,
    /// How many characters of the chapter come before this page, and how many are on it.
    pub start: usize,
    pub chars: usize,
}

/// Where in the chapter page `index` is, from 0 to 1: its middle, so that rounding never lands on the page before.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn position(pages: &[Page], index: usize) -> f32 {
    let total: usize = pages.iter().map(|p| p.chars).sum();
    let Some(page) = pages.get(index) else {
        return 0.0;
    };
    if total == 0 {
        return 0.0;
    }
    (page.start as f32 + page.chars as f32 / 2.0) / total as f32
}

/// The page that holds the place `at` (0 to 1) of the chapter.
#[must_use]
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
pub fn page_at(pages: &[Page], at: f32) -> usize {
    let total: usize = pages.iter().map(|p| p.chars).sum();
    let target = (at.clamp(0.0, 1.0) * total as f32) as usize;
    pages.iter().rposition(|p| p.start <= target).unwrap_or(0)
}

/// A word and the faces of its parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub parts: Vec<Run>,
}

/// The words of a stretch of text, a word in two faces having two parts.
#[must_use]
pub fn words(runs: &[Run]) -> Vec<Word> {
    let mut out = Vec::new();
    let mut parts: Vec<Run> = Vec::new();
    for run in runs {
        for (i, piece) in run.text.split(' ').enumerate() {
            if i > 0 && !parts.is_empty() {
                out.push(Word {
                    parts: std::mem::take(&mut parts),
                });
            }
            if !piece.is_empty() {
                parts.push(Run {
                    text: piece.to_string(),
                    ..run.clone()
                });
            }
        }
    }
    if !parts.is_empty() {
        out.push(Word { parts });
    }
    out
}

struct Setter<'a, M: Fn(&str, f32, bool) -> f32> {
    screen: Screen,
    measure: &'a M,
    pages: Vec<Page>,
    items: Vec<Item>,
    used: f32,
    start: usize,
    chars: usize,
}

impl<M: Fn(&str, f32, bool) -> f32> Setter<'_, M> {
    fn turn(&mut self) {
        if self.items.iter().any(|i| !matches!(i, Item::Gap(_))) {
            self.pages.push(Page {
                items: std::mem::take(&mut self.items),
                start: self.start,
                chars: self.chars,
            });
            self.start += self.chars;
            self.chars = 0;
        }
        self.items.clear();
        self.used = 0.0;
    }

    fn room(&mut self, height: f32) {
        if self.used + height > self.screen.height {
            self.turn();
        }
    }

    fn push(&mut self, item: Item, height: f32) {
        self.used += height;
        self.items.push(item);
    }

    /// A gap, but never at the top of a page.
    fn gap(&mut self, height: f32) {
        if !self.items.is_empty() && self.used + height <= self.screen.height {
            self.push(Item::Gap(height), height);
        }
    }

    fn width(&self, word: &Word, size: f32) -> f32 {
        word.parts
            .iter()
            .map(|p| (self.measure)(&p.text, size, p.bold))
            .sum()
    }

    /// Cuts a word that is wider than the line into pieces that fit.
    fn split(&self, word: Word, size: f32, limit: f32) -> Vec<Word> {
        if self.width(&word, size) <= limit {
            return vec![word];
        }
        let mut out = Vec::new();
        for run in word.parts {
            let mut piece = String::new();
            for c in run.text.chars() {
                piece.push(c);
                if (self.measure)(&piece, size, run.bold) > limit && piece.chars().count() > 1 {
                    piece.pop();
                    out.push(Word {
                        parts: vec![Run {
                            text: std::mem::take(&mut piece),
                            ..run.clone()
                        }],
                    });
                    piece.push(c);
                }
            }
            if !piece.is_empty() {
                out.push(Word {
                    parts: vec![Run {
                        text: piece,
                        ..run.clone()
                    }],
                });
            }
        }
        out
    }

    fn text(&mut self, kind: Kind, runs: &[Run], style: Style, indented: bool) {
        let heading = kind == Kind::Heading;
        // Also a paragraph the book sets large is a title.
        let title = heading || style.scale > 1.2;
        let size = (self.screen.size * style.scale).round();
        let height = self.screen.line_height(size);
        let inset = match kind {
            Kind::Quote | Kind::Item => (size * 1.4).round(),
            Kind::Paragraph | Kind::Heading => 0.0,
        };
        let first = match style.indent {
            _ if matches!(style.align, Align::Center | Align::End) => 0.0,
            Some(indent) => (self.screen.size * indent).round(),
            None if kind == Kind::Paragraph && indented => (size * 1.4).round(),
            None => 0.0,
        };
        // A pixel to spare: a line that fits here must not wrap when it is drawn.
        let full = (self.screen.width - inset - 2.0).max(size);
        let heavy = runs.first().is_some_and(|r| r.bold);
        let space = (self.measure)("x x", size, heavy) - (self.measure)("xx", size, heavy);

        let mut all: Vec<Word> = Vec::new();
        for word in words(runs) {
            all.extend(self.split(word, size, full - first));
        }
        if kind == Kind::Item && !all.is_empty() {
            all.insert(
                0,
                Word {
                    parts: vec![Run {
                        text: "•".into(),
                        bold: false,
                        italic: false,
                    }],
                },
            );
        }

        let mut lines: Vec<(Vec<Run>, f32, usize)> = Vec::new();
        let mut spans: Vec<Run> = Vec::new();
        let (mut width, mut count) = (0.0, 0);
        let mut indent = first;
        for word in all {
            let w = self.width(&word, size);
            if !spans.is_empty() && width + space + w > full - indent {
                lines.push((std::mem::take(&mut spans), indent, count));
                (width, count, indent) = (0.0, 0, 0.0);
            }
            if let Some(last) = spans.last_mut() {
                last.text.push(' ');
                width += space;
                count += 1;
            }
            width += w;
            for part in word.parts {
                count += part.text.chars().count();
                match spans.last_mut() {
                    Some(last) if last.bold == part.bold && last.italic == part.italic => {
                        last.text.push_str(&part.text);
                    }
                    _ => spans.push(part),
                }
            }
        }
        if !spans.is_empty() {
            lines.push((spans, indent, count));
        }

        if title {
            // A title is not left at the foot of a page, away from what it heads.
            #[allow(clippy::cast_precision_loss)]
            self.room(height.mul_add(
                lines.len() as f32,
                self.screen.line_height(self.screen.size) * 2.0,
            ));
        }
        let last = lines.len().saturating_sub(1);
        for (at, (spans, indent, count)) in lines.into_iter().enumerate() {
            self.room(height);
            self.chars += count;
            let align = match style.align {
                Align::Justify if at == last => Align::Start,
                align => align,
            };
            self.push(
                Item::Line(Line {
                    spans,
                    size,
                    height,
                    indent: inset + indent,
                    align,
                }),
                height,
            );
        }
    }

    #[allow(clippy::cast_precision_loss)]
    fn image(&mut self, name: &str, size: (u32, u32)) {
        let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
        // As wide as the text at most (and up to twice its own size), never taller than the page.
        let scale = (self.screen.width / w).min(self.screen.height / h).min(2.0);
        let (width, height) = ((w * scale).floor(), (h * scale).floor());
        self.room(height);
        // A picture counts as one character, so that a page with only a picture has a place of its own.
        self.chars += 1;
        self.push(
            Item::Image {
                name: name.to_string(),
                width,
                height,
            },
            height,
        );
    }
}

/// Cuts a chapter into pages.
///
/// `measure` gives the width of a text at a size, bold or not; `picture` the size of a
/// picture of the book, or none for one that cannot be shown. A chapter with nothing to show is one empty page.
pub fn paginate(
    blocks: &[Block],
    screen: Screen,
    measure: &impl Fn(&str, f32, bool) -> f32,
    mut picture: impl FnMut(&str) -> Option<(u32, u32)>,
) -> Vec<Page> {
    let mut setter = Setter {
        screen,
        measure,
        pages: Vec::new(),
        items: Vec::new(),
        used: 0.0,
        start: 0,
        chars: 0,
    };
    let mut indented = false;
    // The space the last block asks for below itself; it and the next one's above share it.
    let mut below = 0.0_f32;
    for block in blocks {
        match block {
            Block::Text { kind, runs, style } => {
                setter.gap((screen.size * below.max(style.before)).round());
                setter.text(*kind, runs, *style, indented);
                below = style.after;
                indented = *kind == Kind::Paragraph;
            }
            Block::Image(name) => {
                if let Some(size) = picture(name) {
                    setter.image(name, size);
                }
                indented = false;
            }
            Block::Rule => {
                let height = screen.line_height(screen.size);
                setter.gap(height);
                indented = false;
            }
        }
    }
    setter.turn();
    if setter.pages.is_empty() {
        setter.pages.push(Page {
            items: Vec::new(),
            start: 0,
            chars: 0,
        });
    }
    setter.pages
}
