use quench_serde::{Map, Value};

/// The MIME type of a Word document.
pub const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
/// The MIME type of a PowerPoint presentation.
pub const PPTX: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation";

/// A contiguous piece of a document with metadata describing where it came from (heading, page,
/// etc.). Chunks never span two segments, so every chunk inherits exactly one segment's metadata.
#[derive(Debug, Clone)]
pub struct Segment {
    pub text: String,
    pub metadata: Map,
}

impl Segment {
    /// A segment with no metadata.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            metadata: Map::new(),
        }
    }

    /// A segment with one metadata entry.
    pub fn with(text: impl Into<String>, key: &str, value: Value) -> Self {
        let mut metadata = Map::new();
        metadata.insert(key.to_string(), value);
        Self {
            text: text.into(),
            metadata,
        }
    }
}

/// Extract a document into labelled segments based on its MIME type.
pub fn extract_segments(mime_type: &str, data: &[u8]) -> Result<Vec<Segment>, String> {
    let segments = match mime_type {
        "application/pdf" => extract_pdf(data)?,
        DOCX => extract_docx(data)?,
        PPTX => extract_pptx(data)?,
        "text/csv" => vec![extract_csv(data)?],
        "text/markdown" => extract_markdown(&String::from_utf8_lossy(data)),
        "text/html" => vec![extract_html(&String::from_utf8_lossy(data))],
        other if is_plain_text_mime(other) => {
            let text = String::from_utf8_lossy(data).into_owned();
            match language_for_mime(other) {
                Some(lang) => vec![Segment::with(text, "language", Value::from(lang))],
                None => vec![Segment::new(text)],
            }
        }
        other => return Err(format!("Unsupported MIME type for extraction: {other}")),
    };

    let segments: Vec<Segment> = segments
        .into_iter()
        .filter(|s| !s.text.trim().is_empty())
        .collect();
    if segments.is_empty() {
        return Err(if mime_type == "application/pdf" {
            "No text content could be extracted from the file. A PDF made of scanned pages has none: add the pages as pictures (PNG, JPEG) instead."
        } else {
            "No text content could be extracted from the file"
        }
        .to_string());
    }
    Ok(segments)
}

impl Segment {
    /// Where in the document this is, as a person says it: `p. 3`, `slide 4`, `Introduction`, or empty.
    #[must_use]
    pub fn locator(&self) -> String {
        if let Some(n) = self.metadata.get("page").and_then(Value::as_i64) {
            return format!("p. {n}");
        }
        if let Some(n) = self.metadata.get("slide").and_then(Value::as_i64) {
            return format!("slide {n}");
        }
        for key in ["heading", "title"] {
            if let Some(s) = self.metadata.get(key).and_then(Value::as_str) {
                return s.to_string();
            }
        }
        String::new()
    }
}

/// Convenience wrapper returning the full plain text of a document.
pub fn extract_text(mime_type: &str, data: &[u8]) -> Result<String, String> {
    Ok(extract_segments(mime_type, data)?
        .into_iter()
        .map(|s| s.text)
        .collect::<Vec<_>>()
        .join("\n\n"))
}

/// MIME types ingested verbatim as plain text: everything textual plus structured formats whose
/// raw source is readable (JSON, YAML, ...). `text/csv`, `text/markdown` and `text/html` get dedicated extractors instead.
fn is_plain_text_mime(mime: &str) -> bool {
    mime.starts_with("text/")
        || matches!(
            mime,
            "application/json"
                | "application/yaml"
                | "application/toml"
                | "application/xml"
                | "application/sql"
        )
}

/// Language label for source code and structured data MIME types, so retrieval hits can name the language; `None` for generic text.
fn language_for_mime(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "application/json" => "json",
        "application/yaml" => "yaml",
        "application/toml" => "toml",
        "application/xml" => "xml",
        "application/sql" => "sql",
        "text/x-rust" => "rust",
        "text/x-python" => "python",
        "text/javascript" => "javascript",
        "text/x-typescript" => "typescript",
        "text/x-java" => "java",
        "text/x-kotlin" => "kotlin",
        "text/x-go" => "go",
        "text/x-c" => "c",
        "text/x-c++" => "cpp",
        "text/x-csharp" => "csharp",
        "text/x-ruby" => "ruby",
        "text/x-php" => "php",
        "text/x-swift" => "swift",
        "text/x-shellscript" => "shell",
        "text/css" => "css",
        _ => return None,
    })
}

fn extract_pdf(data: &[u8]) -> Result<Vec<Segment>, String> {
    let pages =
        quench_pdf::extract_pages(data).map_err(|e| format!("PDF text extraction failed: {e}"))?;
    Ok(pages
        .into_iter()
        .enumerate()
        .map(|(i, text)| {
            Segment::with(
                text,
                "page",
                Value::from(i64::try_from(i).unwrap_or(i64::MAX).saturating_add(1)),
            )
        })
        .collect())
}

/// Render CSV rows as "header: value" lines so each record stays readable and self-describing after chunking.
fn extract_csv(data: &[u8]) -> Result<Segment, String> {
    let text = std::str::from_utf8(data).map_err(|e| format!("CSV parsing failed: {e}"))?;
    let mut records = quench_convert::csv::records(text, b',', false)
        .map_err(|e| format!("CSV parsing failed: {e}"))?
        .into_iter();

    let headers: Vec<String> = records
        .next()
        .unwrap_or_default()
        .iter()
        .map(|h| h.trim().to_string())
        .collect();

    let mut out = String::new();
    for record in records {
        let line: Vec<String> = record
            .iter()
            .enumerate()
            .map(|(i, value)| match headers.get(i) {
                Some(h) if !h.is_empty() => format!("{}: {}", h, value.trim()),
                _ => value.trim().to_string(),
            })
            .collect();
        out.push_str(&line.join(", "));
        out.push('\n');
    }

    if out.trim().is_empty() {
        return Err("CSV file contains no data rows".to_string());
    }

    let mut segment = Segment::new(out);
    segment
        .metadata
        .insert("format".to_string(), Value::from("csv"));
    Ok(segment)
}

/// Flattens HTML to plain text: block elements become `\n\n`-separated
/// paragraphs, inline markup drops, scripts/styles/head are skipped.
fn extract_html(html: &str) -> Segment {
    use quench_html::{Document, NodeKind, Selector};

    /// Elements whose text starts a new paragraph in the flattened output.
    fn is_block(tag: &str) -> bool {
        matches!(
            tag,
            "p" | "div"
                | "section"
                | "article"
                | "header"
                | "footer"
                | "main"
                | "aside"
                | "nav"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "ul"
                | "ol"
                | "li"
                | "table"
                | "tr"
                | "blockquote"
                | "pre"
                | "figure"
                | "figcaption"
                | "br"
                | "hr"
        )
    }

    /// Elements whose entire subtree carries no readable content.
    fn is_skipped(tag: &str) -> bool {
        matches!(tag, "script" | "style" | "noscript" | "template" | "head")
    }

    let document = Document::parse(html);

    let title = Selector::parse("title")
        .ok()
        .and_then(|s| document.select(&s).next())
        .map(|t| t.text().trim().to_string())
        .filter(|t| !t.is_empty());

    let mut out = String::new();
    // Whether the source had whitespace before the next text node; inline markup ("a<b>b</b>") must not introduce spaces.
    let mut pending_space = false;
    for node in document.root_element().descendants() {
        match node.kind() {
            NodeKind::Element
                if node.name().is_some_and(is_block)
                    && !out.is_empty()
                    && !out.ends_with("\n\n") =>
            {
                out.push_str("\n\n");
                pending_space = false;
            }
            NodeKind::Text => {
                let text = node.as_text().unwrap_or_default();
                let skipped = node.ancestors().any(|a| a.name().is_some_and(is_skipped));
                if skipped {
                    continue;
                }
                let at_break = out.is_empty() || out.ends_with("\n\n");
                let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if collapsed.is_empty() {
                    // Whitespace-only node still separates its neighbours.
                    pending_space |= !at_break;
                    continue;
                }
                if !at_break && (pending_space || text.starts_with(char::is_whitespace)) {
                    out.push(' ');
                }
                out.push_str(&collapsed);
                pending_space = text.ends_with(char::is_whitespace);
            }
            _ => {}
        }
    }

    match title {
        Some(t) => Segment::with(out, "title", Value::from(t)),
        None => Segment::new(out),
    }
}

/// Split Markdown into segments delimited by ATX headings, tagging each with its nearest heading so retrieval hits can name a section.
fn extract_markdown(text: &str) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut current_heading: Option<String> = None;
    let mut buffer = String::new();

    let flush = |segments: &mut Vec<Segment>, heading: &Option<String>, buffer: &str| {
        if buffer.trim().is_empty() {
            return;
        }
        match heading {
            Some(h) => segments.push(Segment::with(
                buffer.trim_end().to_string(),
                "heading",
                Value::from(h.clone()),
            )),
            None => segments.push(Segment::new(buffer.trim_end().to_string())),
        }
    };

    for line in text.lines() {
        if let Some(heading) = parse_heading(line) {
            flush(&mut segments, &current_heading, &buffer);
            buffer.clear();
            current_heading = Some(heading);
        }
        buffer.push_str(line);
        buffer.push('\n');
    }
    flush(&mut segments, &current_heading, &buffer);

    if segments.is_empty() {
        segments.push(Segment::new(text.to_string()));
    }
    segments
}

/// The text of an ATX heading line (`## Title` -> "Title"), or None.
#[must_use]
pub fn parse_heading(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    if !trimmed.starts_with('#') {
        return None;
    }
    let hashes = trimmed.chars().take_while(|c| *c == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &trimmed[hashes..];
    // A real heading needs a space after the hashes (`#foo` is not a heading).
    if !rest.starts_with(' ') {
        return None;
    }
    let title = rest.trim().trim_end_matches('#').trim();
    (!title.is_empty()).then(|| title.to_string())
}

// ---------------------------------------------------------------------------------------------
// Office documents
// ---------------------------------------------------------------------------------------------

/// The most an archive entry may inflate to: a document of a few thousand pages is well under it.
const MAX_ENTRY: u64 = 64 * 1024 * 1024;

fn open_zip(data: &[u8]) -> Result<quench_archive::zip::Archive<std::io::Cursor<&[u8]>>, String> {
    quench_archive::zip::Archive::new(std::io::Cursor::new(data))
        .map_err(|e| format!("The file is not a readable Office document: {e}"))
}

/// A Word document, as paragraphs; a heading style starts a new segment named by it.
fn extract_docx(data: &[u8]) -> Result<Vec<Segment>, String> {
    let mut zip = open_zip(data)?;
    let xml = zip
        .read_by_name("word/document.xml", MAX_ENTRY)
        .map_err(|e| format!("The document has no text part: {e}"))?;
    let xml = String::from_utf8_lossy(&xml);
    let mut segments = Vec::new();
    let mut heading: Option<String> = None;
    let mut buffer = String::new();
    let flush = |segments: &mut Vec<Segment>, heading: &Option<String>, buffer: &mut String| {
        let text = buffer.trim().to_string();
        buffer.clear();
        if text.is_empty() {
            return;
        }
        match heading {
            Some(h) => segments.push(Segment::with(text, "heading", Value::from(h.clone()))),
            None => segments.push(Segment::new(text)),
        }
    };
    for paragraph in blocks(&xml, "w:p") {
        let text = runs(&paragraph, "w:t");
        if text.trim().is_empty() {
            continue;
        }
        if is_heading_style(&paragraph) {
            flush(&mut segments, &heading, &mut buffer);
            heading = Some(text.trim().to_string());
        }
        buffer.push_str(text.trim());
        buffer.push_str("\n\n");
    }
    flush(&mut segments, &heading, &mut buffer);
    Ok(segments)
}

fn is_heading_style(paragraph: &str) -> bool {
    paragraph
        .find("<w:pStyle")
        .and_then(|at| paragraph[at..].find("w:val=\""))
        .is_some_and(|rel| {
            let at = paragraph.find("<w:pStyle").unwrap_or(0) + rel + "w:val=\"".len();
            let name: String = paragraph[at..].chars().take_while(|c| *c != '"').collect();
            let lower = name.to_ascii_lowercase();
            lower.starts_with("heading") || lower == "title"
        })
}

/// A presentation: one segment per slide, in the order of the slide files' numbers.
fn extract_pptx(data: &[u8]) -> Result<Vec<Segment>, String> {
    let mut zip = open_zip(data)?;
    let mut slides: Vec<(u32, String)> = zip
        .entries()
        .iter()
        .filter_map(|e| {
            let name = e.name.as_str();
            let n = name
                .strip_prefix("ppt/slides/slide")?
                .strip_suffix(".xml")?;
            Some((n.parse().ok()?, name.to_string()))
        })
        .collect();
    slides.sort();
    let mut out = Vec::new();
    for (n, name) in slides {
        let xml = zip
            .read_by_name(&name, MAX_ENTRY)
            .map_err(|e| format!("A slide could not be read: {e}"))?;
        let xml = String::from_utf8_lossy(&xml);
        let paragraphs: Vec<String> = blocks(&xml, "a:p")
            .iter()
            .map(|p| runs(p, "a:t"))
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        if !paragraphs.is_empty() {
            out.push(Segment::with(
                paragraphs.join("\n\n"),
                "slide",
                Value::from(i64::from(n)),
            ));
        }
    }
    Ok(out)
}

/// The text between `<tag ...>` and `</tag>`, for each such element, in order. A flat scan: the elements read here do not
/// nest.
fn blocks(xml: &str, tag: &str) -> Vec<String> {
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(start) = xml[at..].find(&open) {
        let start = at + start;
        let after = start + open.len();
        // `<w:p` also starts `<w:pPr`; the tag name must end here.
        if !xml[after..].starts_with(['>', ' ', '/']) {
            at = after;
            continue;
        }
        let Some(end) = xml[after..].find(&close) else {
            break;
        };
        out.push(xml[start..after + end].to_string());
        at = after + end + close.len();
    }
    out
}

/// The text of every `<tag>` run in `block`, joined; tabs and breaks become spaces.
fn runs(block: &str, tag: &str) -> String {
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let mut out = String::new();
    let mut at = 0;
    while let Some(start) = block[at..].find(&open) {
        let start = at + start + open.len();
        if !block[start..].starts_with(['>', ' ']) {
            at = start;
            continue;
        }
        let Some(gt) = block[start..].find('>') else {
            break;
        };
        let from = start + gt + 1;
        let Some(end) = block[from..].find(&close) else {
            break;
        };
        out.push_str(&unescape(&block[from..from + end]));
        at = from + end + close.len();
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

// ---------------------------------------------------------------------------------------------
// Names and kinds
// ---------------------------------------------------------------------------------------------

/// The MIME type a file name says it has, for the extensions the extractor reads (and the images the service reads with a
/// vision model); `None` for anything else.
#[must_use]
pub fn mime_for_name(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "pdf" => "application/pdf",
        "docx" => DOCX,
        "pptx" => PPTX,
        "md" | "markdown" => "text/markdown",
        "txt" | "text" | "log" | "rst" | "tex" => "text/plain",
        "html" | "htm" => "text/html",
        "csv" => "text/csv",
        "json" => "application/json",
        "yaml" | "yml" => "application/yaml",
        "xml" => "application/xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => return None,
    })
}

/// Whether the MIME type is a picture, read by a vision model rather than the extractor.
#[must_use]
pub fn is_image_mime(mime: &str) -> bool {
    matches!(
        mime,
        "image/png" | "image/jpeg" | "image/webp" | "image/gif"
    )
}

/// Whether [`extract_segments`] reads this MIME type.
#[must_use]
pub fn is_readable_mime(mime: &str) -> bool {
    matches!(
        mime,
        "application/pdf" | "text/csv" | "text/markdown" | "text/html"
    ) || mime == DOCX
        || mime == PPTX
        || is_plain_text_mime(mime)
}
