//! What an EPUB (or the `.opf` file next to a book) says about itself.
//!
//! Title, authors, series, language and cover. The package file is XML, but only a few elements matter and they are read
//! by a small scanner, not a full parser: no entities beyond the five and numeric ones, no namespaces beyond dropping
//! the prefix.

/// What the package file knows of the book.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Meta {
    pub title: Option<String>,
    pub authors: Vec<String>,
    pub language: Option<String>,
    pub series: Option<String>,
    /// Only when the number is whole: `3` and `3.0` are 3, `1.5` is none.
    pub series_index: Option<i32>,
    /// The manifest entry of the cover image, relative to the package file.
    pub cover: Option<String>,
    /// The first identifier that is a valid ISBN, as digits (a trailing `X` of an ISBN-10 kept).
    pub isbn: Option<String>,
}

/// An ISBN-10 or ISBN-13 out of an identifier as books write them (`978-0-14-143951-8`, `urn:isbn:9780141439518`, `ISBN 0141439513`),
/// as digits, when its check digit is right.
#[must_use]
pub fn isbn(raw: &str) -> Option<String> {
    let lower = raw.trim().to_lowercase();
    let body = lower
        .strip_prefix("urn:isbn:")
        .or_else(|| lower.strip_prefix("isbn:"))
        .or_else(|| lower.strip_prefix("isbn"))
        .unwrap_or(&lower);
    let digits: String = body
        .chars()
        .filter(|c| !matches!(c, '-' | ' ' | ':'))
        .collect::<String>()
        .to_uppercase();
    let values: Option<Vec<u32>> = digits
        .chars()
        .enumerate()
        .map(|(i, c)| match c {
            'X' if digits.len() == 10 && i == 9 => Some(10),
            c => c.to_digit(10),
        })
        .collect();
    let values = values?;
    let valid = match values.len() {
        13 => {
            matches!(digits.get(..3), Some("978" | "979"))
                && values
                    .iter()
                    .enumerate()
                    .map(|(i, v)| if i % 2 == 0 { *v } else { v * 3 })
                    .sum::<u32>()
                    % 10
                    == 0
        }
        10 => {
            values
                .iter()
                .enumerate()
                .map(|(i, v)| v * (10 - u32::try_from(i).unwrap_or(0)))
                .sum::<u32>()
                % 11
                == 0
        }
        _ => false,
    };
    valid.then_some(digits)
}

struct Tag {
    /// Without the namespace prefix, lowercase.
    name: String,
    attrs: Vec<(String, String)>,
    closing: bool,
    /// The text up to the next tag.
    text: String,
}

impl Tag {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

fn local(name: &str) -> String {
    name.rsplit(':').next().unwrap_or(name).to_lowercase()
}

/// `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`, `&#233;` and `&#xE9;`; anything else is left as it is.
#[must_use]
pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let decoded = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => name
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| name.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        if let Some(c) = decoded {
            out.push(c);
            rest = &rest[end + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

fn attributes(mut text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    while let Some(eq) = text.find('=') {
        let name = text[..eq]
            .trim()
            .rsplit(char::is_whitespace)
            .next()
            .unwrap_or("")
            .to_string();
        let after = text[eq + 1..].trim_start();
        let Some(quote) = after.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            break;
        };
        let body = &after[1..];
        let Some(close) = body.find(quote) else {
            break;
        };
        if !name.is_empty() {
            out.push((local(&name), unescape(&body[..close])));
        }
        text = &body[close + 1..];
    }
    out
}

fn tags(xml: &str) -> Vec<Tag> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(open) = rest.find('<') {
        rest = &rest[open..];
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.find("-->").map_or("", |e| &after[e + 3..]);
            continue;
        }
        let Some(close) = rest.find('>') else {
            break;
        };
        let inside = &rest[1..close];
        rest = &rest[close + 1..];
        if inside.starts_with('?') || inside.starts_with('!') {
            continue;
        }
        let closing = inside.starts_with('/');
        let inside = inside.trim_start_matches('/').trim_end_matches('/');
        let (name, attrs) = inside
            .split_once(char::is_whitespace)
            .unwrap_or((inside, ""));
        let text_end = rest.find('<').unwrap_or(rest.len());
        out.push(Tag {
            name: local(name),
            attrs: attributes(attrs),
            closing,
            text: unescape(rest[..text_end].trim()),
        });
    }
    out
}

/// The path of the package file inside an EPUB, from `META-INF/container.xml`.
#[must_use]
pub fn rootfile(container: &str) -> Option<String> {
    tags(container)
        .iter()
        .find(|t| t.name == "rootfile" && !t.closing)
        .and_then(|t| t.attr("full-path"))
        .map(str::to_string)
}

fn whole(text: &str) -> Option<i32> {
    let number: f64 = text.trim().parse().ok()?;
    #[allow(clippy::float_cmp, clippy::cast_possible_truncation)]
    (number.fract() == 0.0 && (0.0..=100_000.0).contains(&number)).then_some(number as i32)
}

/// Reads a package file.
#[must_use]
pub fn parse(xml: &str) -> Meta {
    let tags = tags(xml);
    let mut meta = Meta::default();
    let text = |t: &Tag| (!t.text.is_empty()).then(|| t.text.clone());
    let mut calibre_series = None;
    let mut calibre_index = None;
    let mut collection: Option<(String, Option<String>)> = None;
    let mut cover_id = None;
    for tag in tags.iter().filter(|t| !t.closing) {
        match tag.name.as_str() {
            "title" if meta.title.is_none() => meta.title = text(tag),
            "language" if meta.language.is_none() => meta.language = text(tag),
            "identifier" if meta.isbn.is_none() => meta.isbn = isbn(&tag.text),
            "creator" => {
                let role = tag.attr("role");
                if role.is_none_or(|r| r == "aut")
                    && let Some(name) = text(tag)
                {
                    meta.authors.push(name);
                }
            }
            "meta" => match (tag.attr("name"), tag.attr("property")) {
                (Some("calibre:series"), _) => {
                    calibre_series = tag.attr("content").map(str::to_string);
                }
                (Some("calibre:series_index"), _) => {
                    calibre_index = tag.attr("content").and_then(whole);
                }
                (Some("cover"), _) => cover_id = tag.attr("content").map(str::to_string),
                (_, Some("belongs-to-collection")) if collection.is_none() => {
                    collection = text(tag).map(|name| (name, tag.attr("id").map(str::to_string)));
                }
                _ => {}
            },
            _ => {}
        }
    }
    if let Some(name) = calibre_series {
        meta.series = Some(name);
        meta.series_index = calibre_index;
    } else if let Some((name, id)) = collection {
        meta.series = Some(name);
        meta.series_index = id.and_then(|id| {
            let target = format!("#{id}");
            tags.iter()
                .find(|t| {
                    t.attr("refines") == Some(target.as_str())
                        && t.attr("property") == Some("group-position")
                })
                .and_then(|t| whole(&t.text))
        });
    }
    meta.cover = cover_href(&tags, cover_id.as_deref());
    meta
}

fn cover_href(tags: &[Tag], cover_id: Option<&str>) -> Option<String> {
    let items = || tags.iter().filter(|t| t.name == "item" && !t.closing);
    let image = |t: &&Tag| {
        t.attr("media-type")
            .is_some_and(|m| m.starts_with("image/"))
    };
    let href = |t: &Tag| t.attr("href").map(str::to_string);
    items()
        .find(|t| {
            t.attr("properties")
                .is_some_and(|p| p.split_whitespace().any(|p| p == "cover-image"))
        })
        .and_then(href)
        .or_else(|| {
            cover_id.and_then(|id| items().find(|t| t.attr("id") == Some(id)).and_then(href))
        })
        .or_else(|| {
            items()
                .filter(image)
                .find(|t| {
                    t.attr("id")
                        .is_some_and(|id| id.to_lowercase().contains("cover"))
                })
                .and_then(href)
        })
}

/// The chapters of the book in reading order: the spine of a package file as paths inside the EPUB. Only pages the
/// browser can show (HTML) are kept.
#[must_use]
pub fn spine(xml: &str, package: &str) -> Vec<String> {
    let tags = tags(xml);
    let pages: Vec<(&str, &str)> = tags
        .iter()
        .filter(|t| t.name == "item" && !t.closing)
        .filter(|t| t.attr("media-type").is_some_and(|m| m.contains("html")))
        .filter_map(|t| Some((t.attr("id")?, t.attr("href")?)))
        .collect();
    tags.iter()
        .filter(|t| t.name == "itemref" && !t.closing)
        .filter_map(|t| t.attr("idref"))
        .filter_map(|id| pages.iter().find(|(item, _)| item == &id))
        .map(|(_, href)| resolve(package, href))
        .collect()
}

/// `dir` of the package file joined with a manifest `href` (which may be percent-encoded and may climb with `..`).
#[must_use]
pub fn resolve(package: &str, href: &str) -> String {
    let mut parts: Vec<String> = package.rsplit_once('/').map_or_else(Vec::new, |(dir, _)| {
        dir.split('/').map(str::to_string).collect()
    });
    for part in decode(href.split('#').next().unwrap_or("")).split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other.to_string()),
        }
    }
    parts.join("/")
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = text.get(i + 1..i + 3)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
