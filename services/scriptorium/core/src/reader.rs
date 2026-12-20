//! Where a person is in an EPUB: which chapter and how far down it, and what share of the book that is.

/// A place in a book: a chapter of its spine and how far down the chapter, from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Locator {
    pub chapter: usize,
    pub at: f32,
}

impl Locator {
    /// `c:3:0.4200`, as it is kept with the reader's progress.
    #[must_use]
    pub fn format(&self) -> String {
        format!("c:{}:{:.4}", self.chapter, self.at)
    }

    /// The place a locator names, or none for text that is not one (a PDF page, another reader's own words).
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split(':');
        if parts.next()? != "c" {
            return None;
        }
        let chapter = parts.next()?.parse().ok()?;
        let at: f32 = parts.next()?.parse().ok()?;
        (parts.next().is_none() && at.is_finite()).then_some(Self {
            chapter,
            at: at.clamp(0.0, 1.0),
        })
    }
}

/// Where chapter `chapter` starts in the book and how much of it that chapter is, as percentages, with every chapter
/// weighted by its size. Without sizes the chapters count the same.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn span(chapter: usize, weights: &[u64]) -> (f64, f64) {
    let count = weights.len();
    if chapter >= count {
        return (0.0, 0.0);
    }
    let total: u64 = weights.iter().sum();
    if total == 0 {
        let each = 100.0 / count as f64;
        return (each * chapter as f64, each);
    }
    let before: u64 = weights[..chapter].iter().sum();
    (
        100.0 * before as f64 / total as f64,
        100.0 * weights[chapter] as f64 / total as f64,
    )
}

/// The share of the book behind a place, 0 to 100.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn percent(place: Locator, weights: &[u64]) -> i32 {
    let (base, width) = span(place.chapter, weights);
    width
        .mul_add(f64::from(place.at), base)
        .round()
        .clamp(0.0, 100.0) as i32
}
