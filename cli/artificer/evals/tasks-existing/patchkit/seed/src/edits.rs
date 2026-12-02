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
//! likely truncation). Applying is all-or-nothing: if any block fails, nothing is written and
//! every failure is reported so the worker can fix them in one retry.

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

fn clean_path(line: &str) -> String {
    let path_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/');
    // Models decorate the name (`**src/a.rs**`, `<file src/a.rs>`, `File: src/a.rs`): take the last path-like word.
    let cleaned = line.replace(['<', '>', '`', '*', '"', '\'', ':'], " ");
    cleaned
        .split_whitespace()
        .rev()
        .find(|w| w.chars().all(path_char) && (w.contains('.') || w.contains('/')))
        .map(str::to_string)
        .unwrap_or_else(|| cleaned.trim().to_string())
}

/// Extract every edit block from a model reply. Lenient about fences and decoration around the file name.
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
            0 => continue,
            1 => return Ok(hits[0]),
            n => {
                return Err(format!(
                    "matches {n} places; add more surrounding lines to make it unique"
                ));
            }
        }
    }
    Err("does not match the file; copy the lines exactly as they appear".into())
}

fn split_lines(content: &str) -> Vec<String> {
    content.lines().map(str::to_string).collect()
}

/// Apply `edits` under `root`. On success returns the changed files; on failure returns every problem and writes
/// nothing. `allowed` limits which files may be touched (`None` = any).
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
            *lines = edit.replace.clone();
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
                *lines = edit.replace.clone();
            }
            continue;
        }
        match find_run(lines, &edit.search) {
            Ok(at) => {
                lines.splice(at..at + edit.search.len(), edit.replace.iter().cloned());
            }
            Err(why) => errors.push(format!(
                "{label}: the SEARCH section (starting `{}`) {why}",
                edit.search.first().map(|s| s.trim()).unwrap_or("")
            )),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn block(path: &str, search: &str, replace: &str) -> String {
        format!("{path}\n<<<<<<< SEARCH\n{search}=======\n{replace}>>>>>>> REPLACE\n")
    }

    #[test]
    fn parses_plain_and_fenced_blocks() {
        let text = format!(
            "Here you go:\n\n```rust\n{}```\n\n**src/b.rs**\n```\n<<<<<<< SEARCH\n=======\nfn b() {{}}\n>>>>>>> REPLACE\n```\n",
            block("src/a.rs", "let x = 1;\n", "let x = 2;\n")
        );
        let edits = parse(&text);
        assert_eq!(edits.len(), 2);
        assert_eq!(edits[0].path, "src/a.rs");
        assert_eq!(edits[0].search, vec!["let x = 1;"]);
        assert_eq!(edits[0].replace, vec!["let x = 2;"]);
        assert_eq!(edits[1].path, "src/b.rs");
        assert!(edits[1].search.is_empty());
    }

    #[test]
    fn decorated_file_names_are_reduced_to_the_path() {
        for (line, want) in [
            ("<file src/tokenizer.rs>", "src/tokenizer.rs"),
            ("<file path>src/tokenizer.rs>", "src/tokenizer.rs"),
            ("**src/a.rs**", "src/a.rs"),
            ("File: `src/a.rs`:", "src/a.rs"),
            ("Cargo.toml", "Cargo.toml"),
            ("./src/a.rs", "./src/a.rs"),
        ] {
            assert_eq!(clean_path(line), want, "{line}");
        }
    }

    #[test]
    fn ignores_an_unterminated_block() {
        assert!(parse("a.rs\n<<<<<<< SEARCH\nfoo\n=======\nbar\n").is_empty());
    }

    #[test]
    fn replaces_exactly_and_keeps_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "fn a() {\n    1\n}\nfn b() {}\n").unwrap();
        let edits = parse(&block("a.rs", "    1\n", "    2\n"));
        let changed = apply(dir.path(), &edits, None).unwrap();
        assert_eq!(changed, vec!["a.rs"]);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.rs")).unwrap(),
            "fn a() {\n    2\n}\nfn b() {}\n"
        );
    }

    #[test]
    fn tolerates_wrong_indentation_when_unambiguous() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "fn a() {\n    let x = 1;\n}\n").unwrap();
        let edits = parse(&block("a.rs", "let x = 1;\n", "let x = 2;\n"));
        apply(dir.path(), &edits, None).unwrap();
        assert!(
            std::fs::read_to_string(dir.path().join("a.rs"))
                .unwrap()
                .contains("let x = 2;")
        );
    }

    #[test]
    fn a_missing_file_is_created_even_if_search_has_text() {
        let dir = tempfile::tempdir().unwrap();
        let edits = parse(&block(
            "src/new.rs",
            "=== src/new.rs === (does not exist yet)\n",
            "pub fn n() {}\n",
        ));
        apply(dir.path(), &edits, None).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("src/new.rs")).unwrap(),
            "pub fn n() {}\n"
        );
    }

    #[test]
    fn creates_a_file_with_an_empty_search() {
        let dir = tempfile::tempdir().unwrap();
        let edits = parse(&block("src/new.rs", "", "pub fn n() {}\n"));
        apply(dir.path(), &edits, None).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("src/new.rs")).unwrap(),
            "pub fn n() {}\n"
        );
    }

    #[test]
    fn an_empty_search_rewrites_an_existing_file_unless_it_truncates() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "x\n").unwrap();
        apply(dir.path(), &parse(&block("a.rs", "", "y\nz\n")), None).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.rs")).unwrap(),
            "y\nz\n"
        );

        let long: String = (0..20).map(|i| format!("line {i}\n")).collect();
        std::fs::write(dir.path().join("b.rs"), &long).unwrap();
        let errs = apply(dir.path(), &parse(&block("b.rs", "", "only\n")), None).unwrap_err();
        assert!(errs[0].contains("truncation"));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("b.rs")).unwrap(),
            long
        );
    }

    #[test]
    fn rejects_ambiguous_and_missing_matches_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "x\nx\ny\n").unwrap();
        let text = format!(
            "{}{}",
            block("a.rs", "x\n", "z\n"),
            block("a.rs", "nope\n", "z\n")
        );
        let errs = apply(dir.path(), &parse(&text), None).unwrap_err();
        assert_eq!(errs.len(), 2);
        assert!(errs[0].contains("matches 2 places"));
        assert!(errs[1].contains("does not match"));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.rs")).unwrap(),
            "x\nx\ny\n"
        );
    }

    #[test]
    fn rejects_paths_outside_the_tree_or_the_step() {
        let dir = tempfile::tempdir().unwrap();
        for bad in ["../x.rs", "/etc/passwd", ".git/config", "a/../../x"] {
            let errs = apply(dir.path(), &parse(&block(bad, "", "x\n")), None).unwrap_err();
            assert_eq!(errs.len(), 1, "{bad}");
        }
        let allowed = vec!["a.rs".to_string()];
        let errs = apply(
            dir.path(),
            &parse(&block("b.rs", "", "x\n")),
            Some(&allowed),
        )
        .unwrap_err();
        assert!(errs[0].contains("you may only edit: a.rs"));
        assert!(!dir.path().join("b.rs").exists());
    }

    #[test]
    fn a_file_without_a_final_newline_keeps_that() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "one\ntwo").unwrap();
        apply(
            dir.path(),
            &parse(&block("a.txt", "two\n", "three\n")),
            None,
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "one\nthree"
        );
    }
}
