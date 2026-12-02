//! Git worktrees and what the models get to see of a repository.

use crate::checks;
use quench_core::bail;
use quench_core::error::{Context, Result};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::process::Command;

static GIT_ALLOWED: AtomicBool = AtomicBool::new(true);

/// Forbid every git invocation in this process, read-only ones included (`artificer chat` does this: it works in plain
/// directories and never touches version control).
pub fn forbid_git() {
    GIT_ALLOWED.store(false, Ordering::SeqCst);
}

pub fn git_allowed() -> bool {
    GIT_ALLOWED.load(Ordering::SeqCst)
}

pub async fn git(dir: &Path, args: &[&str]) -> Result<String> {
    if !git_allowed() {
        bail!("git is disabled in this session (git {})", args.join(" "));
    }
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=artificer",
            "-c",
            "user.email=artificer@localhost",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .await
        .context("running git")?;
    if !output.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// A file of this name marks a directory as holding runs; its content is not project source.
pub const RUN_DIR_MARKER: &str = ".artificer-run-dir";

/// Files under `dir` (relative, `/`-separated, sorted), skipping `target`, `.git` and run directories.
#[must_use]
pub fn walk_files(dir: &Path) -> Vec<String> {
    fn go(root: &Path, dir: &Path, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == "target"
                || name == ".git"
                || name == ".artificer"
                || (name == "Cargo.lock" && dir == root)
            {
                continue;
            }
            let path = entry.path();
            if path.is_dir() {
                // a run directory inside the project (logs, memory) is not part of it
                if !path.join(RUN_DIR_MARKER).exists() {
                    go(root, &path, out);
                }
            } else if let Ok(rel) = path.strip_prefix(root) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let mut out = Vec::new();
    go(dir, dir, &mut out);
    out.sort();
    out
}

/// One hunk covering what changed between two texts (common prefix and suffix trimmed).
fn simple_diff(path: &str, old: Option<&str>, new: Option<&str>) -> String {
    let old_lines: Vec<&str> = old.map(|t| t.lines().collect()).unwrap_or_default();
    let new_lines: Vec<&str> = new.map(|t| t.lines().collect()).unwrap_or_default();
    let prefix = old_lines
        .iter()
        .zip(&new_lines)
        .take_while(|(a, b)| a == b)
        .count();
    let suffix = old_lines[prefix..]
        .iter()
        .rev()
        .zip(new_lines[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let mut out = format!(
        "--- {path}{}\n",
        if old.is_none() {
            " (new file)"
        } else if new.is_none() {
            " (deleted)"
        } else {
            ""
        }
    );
    for l in &old_lines[prefix..old_lines.len() - suffix] {
        let _ = writeln!(out, "-{l}");
    }
    for l in &new_lines[prefix..new_lines.len() - suffix] {
        let _ = writeln!(out, "+{l}");
    }
    out
}

/// Files the run is about to write, or has written, that someone else changed in the meantime. The run stops and leaves
/// them alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Foreign(pub Vec<String>);

impl std::fmt::Display for Foreign {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "changed by someone else while the run was working on them: {}",
            self.0.join(", ")
        )
    }
}

impl std::error::Error for Foreign {}

/// A file [`Worktree::reset`] did not put back because it no longer holds what the run left there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub path: String,
    /// What the file held before the run wrote to it (`None`: it did not exist).
    pub before: Option<Vec<u8>>,
}

/// What the run did to one file since the last commit. `None` stands for "no such file".
#[derive(Debug, Clone)]
struct Owned {
    before: Option<Vec<u8>>,
    left: Option<Vec<u8>>,
}

#[derive(Debug, Default)]
struct Ledger {
    /// The files the run has written since the last commit.
    owned: BTreeMap<String, Owned>,
    /// What files held when the run last read them in order to change them.
    seen: BTreeMap<String, Option<Vec<u8>>>,
    /// The sources as they were before a tool that has not been accounted for yet (the run may be stopped while it
    /// works).
    tool: BTreeMap<String, Vec<u8>>,
}

/// A copy of the Rust sources taken before a tool (`cargo fmt`, the compiler fix-ups) rewrites files of its choosing.
#[derive(Debug)]
pub struct BeforeTool(BTreeMap<String, Vec<u8>>);

/// What to do with a file a tool changed that the run had not written itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Others {
    /// The change is part of the run's work (a fix the compiler asked for).
    Adopt,
    /// Put the file back: the run has no business changing it (formatting).
    Restore,
}

/// A checkout the loop works in.
///
/// With git it is an isolated worktree on its own branch (the source repository's
/// working tree is never touched). Without git it is a plain directory that other people may be editing too, so the
/// run keeps a record of the files it wrote itself: only those are ever put back, only while they still hold what the
/// run left in them, and a file that changed under the run's hands stops it.
#[derive(Debug)]
pub struct Worktree {
    pub dir: PathBuf,
    pub branch: String,
    git: bool,
    ledger: Mutex<Ledger>,
}

impl Worktree {
    pub async fn create(repo: &Path, worktrees: &Path, id: &str) -> Result<Self> {
        let branch = format!("artificer/{id}");
        let dir = worktrees.join(id);
        std::fs::create_dir_all(worktrees)?;
        git(
            repo,
            &[
                "worktree",
                "add",
                "-b",
                &branch,
                &dir.to_string_lossy(),
                "HEAD",
            ],
        )
        .await?;
        Ok(Self {
            dir,
            branch,
            git: true,
            ledger: Mutex::default(),
        })
    }

    /// A directory without git. It is created when missing; the loop works in it directly.
    pub fn plain(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        Ok(Self {
            dir: dir.to_path_buf(),
            branch: "(no git)".into(),
            git: false,
            ledger: Mutex::default(),
        })
    }

    fn ledger(&self) -> std::sync::MutexGuard<'_, Ledger> {
        self.ledger
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn content(&self, path: &str) -> Result<Option<Vec<u8>>> {
        match std::fs::read(self.dir.join(path)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("reading {path}")),
        }
    }

    fn put(&self, path: &str, content: Option<&[u8]>) -> Result<()> {
        let full = self.dir.join(path);
        match content {
            Some(bytes) => {
                if let Some(parent) = full.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&full, bytes).with_context(|| format!("writing {path}"))
            }
            None => match std::fs::remove_file(&full) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    Err(e).with_context(|| format!("removing {path}"))
                }
                _ => Ok(()),
            },
        }
    }

    /// Remember what `paths` hold now, which is what the next change of them is based on. Fails when a file the run has
    /// written no longer holds what the run left there.
    #[allow(clippy::significant_drop_tightening)] // the ledger is held for the whole of the check, on purpose
    pub fn look(&self, paths: &[String]) -> Result<()> {
        if self.git {
            return Ok(());
        }
        let mut ledger = self.ledger();
        let mut foreign = Vec::new();
        for path in paths {
            if crate::edits::safe_path(path).is_err() {
                continue;
            }
            let now = self.content(path)?;
            if ledger.owned.get(path).is_some_and(|o| o.left != now) {
                foreign.push(path.clone());
            }
            ledger.seen.insert(path.clone(), now);
        }
        if foreign.is_empty() {
            Ok(())
        } else {
            Err(Foreign(foreign).into())
        }
    }

    /// Run `op`, which writes some of `paths`, and record what it did. Nothing is run when one of the files changed since
    /// the run wrote or looked at it.
    #[allow(clippy::significant_drop_tightening)] // the ledger is held for the whole of the check, on purpose
    pub fn change<T>(&self, paths: &[String], op: impl FnOnce() -> T) -> Result<T> {
        if self.git {
            return Ok(op());
        }
        let mut ledger = self.ledger();
        let mut before: BTreeMap<&String, Option<Vec<u8>>> = BTreeMap::new();
        let mut foreign = Vec::new();
        for path in paths {
            // a path that leaves the project is for `op` to refuse; it is not read here
            if crate::edits::safe_path(path).is_err() {
                continue;
            }
            let now = self.content(path)?;
            let expected = ledger
                .owned
                .get(path)
                .map_or_else(|| ledger.seen.get(path), |owned| Some(&owned.left));
            if expected.is_some_and(|e| *e != now) {
                foreign.push(path.clone());
            }
            before.insert(path, now);
        }
        if !foreign.is_empty() {
            return Err(Foreign(foreign).into());
        }
        let result = op();
        for (path, old) in before {
            let now = self.content(path)?;
            ledger.seen.insert(path.clone(), now.clone());
            if let Some(owned) = ledger.owned.get_mut(path) {
                owned.left = now;
            } else if now != old {
                ledger.owned.insert(
                    path.clone(),
                    Owned {
                        before: old,
                        left: now,
                    },
                );
            }
        }
        Ok(result)
    }

    pub fn write(&self, path: &str, text: &str) -> Result<()> {
        self.change(&[path.to_string()], || {
            self.put(path, Some(text.as_bytes()))
        })?
    }

    pub fn remove(&self, path: &str) -> Result<()> {
        self.change(&[path.to_string()], || self.put(path, None))?
    }

    fn sources(&self) -> BTreeMap<String, Vec<u8>> {
        walk_files(&self.dir)
            .into_iter()
            .filter(|p| {
                std::path::Path::new(p)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
                    || p.ends_with("Cargo.toml")
            })
            .filter_map(|p| std::fs::read(self.dir.join(&p)).ok().map(|c| (p, c)))
            .collect()
    }

    pub fn before_tool(&self) -> BeforeTool {
        let before = if self.git {
            BTreeMap::new()
        } else {
            self.sources()
        };
        self.ledger().tool = before.clone();
        BeforeTool(before)
    }

    /// Account for what a tool rewrote since [`Worktree::before_tool`].
    #[allow(clippy::needless_pass_by_value, clippy::significant_drop_tightening)] // taking `before` ends the borrow it stands for; the ledger is needed to the end
    pub fn after_tool(&self, before: BeforeTool, others: Others) -> Result<()> {
        if self.git {
            return Ok(());
        }
        let now = self.sources();
        let mut ledger = self.ledger();
        ledger.tool.clear();
        let mut foreign = Vec::new();
        for (path, old) in &before.0 {
            let new = now.get(path);
            if new == Some(old) {
                continue;
            }
            let (old, new) = (Some(old.clone()), new.cloned());
            if let Some(owned) = ledger.owned.get_mut(path) {
                if owned.left == old {
                    owned.left.clone_from(&new);
                    ledger.seen.insert(path.clone(), new);
                } else {
                    // someone else changed it before the tool ran: their version stays
                    self.put(path, old.as_deref())?;
                    foreign.push(path.clone());
                }
            } else if others == Others::Adopt && ledger.seen.get(path).is_none_or(|s| *s == old) {
                ledger.seen.insert(path.clone(), new.clone());
                ledger.owned.insert(
                    path.clone(),
                    Owned {
                        before: old,
                        left: new,
                    },
                );
            } else {
                self.put(path, old.as_deref())?;
            }
        }
        if foreign.is_empty() {
            Ok(())
        } else {
            Err(Foreign(foreign).into())
        }
    }

    /// Take back what was changed since the last commit (the last step's failed attempt). In a plain directory that is
    /// the files the run wrote; one that has been changed by someone else since stays as it is and is returned.
    pub async fn reset(&self) -> Result<Vec<Kept>> {
        if self.git {
            git(&self.dir, &["reset", "--hard", "-q"]).await?;
            git(&self.dir, &["clean", "-fdq"]).await?;
            return Ok(Vec::new());
        }
        let ledger = std::mem::take(&mut *self.ledger());
        let mut kept = Vec::new();
        for (path, owned) in ledger.owned {
            let now = self.content(&path)?;
            // a tool that was stopped half-way started from what the run had left: what it wrote is the run's
            let by_tool = ledger
                .tool
                .get(&path)
                .is_some_and(|b| owned.left.as_ref() == Some(b));
            if now == owned.left || by_tool {
                self.put(&path, owned.before.as_deref())?;
            } else if now != owned.before {
                kept.push(Kept {
                    path,
                    before: owned.before,
                });
            }
        }
        Ok(kept)
    }

    /// Everything the run changed since the last commit, new files included.
    #[allow(clippy::significant_drop_tightening)] // the ledger is held for the whole of the check, on purpose
    pub async fn diff(&self) -> Result<String> {
        if self.git {
            git(&self.dir, &["add", "-A"]).await?;
            return git(
                &self.dir,
                &[
                    "diff",
                    "--cached",
                    "--no-color",
                    "--",
                    ".",
                    ":(exclude)Cargo.lock",
                ],
            )
            .await;
        }
        let ledger = self.ledger();
        let mut out = String::new();
        for (path, owned) in &ledger.owned {
            let now = self.content(path)?;
            if owned.before != now {
                out.push_str(&simple_diff(
                    path,
                    owned
                        .before
                        .as_deref()
                        .map(String::from_utf8_lossy)
                        .as_deref(),
                    now.as_deref().map(String::from_utf8_lossy).as_deref(),
                ));
            }
        }
        Ok(out)
    }

    pub async fn commit(&self, message: &str) -> Result<()> {
        if self.git {
            git(&self.dir, &["add", "-A"]).await?;
            git(&self.dir, &["commit", "-q", "-m", message]).await?;
        } else {
            *self.ledger() = Ledger::default();
        }
        Ok(())
    }
}

fn is_text_candidate(path: &str) -> bool {
    const SKIP: [&str; 9] = [
        ".lock", ".png", ".jpg", ".jpeg", ".gif", ".ico", ".wasm", ".pdf", ".gguf",
    ];
    !SKIP.iter().any(|s| path.ends_with(s))
}

/// Public items and entry points of a Rust file, one line each (signatures cut at the first `{`): a compact picture of
/// what a module offers without its bodies.
pub fn rust_outline(text: &str) -> Vec<String> {
    const STARTS: [&str; 12] = [
        "pub fn ",
        "pub async fn ",
        "pub struct ",
        "pub enum ",
        "pub trait ",
        "pub type ",
        "pub const ",
        "pub mod ",
        "pub use ",
        "impl",
        "mod ",
        "fn main",
    ];
    text.lines()
        .filter(|l| {
            !l.starts_with(' ')
                || l.trim_start().starts_with("pub fn ")
                || l.trim_start().starts_with("pub async fn ")
        })
        .map(str::trim)
        .filter(|l| STARTS.iter().any(|s| l.starts_with(s)))
        .map(|l| {
            let cut = l.split('{').next().unwrap_or(l).trim_end();
            cut.trim_end_matches(';').trim_end().to_string()
        })
        .collect()
}

/// `path: item; item` for every Rust source, cut at `budget` bytes.
pub fn outline(dir: &Path, files: &[String], budget: usize) -> String {
    outline_of(dir, files, budget, rust_outline).0
}

/// The outline a final review reads: with `where` clauses, derives, fields and variants ([`checks::declarations`]),
/// since a requirement about one of them can be seen nowhere else.
///
/// A project too large for that within `budget` gets
/// the plain [`outline`], which reaches further.
pub fn review_outline(dir: &Path, files: &[String], budget: usize) -> String {
    match outline_of(dir, files, budget, checks::declarations) {
        (out, false) => out,
        (_, true) => outline(dir, files, budget),
    }
}

/// An outline made of what `list` finds in each source, and whether the budget cut it.
fn outline_of(
    dir: &Path,
    files: &[String],
    budget: usize,
    list: fn(&str) -> Vec<String>,
) -> (String, bool) {
    let mut out = String::new();
    for path in files.iter().filter(|p| {
        std::path::Path::new(p)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
            && !p.starts_with("tests/")
    }) {
        let Ok(text) = std::fs::read_to_string(dir.join(path)) else {
            continue;
        };
        let items = list(&text);
        if items.is_empty() {
            continue;
        }
        let block = format!(
            "{path}:\n{}\n",
            items
                .iter()
                .map(|i| format!("  {i}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        if out.len() + block.len() > budget {
            out.push_str("(outline cut: budget reached)\n");
            return (out, true);
        }
        out.push_str(&block);
    }
    (out, false)
}

/// File list with line counts, plus the full text when the repository is small enough to show whole.
pub async fn repo_context(dir: &Path, whole_repo_bytes: usize) -> Result<String> {
    let listing = if git_allowed() && dir.join(".git").exists() {
        git(dir, &["ls-files"]).await?
    } else {
        walk_files(dir).join("\n")
    };
    let mut map = String::new();
    let mut contents = Vec::new();
    let mut total = 0usize;
    for path in listing.lines().filter(|p| is_text_candidate(p)).take(400) {
        let Ok(text) = std::fs::read_to_string(dir.join(path)) else {
            continue;
        };
        let _ = writeln!(map, "{path} ({} lines)", text.lines().count());
        total += text.len();
        contents.push((path.to_string(), text));
    }
    let mut out = format!("Files:\n{map}");
    if total > whole_repo_bytes {
        let sources: Vec<&(String, String)> = contents
            .iter()
            .filter(|(p, _)| {
                p.starts_with("src/")
                    && std::path::Path::new(p)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
            })
            .collect();
        let bytes: usize = sources.iter().map(|(_, text)| text.len()).sum();
        if !sources.is_empty() && bytes <= whole_repo_bytes {
            // tests and other files push it over: the sources alone still fit, and a plan needs to see how they behave
            out.push_str("\nContents of src/ (the rest is too large to show):\n");
            for (path, text) in sources {
                push_file(&mut out, path, text);
            }
        } else {
            let files: Vec<String> = contents.iter().map(|(p, _)| p.clone()).collect();
            let _ = write!(
                out,
                "\nOutline of the Rust sources (the repository is too large to show whole):\n{}",
                outline(dir, &files, 16_000)
            );
        }
    } else {
        out.push_str("\nContents:\n");
        for (path, text) in &contents {
            push_file(&mut out, path, text);
        }
    }
    Ok(out)
}

fn push_file(out: &mut String, path: &str, text: &str) {
    let _ = write!(out, "\n=== {path} ===\n{text}");
    if !text.ends_with('\n') {
        out.push('\n');
    }
}

/// The text of `paths` for the worker, cut at `budget` bytes. Missing files are listed as such (a step may create them).
#[must_use]
pub fn read_files(dir: &Path, paths: &[String], budget: usize) -> String {
    let mut out = String::new();
    for path in paths {
        let block = std::fs::read_to_string(dir.join(path)).map_or_else(
            |_| format!("=== {path} === (new file: create it with an empty SEARCH section)\n"),
            |text| {
                format!(
                    "=== {path} ===\n{text}{}",
                    if text.ends_with('\n') { "" } else { "\n" }
                )
            },
        );
        if out.len() + block.len() > budget {
            let _ = writeln!(out, "=== {path} === (omitted: context budget reached)");
            continue;
        }
        out.push_str(&block);
    }
    out
}

/// Names of the `#[test]` functions in `files`, as `path::name`.
#[must_use]
pub fn test_names(dir: &Path, files: &[String]) -> Vec<String> {
    let mut names = Vec::new();
    for path in files.iter().filter(|p| {
        std::path::Path::new(p)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
    }) {
        let Ok(text) = std::fs::read_to_string(dir.join(path)) else {
            continue;
        };
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if line.trim() == "#[test]"
                && let Some(name) = lines[i + 1..].iter().take(3).find_map(|l| {
                    l.trim()
                        .strip_prefix("fn ")
                        .and_then(|r| r.split('(').next())
                })
            {
                names.push(format!("{path}::{name}"));
            }
        }
    }
    names
}

/// The assertions of the test files under `tests/`, each whole and on one line ([`checks::assertions`]): what the tests
/// actually check.
///
/// At most `budget` bytes of them, in order of file name; a last line says how many did not fit.
#[must_use]
pub fn assertion_lines(dir: &Path, files: &[String], budget: usize) -> Vec<String> {
    let mut out = Vec::new();
    let (mut used, mut left_out) = (0, 0);
    for path in files.iter().filter(|p| {
        p.starts_with("tests/")
            && std::path::Path::new(p)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
    }) {
        let Ok(text) = std::fs::read_to_string(dir.join(path)) else {
            continue;
        };
        for assertion in checks::assertions(&text) {
            if used + assertion.len() > budget {
                left_out += 1;
                continue;
            }
            used += assertion.len();
            out.push(assertion);
        }
    }
    if left_out > 0 {
        out.push(format!("({left_out} more assertions are not shown)"));
    }
    out
}

/// The test files under `tests/` as the final review reads them: whole, comments left out, within `budget` bytes.
///
/// When
/// not all fit, the last in order of name (the newest steps' tests) are shown whole first and the others by their
/// assertions alone; assertions that fit neither way are counted ([`assertion_lines`]).
#[must_use]
pub fn review_tests(dir: &Path, files: &[String], budget: usize) -> String {
    // per file: whole, and by its assertions where that is shorter
    let blocks: Vec<(String, String)> = files
        .iter()
        .filter(|p| {
            p.starts_with("tests/")
                && std::path::Path::new(p)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
        })
        .filter_map(|path| {
            let text = std::fs::read_to_string(dir.join(path)).ok()?;
            let whole = format!(
                "=== {path} ===\n{}\n",
                checks::without_comments(&text).trim_end()
            );
            let short = format!(
                "=== {path} (too long to show whole: its assertions only) ===\n{}\n",
                checks::assertions(&text).join("\n")
            );
            let short = if short.len() < whole.len() {
                short
            } else {
                whole.clone()
            };
            Some((whole, short))
        })
        .collect();
    let mut size: usize = blocks.iter().map(|(_, short)| short.len()).sum();
    let mut whole = vec![false; blocks.len()];
    for (i, (full, short)) in blocks.iter().enumerate().rev() {
        let with = size - short.len() + full.len();
        if with <= budget {
            (size, whole[i]) = (with, true);
        }
    }
    if size > budget {
        return assertion_lines(dir, files, budget).join("\n");
    }
    blocks
        .into_iter()
        .zip(whole)
        .map(|((full, short), whole)| if whole { full } else { short })
        .collect()
}

/// Project files for the planner and reviewers: tracked/visible files, without `target`.
pub async fn project_files(dir: &Path) -> Vec<String> {
    if git_allowed()
        && dir.join(".git").exists()
        && let Ok(listing) = git(dir, &["ls-files"]).await
    {
        return listing.lines().map(str::to_string).collect();
    }
    walk_files(dir)
}
