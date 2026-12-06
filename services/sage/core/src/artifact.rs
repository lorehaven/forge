//! Artifacts: the code blocks of an answer that open in the canvas beside the chat.
//!
//! A page, a drawing or a document the person asked for comes as one fenced block. The canvas shows it (a page and a drawing run
//! in a sandbox, a document is drawn as markdown) and lets the person edit the text. Several blocks of one language through the
//! conversation are the versions of one artifact.

use crate::markdown::{Block, parse};
use crate::model::MessageNode;

/// What the canvas can do with a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A web page: runs in a sandbox.
    Html,
    /// A drawing: runs in the same sandbox.
    Svg,
    /// A document: drawn as an answer is.
    Markdown,
    /// A diagram in the mermaid notation (the part of it the canvas draws): shown as a drawing.
    Mermaid,
    /// Any other code long enough to be worth a panel: shown and edited, not run.
    Code,
}

impl Kind {
    /// Whether the canvas can show the block, not only its text.
    #[must_use]
    pub const fn has_preview(self) -> bool {
        !matches!(self, Self::Code)
    }
}

/// Lines from which a block of any language is offered to the canvas.
pub const MIN_CODE_LINES: usize = 12;

/// The language an edit block changes: ```` ```edit:html ```` changes the `html` artifact.
#[must_use]
pub fn edit_target(lang: &str) -> Option<String> {
    let lang = lang.trim().to_lowercase();
    lang.strip_prefix("edit:")
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

/// What a fence's language and code make of a block; `None` when it is a snippet that stays in the answer.
///
/// A fence without a language is looked at too: small models often leave the name off a page or a drawing.
#[must_use]
pub fn kind_of(lang: &str, code: &str) -> Option<Kind> {
    match lang.trim().to_lowercase().as_str() {
        "html" | "htm" => Some(Kind::Html),
        "svg" => Some(Kind::Svg),
        "markdown" | "md" => Some(Kind::Markdown),
        "mermaid" => Some(Kind::Mermaid),
        "code" | "" | "text" | "txt" => sniff(code),
        "console" | "shell-session" => None,
        l if l.starts_with("edit:") => None,
        _ if code.lines().count() >= MIN_CODE_LINES => Some(Kind::Code),
        _ => None,
    }
}

/// The page or drawing an unnamed block is, if it starts like one.
fn sniff(code: &str) -> Option<Kind> {
    let head: String = code
        .trim_start()
        .chars()
        .take(15)
        .collect::<String>()
        .to_lowercase();
    if head.starts_with("<!doctype html") || head.starts_with("<html") {
        Some(Kind::Html)
    } else if head.starts_with("<svg") {
        Some(Kind::Svg)
    } else {
        None
    }
}

/// The language an artifact is known by: what the fence said, or what an unnamed block turned out to be.
fn lang_of(lang: &str, kind: Kind) -> String {
    match (lang.trim().to_lowercase().as_str(), kind) {
        ("code" | "" | "text" | "txt", Kind::Html) => "html".to_string(),
        ("code" | "" | "text" | "txt", Kind::Svg) => "svg".to_string(),
        (other, _) => other.to_string(),
    }
}

/// The artifact a block is, if it is one.
#[must_use]
pub fn artifact_of(lang: &str, code: &str) -> Option<Artifact> {
    let kind = kind_of(lang, code)?;
    Some(Artifact {
        lang: lang_of(lang, kind),
        kind,
        code: code.to_string(),
    })
}

/// A block that can open in the canvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artifact {
    pub lang: String,
    pub kind: Kind,
    pub code: String,
}

/// The artifacts of one message's text, in order.
#[must_use]
pub fn in_text(text: &str) -> Vec<Artifact> {
    parse(text)
        .into_iter()
        .filter_map(|b| match b {
            Block::Code { lang, code } => artifact_of(&lang, &code),
            _ => None,
        })
        .collect()
}

/// One state of an artifact through the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub text: String,
    /// The edit block that made it from the version before, when Sage sent an edit and not the whole file.
    pub patch: Option<String>,
}

/// The versions of an artifact, oldest first.
///
/// Every whole block of language `lang` in the answers of the conversation is one, and so is every edit block that applies to
/// the version before it. An edit that does not apply is not a version.
#[must_use]
pub fn history(messages: &[MessageNode], lang: &str) -> Vec<Version> {
    let lang = lang.trim().to_lowercase();
    let mut out: Vec<Version> = Vec::new();
    for message in messages.iter().filter(|m| !m.is_user()) {
        for block in parse(&message.content) {
            let Block::Code { lang: fence, code } = block else {
                continue;
            };
            if edit_target(&fence).is_some_and(|t| t == lang) {
                if let Some(base) = out.last()
                    && let Ok(text) = apply_patch(&base.text, &code)
                {
                    out.push(Version {
                        text,
                        patch: Some(code),
                    });
                }
            } else if artifact_of(&fence, &code).is_some_and(|a| a.lang == lang) {
                out.push(Version {
                    text: code,
                    patch: None,
                });
            }
        }
    }
    out
}

/// The versions of an artifact, as text.
#[must_use]
pub fn versions(messages: &[MessageNode], lang: &str) -> Vec<String> {
    history(messages, lang)
        .into_iter()
        .map(|v| v.text)
        .collect()
}

/// The language and version the newest answer made or changed, if it did.
#[must_use]
pub fn latest_change(messages: &[MessageNode]) -> Option<(String, usize)> {
    let last = messages.last().filter(|m| !m.is_user())?;
    let langs: Vec<String> = parse(&last.content)
        .into_iter()
        .filter_map(|b| match b {
            Block::Code { lang, code } => {
                edit_target(&lang).or_else(|| artifact_of(&lang, &code).map(|a| a.lang))
            }
            _ => None,
        })
        .collect();
    let lang = langs.last()?.clone();
    let count = history(messages, &lang).len();
    // the answer must be where the last version came from
    let before = history(&messages[..messages.len() - 1], &lang).len();
    (count > before).then(|| (lang, count - 1))
}

/// Why an edit did not apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchError {
    /// The block has no `<<<<<<< SEARCH` ... `>>>>>>> REPLACE` part.
    NoHunks,
    /// The text to replace is nowhere in the artifact (the number of the part, from 1).
    NotFound(usize),
}

const SEARCH: &str = "<<<<<<< SEARCH";
const DIVIDER: &str = "=======";
const REPLACE: &str = ">>>>>>> REPLACE";

/// The parts of an edit block: (text to find, text to put in its place).
fn hunks(patch: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut lines = patch.lines().map(str::trim_end);
    while let Some(line) = lines.next() {
        if line.trim() != SEARCH {
            continue;
        }
        let (mut find, mut put) = (Vec::new(), Vec::new());
        let mut in_put = false;
        let mut closed = false;
        for line in lines.by_ref() {
            match line.trim() {
                DIVIDER if !in_put => in_put = true,
                REPLACE if in_put => {
                    closed = true;
                    break;
                }
                _ if in_put => put.push(line),
                _ => find.push(line),
            }
        }
        if closed {
            out.push((find.join("\n"), put.join("\n")));
        }
    }
    out
}

/// Where `find` is in `text`: as written, or else line by line ignoring the indentation and trailing spaces a model tends to
/// get wrong. The byte range of the lines it covers.
fn locate(text: &str, find: &str) -> Option<(usize, usize)> {
    if find.is_empty() {
        return None;
    }
    if let Some(at) = text.find(find) {
        return Some((at, at + find.len()));
    }
    let wanted: Vec<&str> = find.lines().map(str::trim).collect();
    if wanted.iter().all(|l| l.is_empty()) {
        return None;
    }
    let mut starts = Vec::new();
    let mut at = 0;
    for line in text.split('\n') {
        starts.push((at, line));
        at += line.len() + 1;
    }
    'start: for i in 0..starts.len() {
        if i + wanted.len() > starts.len() {
            break;
        }
        for (j, w) in wanted.iter().enumerate() {
            if starts[i + j].1.trim() != *w {
                continue 'start;
            }
        }
        let (from, _) = starts[i];
        let (last_at, last) = starts[i + wanted.len() - 1];
        return Some((from, last_at + last.len()));
    }
    None
}

/// An artifact with the parts of an edit block applied one after the other.
///
/// # Errors
/// [`PatchError::NoHunks`] when the block has no part, [`PatchError::NotFound`] for the first part whose text is not in the artifact.
pub fn apply_patch(base: &str, patch: &str) -> Result<String, PatchError> {
    let parts = hunks(patch);
    if parts.is_empty() {
        return Err(PatchError::NoHunks);
    }
    let mut text = base.to_string();
    for (n, (find, put)) in parts.iter().enumerate() {
        let (from, to) = locate(&text, find).ok_or(PatchError::NotFound(n + 1))?;
        text.replace_range(from..to, put);
    }
    Ok(text)
}

/// The page the sandbox runs for an artifact: a page as it is, a drawing on a plain page.
#[must_use]
pub fn page_of(kind: Kind, code: &str) -> String {
    match kind {
        Kind::Mermaid => match crate::diagram::render_svg(code) {
            Ok(svg) => page_of(Kind::Svg, &svg),
            Err(why) => format!(
                "<!doctype html><meta charset=\"utf-8\"><body style=\"font:14px sans-serif;padding:1rem\"><p>{}</p>",
                crate::diagram::escape(&why)
            ),
        },
        Kind::Svg => format!(
            "<!doctype html><meta charset=\"utf-8\"><style>html,body{{margin:0;height:100%}}svg{{max-width:100%;max-height:100%}}</style>{code}"
        ),
        _ => code.to_string(),
    }
}

/// A file name for downloading an artifact.
#[must_use]
pub fn file_name(lang: &str, kind: Kind) -> String {
    let extension = match kind {
        Kind::Html => "html",
        Kind::Svg => "svg",
        Kind::Markdown => "md",
        Kind::Mermaid => "mmd",
        Kind::Code => match lang.trim().to_lowercase().as_str() {
            "rust" | "rs" => "rs",
            "python" | "py" => "py",
            "javascript" | "js" => "js",
            "typescript" | "ts" => "ts",
            "bash" | "sh" | "shell" => "sh",
            "json" => "json",
            "css" => "css",
            "sql" => "sql",
            "go" => "go",
            "java" => "java",
            "c" => "c",
            "cpp" | "c++" => "cpp",
            "toml" => "toml",
            "yaml" | "yml" => "yaml",
            _ => "txt",
        },
    };
    format!("artifact.{extension}")
}
