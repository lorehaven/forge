//! Deterministic repair of compile errors rustc already knows the fix for.
//!
//! That is a missing `use` (`help: consider importing this struct`), and any other suggestion the compiler itself marks
//! `MachineApplicable` (a missing `mut`, ...). Applying them costs a compile and no model call. Language models burned several 90-second attempts per run on `PathBuf`,
//! `BufRead`, `Write` and `Read` before this existed. Suggestions rustc is less sure of are left to the model.

use crate::config::Gate;
use quench_core::error::Result;
use quench_serde::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// A `use` line to insert at a byte offset of a file (path relative to the project).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Insertion {
    pub file: String,
    pub at: usize,
    pub line: String,
}

/// The import suggestions in `cargo check --message-format=json` output.
///
/// For each error the candidates are the pure
/// insertions that start with `use `; one candidate is taken, or the single `std`/`core`/`alloc` one among several, and an
/// ambiguous name is left to the model.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn import_suggestions(json_lines: &str) -> Vec<Insertion> {
    let mut found = BTreeSet::new();
    for line in json_lines.lines() {
        let Ok(v) = quench_serde::json::from_str::<Value>(line) else {
            continue;
        };
        if v["reason"] != "compiler-message" || v["message"]["level"] != "error" {
            continue;
        }
        let mut candidates: Vec<Insertion> = Vec::new();
        for child in v["message"]["children"].as_array().into_iter().flatten() {
            for span in child["spans"].as_array().into_iter().flatten() {
                let (Some(text), Some(file)) = (
                    span["suggested_replacement"].as_str(),
                    span["file_name"].as_str(),
                ) else {
                    continue;
                };
                let (start, end) = (span["byte_start"].as_u64(), span["byte_end"].as_u64());
                if text.trim_start().starts_with("use ") && start.is_some() && start == end {
                    candidates.push(Insertion {
                        file: file.to_string(),
                        at: start.unwrap_or(0) as usize,
                        line: text.trim().to_string(),
                    });
                }
            }
        }
        candidates.sort();
        candidates.dedup();
        let std_only: Vec<&Insertion> = candidates
            .iter()
            .filter(|c| {
                ["use std::", "use core::", "use alloc::"]
                    .iter()
                    .any(|p| c.line.starts_with(p))
            })
            .collect();
        let pick = match (candidates.len(), std_only.len()) {
            (1, _) => candidates.first().cloned(),
            (_, 1) => std_only.first().map(|c| (*c).clone()),
            _ => None,
        };
        if let Some(p) = pick {
            found.insert(p);
        }
    }
    found.into_iter().collect()
}

/// Insert the lines into the files under `root`.
///
/// Insertions in one file go from the back to the front so that the byte
/// offsets stay valid. Returns the `file: use ...;` lines that were applied. Paths that leave `root` are ignored.
pub fn apply(root: &Path, insertions: &[Insertion]) -> Result<Vec<String>> {
    let mut by_file: BTreeMap<&str, BTreeMap<usize, BTreeSet<&str>>> = BTreeMap::new();
    for i in insertions {
        if crate::edits::safe_path(&i.file).is_ok() {
            by_file
                .entry(&i.file)
                .or_default()
                .entry(i.at)
                .or_default()
                .insert(&i.line);
        }
    }
    let mut applied = Vec::new();
    for (file, spots) in by_file {
        let path = root.join(file);
        let Ok(mut text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for (at, lines) in spots.into_iter().rev() {
            if at > text.len() || !text.is_char_boundary(at) {
                continue;
            }
            // one blank line after the imports, as rustc suggests
            let block = format!(
                "{}\n{}",
                lines.iter().copied().collect::<Vec<_>>().join("\n"),
                if at == 0 { "\n" } else { "" }
            );
            text.insert_str(at, &block);
            applied.extend(lines.iter().map(|l| format!("{file}: {l}")));
        }
        std::fs::write(&path, text)?;
    }
    Ok(applied)
}

/// One replacement of the bytes `start..end` of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub file: String,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// The suggestions marked `MachineApplicable`, at most one per error; the parts of one suggestion belong together.
/// Suggestions inside macro expansions are skipped (their offsets point elsewhere).
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn machine_suggestions(json_lines: &str) -> Vec<Vec<Part>> {
    let mut found: Vec<Vec<Part>> = Vec::new();
    for line in json_lines.lines() {
        let Ok(v) = quench_serde::json::from_str::<Value>(line) else {
            continue;
        };
        if v["reason"] != "compiler-message" || v["message"]["level"] != "error" {
            continue;
        }
        let fix = v["message"]["children"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|child| {
                let spans = child["spans"].as_array()?;
                let parts: Vec<Part> = spans
                    .iter()
                    .filter(|s| {
                        s["suggestion_applicability"] == "MachineApplicable"
                            && s["expansion"].is_null()
                    })
                    .filter_map(|s| {
                        Some(Part {
                            file: s["file_name"].as_str()?.to_string(),
                            start: s["byte_start"].as_u64()? as usize,
                            end: s["byte_end"].as_u64()? as usize,
                            text: s["suggested_replacement"].as_str()?.to_string(),
                        })
                    })
                    .collect();
                (!parts.is_empty() && parts.len() == spans.len()).then_some(parts)
            });
        if let Some(fix) = fix
            && !found.contains(&fix)
        {
            found.push(fix);
        }
    }
    found
}

/// Apply whole suggestions, skipping any that overlaps one already taken, leaves `root`, or would touch an assertion in a
/// test file (what a test expects is never the compiler's to change).
///
/// Returns `file:line: ...` descriptions.
pub fn apply_suggestions(root: &Path, fixes: &[Vec<Part>]) -> Result<Vec<String>> {
    let mut texts: BTreeMap<String, String> = BTreeMap::new();
    let mut taken: BTreeMap<String, Vec<Part>> = BTreeMap::new();
    let mut applied = Vec::new();
    'fix: for fix in fixes {
        let mut notes = Vec::new();
        for p in fix {
            if crate::edits::safe_path(&p.file).is_err() {
                continue 'fix;
            }
            if !texts.contains_key(&p.file) {
                let Ok(t) = std::fs::read_to_string(root.join(&p.file)) else {
                    continue 'fix;
                };
                texts.insert(p.file.clone(), t);
            }
            let text = &texts[&p.file];
            if p.start > p.end
                || p.end > text.len()
                || !text.is_char_boundary(p.start)
                || !text.is_char_boundary(p.end)
            {
                continue 'fix;
            }
            let clash = taken.get(&p.file).is_some_and(|ts| {
                ts.iter()
                    .any(|t| p.start < t.end.max(t.start + 1) && t.start < p.end.max(p.start + 1))
            });
            let line_start = text[..p.start].rfind('\n').map_or(0, |i| i + 1);
            let line_end = text[p.end..].find('\n').map_or(text.len(), |i| p.end + i);
            if clash
                || ((p.file.starts_with("tests/") || p.file.contains("/tests/"))
                    && text[line_start..line_end].contains("assert"))
            {
                continue 'fix;
            }
            notes.push(format!(
                "{}:{}: `{}` -> `{}`",
                p.file,
                text[..p.start].matches('\n').count() + 1,
                text[p.start..p.end].trim(),
                p.text.trim()
            ));
        }
        for p in fix {
            taken.entry(p.file.clone()).or_default().push(p.clone());
        }
        applied.extend(notes);
    }
    for (file, mut parts) in taken {
        let mut text = texts[&file].clone();
        parts.sort_by_key(|p| std::cmp::Reverse((p.start, p.end)));
        for p in parts {
            text.replace_range(p.start..p.end, &p.text);
        }
        std::fs::write(root.join(&file), text)?;
    }
    Ok(applied)
}

/// What one round of [`auto_fix`] changed.
#[derive(Debug)]
pub enum Fixed {
    Nothing,
    Imports(Vec<String>),
    Suggestions(Vec<String>),
}

/// Compile with JSON diagnostics and apply what rustc is sure of.
///
/// The unambiguous imports go first, and when there are none, the `MachineApplicable` suggestions (one kind per round,
/// because applying changes the byte offsets). With `suggestions` off only the imports are fixed.
pub async fn auto_fix(gate: &Gate, dir: &Path, suggestions: bool) -> Result<Fixed> {
    let args = ["check", "--all-targets", "--message-format=json", "--quiet"].map(String::from);
    let cmd = crate::sandbox::cargo(gate, dir, &args).await?;
    let Some(output) = crate::gate::output_within(cmd, gate.timeout_secs).await? else {
        return Ok(Fixed::Nothing);
    };
    let json = String::from_utf8_lossy(&output.stdout);
    let imports = apply(dir, &import_suggestions(&json))?;
    if !imports.is_empty() {
        return Ok(Fixed::Imports(imports));
    }
    if !suggestions {
        return Ok(Fixed::Nothing);
    }
    let other = apply_suggestions(dir, &machine_suggestions(&json))?;
    Ok(if other.is_empty() {
        Fixed::Nothing
    } else {
        Fixed::Suggestions(other)
    })
}
