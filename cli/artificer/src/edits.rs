//! SEARCH/REPLACE edit blocks: the worker's only way to change files.
//!
//! ```text
//! src/lib.rs
//! <<<<<<< SEARCH
//! old lines
//! =======
//! new lines
//! >>>>>>> REPLACE
//! ```
//!
//! An empty SEARCH section creates a file, or replaces a whole existing one (small models copy long SEARCH text badly,
//! so rewriting a small file is the reliable way to fix it; a replacement far shorter than the file is refused as a
//! likely truncation). A block with nothing in either section changes nothing in a file that exists: it is how a model
//! says that the file is fine as it is. Applying is all-or-nothing: if any block fails, nothing is written and every
//! failure is reported so the worker can fix them in one retry.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub path: String,
    pub search: Vec<String>,
    pub replace: Vec<String>,
}

fn is_marker(line: &str, ch: char) -> bool {
    let t = line.trim();
    t.len() >= 5 && t.chars().take(5).all(|c| c == ch)
}

pub fn clean_path(line: &str) -> String {
    let path_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/');
    // Models decorate the name (`**src/a.rs**`, `<file src/a.rs>`, `File: src/a.rs`): take the last path-like word.
    let cleaned = line.replace(['<', '>', '`', '*', '"', '\'', ':'], " ");
    cleaned
        .split_whitespace()
        .rev()
        .find(|w| w.chars().all(path_char) && (w.contains('.') || w.contains('/')))
        .map_or_else(|| cleaned.trim().to_string(), str::to_string)
}

/// Extract every edit block from a model reply. Lenient about fences and decoration around the file name.
#[must_use]
pub fn parse(text: &str) -> Vec<Edit> {
    let lines: Vec<&str> = text.lines().collect();
    let mut edits = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if is_marker(line, '<') && line.to_ascii_uppercase().contains("SEARCH") {
            // The file name is the nearest earlier line that is not blank or a code fence.
            let path = lines[..i]
                .iter()
                .rev()
                .find(|l| !l.trim().is_empty() && !l.trim().starts_with("```"))
                .map(|l| clean_path(l))
                .unwrap_or_default();
            let mut search = Vec::new();
            let mut j = i + 1;
            while j < lines.len() && !is_marker(lines[j], '=') {
                search.push(lines[j].to_string());
                j += 1;
            }
            let mut replace = Vec::new();
            j += 1;
            while j < lines.len()
                && !(is_marker(lines[j], '>') && lines[j].to_ascii_uppercase().contains("REPLACE"))
            {
                replace.push(lines[j].to_string());
                j += 1;
            }
            if j < lines.len() {
                edits.push(Edit {
                    path,
                    search,
                    replace,
                });
            }
            i = j;
        }
        i += 1;
    }
    edits
}

/// A path the worker may touch: relative, inside the tree, not under `.git`.
pub fn safe_path(path: &str) -> Result<PathBuf, String> {
    if path.is_empty() {
        return Err("an edit block has no file name above it".into());
    }
    let p = Path::new(path);
    if p.is_absolute() {
        return Err(format!(
            "`{path}` is absolute; use a path relative to the repository root"
        ));
    }
    for c in p.components() {
        match c {
            Component::Normal(name) if name == ".git" => {
                return Err(format!("`{path}` is inside .git"));
            }
            Component::Normal(_) | Component::CurDir => {}
            _ => return Err(format!("`{path}` leaves the repository")),
        }
    }
    Ok(p.to_path_buf())
}

const NO_MATCH: &str = "does not match the file; copy the lines exactly as they appear";

/// Find where `needle` occurs in `hay` as a run of whole lines. Tries exact lines, then ignoring trailing
/// whitespace, then ignoring indentation as well.
fn find_run(hay: &[String], needle: &[String]) -> Result<usize, String> {
    type Norm = fn(&str) -> &str;
    let tiers: [Norm; 3] = [|s| s, |s| s.trim_end(), |s| s.trim()];
    for norm in tiers {
        let hits: Vec<usize> = (0..=hay.len().saturating_sub(needle.len()))
            .filter(|&start| {
                hay.len() >= needle.len()
                    && needle
                        .iter()
                        .enumerate()
                        .all(|(k, n)| norm(&hay[start + k]) == norm(n))
            })
            .collect();
        match hits.len() {
            0 => {}
            1 => return Ok(hits[0]),
            n => {
                return Err(format!(
                    "matches {n} places; add more surrounding lines to make it unique"
                ));
            }
        }
    }
    Err(NO_MATCH.into())
}

/// The one other file of the step in which the lines `edit` searches for stand exactly once. `files` has the contents
/// as the earlier blocks of the same reply left them.
fn elsewhere<'a>(
    root: &Path,
    files: &BTreeMap<String, (Vec<String>, bool)>,
    allowed: Option<&'a [String]>,
    edit: &Edit,
) -> Option<&'a str> {
    let holds = |path: &str| {
        let lines = files.get(path).map(|(lines, _)| lines.clone()).or_else(|| {
            let content = std::fs::read_to_string(root.join(path)).ok()?;
            Some(split_lines(&content))
        });
        lines.is_some_and(|lines| find_run(&lines, &edit.search).is_ok())
    };
    let mut others = allowed?
        .iter()
        .filter(|path| **path != edit.path && holds(path));
    let first = others.next()?;
    others.next().is_none().then_some(first.as_str())
}

fn split_lines(content: &str) -> Vec<String> {
    content.lines().map(str::to_string).collect()
}

/// Apply `edits` under `root`. On success returns the changed files; on failure returns every problem and writes
/// nothing. `allowed` limits which files may be touched (`None` = any).
#[allow(clippy::too_many_lines)]
pub fn apply(
    root: &Path,
    edits: &[Edit],
    allowed: Option<&[String]>,
) -> Result<Vec<String>, Vec<String>> {
    let mut errors = Vec::new();
    // path -> (lines, original ended with newline)
    let mut files: BTreeMap<String, (Vec<String>, bool)> = BTreeMap::new();
    // Files that do not exist yet: a block for one of those creates it, whatever its SEARCH section says.
    let mut missing: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (n, edit) in edits.iter().enumerate() {
        let label = format!("block {} ({})", n + 1, edit.path);
        if let Err(e) = safe_path(&edit.path) {
            errors.push(format!("{label}: {e}"));
            continue;
        }
        // "no change needed", said with an empty block: nothing to do, whichever file it names
        let blank = |lines: &[String]| lines.iter().all(|l| l.trim().is_empty());
        if blank(&edit.search) && blank(&edit.replace) && root.join(&edit.path).is_file() {
            continue;
        }
        if let Some(allowed) = allowed
            && !allowed.iter().any(|a| a == &edit.path)
        {
            errors.push(format!(
                "{label}: this file is not part of the step; you may only edit: {}",
                allowed.join(", ")
            ));
            continue;
        }
        if !files.contains_key(&edit.path) {
            let full = root.join(&edit.path);
            match std::fs::read_to_string(&full) {
                Ok(content) => {
                    files.insert(
                        edit.path.clone(),
                        (
                            split_lines(&content),
                            content.ends_with('\n') || content.is_empty(),
                        ),
                    );
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    missing.insert(edit.path.clone());
                    files.insert(edit.path.clone(), (Vec::new(), true));
                }
                Err(e) => {
                    errors.push(format!("{label}: cannot read the file: {e}"));
                    continue;
                }
            }
        }
        let Some((lines, _)) = files.get_mut(&edit.path) else {
            continue;
        };
        if missing.contains(&edit.path) {
            lines.clone_from(&edit.replace);
            missing.remove(&edit.path);
            continue;
        }
        if edit.search.iter().all(|l| l.trim().is_empty()) {
            let existing = lines.iter().filter(|l| !l.trim().is_empty()).count();
            let incoming = edit.replace.iter().filter(|l| !l.trim().is_empty()).count();
            if existing >= 10 && incoming * 10 < existing * 3 {
                errors.push(format!(
                    "{label}: replacing the whole file ({existing} lines) with only {incoming} lines looks like a truncation; \
                     send the complete file, or use SEARCH/REPLACE on specific lines"
                ));
            } else {
                lines.clone_from(&edit.replace);
            }
            continue;
        }
        match find_run(lines, &edit.search) {
            Ok(at) => {
                lines.splice(at..at + edit.search.len(), edit.replace.iter().cloned());
            }
            Err(why) => {
                // a block filed under the wrong name is refused all the same, but the next reply can put it right
                let other = (why == NO_MATCH)
                    .then(|| elsewhere(root, &files, allowed, edit))
                    .flatten();
                let hint = other.map_or_else(String::new, |other| {
                    format!(". These lines are in `{other}`: if you meant that file, put its path above the block")
                });
                errors.push(format!(
                    "{label}: the SEARCH section (starting `{}`) {why}{hint}",
                    edit.search.first().map_or("", |s| s.trim())
                ));
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let mut changed = Vec::new();
    for (path, (lines, newline)) in files {
        let full = root.join(&path);
        let mut text = lines.join("\n");
        if newline && !text.is_empty() {
            text.push('\n');
        }
        if let Some(parent) = full.parent()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            return Err(vec![format!("{path}: cannot create the directory: {e}")]);
        }
        if let Err(e) = std::fs::write(&full, text) {
            return Err(vec![format!("{path}: cannot write: {e}")]);
        }
        changed.push(path);
    }
    Ok(changed)
}
