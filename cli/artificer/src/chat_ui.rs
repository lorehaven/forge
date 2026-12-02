//! The terminal front end of `artificer chat`: a transcript, a status line and an input box. All decisions are in
//! `chat.rs`; this file draws, reads keys and carries out the effects the core asks for.

use crate::assistant::{self, Done, Out};
use crate::chat::{self, Chat, Effect, Line, Role, Submit};
use crate::chat_choice::{Outcome, PickRow, Picker};
use crate::config::Config;
use crate::models;
use crate::run::{self, Approval, Options, Report, Source};
use crate::session::{self, Session};
use crate::skin::Skin;
use crate::term::{Term, ensure_terminal, read_keys};
use forge_tui::{Line as Row, Style, Tone, fill_screen};
use quench_cli::keys::KeyCode;
use quench_core::error::Result;
use quench_serde::Value;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

/// Greedy word wrap to `width` columns (by characters); long words are cut.
#[must_use]
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(8);
    let mut rows = Vec::new();
    for raw in text.split('\n') {
        let mut row = String::new();
        for word in raw.split(' ') {
            let mut word = word.to_string();
            while word.chars().count() > width {
                if !row.is_empty() {
                    rows.push(std::mem::take(&mut row));
                }
                let cut: String = word.chars().take(width).collect();
                rows.push(cut.clone());
                word = word.chars().skip(width).collect();
            }
            if row.is_empty() {
                row = word;
            } else if row.chars().count() + 1 + word.chars().count() <= width {
                row.push(' ');
                row.push_str(&word);
            } else {
                rows.push(std::mem::take(&mut row));
                row = word;
            }
        }
        rows.push(row);
    }
    rows
}

#[derive(Debug)]
pub struct Screen {
    pub lines: Vec<Line>,
    pub input: String,
    pub cursor: usize,
    /// Rows scrolled up from the bottom (0 follows the newest line).
    pub scroll: usize,
    pub status: String,
    pub busy_since: Option<Instant>,
    /// The question being answered with the arrow keys, and those waiting behind it.
    pub picker: Option<Picker>,
    pub queued: Vec<Picker>,
    /// The model servers the header reports on: a name, the port, and whether it answered last time.
    pub models: Vec<(String, u16, bool)>,
    /// The conversation, for the welcome card: its name and whether it was taken up again.
    pub session: String,
    pub resumed: bool,
    /// Tokens of the model's answer that have arrived so far, for the status line.
    pub tokens: u64,
}

/// `row` filled with `fill` up to `width` columns (cut when longer).
fn fill_to(row: Row, width: usize, fill: Style) -> Row {
    row.pad_to(width, fill)
}

/// What an answer to a question adds to the screen without the echo of the answer itself: the question list already shows
/// "question → Yes", so the core's echo of `y` as a message of the person is left out.
#[must_use]
pub fn without_echo(effects: Vec<Effect>) -> Vec<Effect> {
    effects
        .into_iter()
        .filter(|e| !matches!(e, Effect::Say(line) if line.role == Role::You))
        .collect()
}

/// The commands of the chat with a few words each, for the list under the input.
#[must_use]
pub fn suggestions(input: &str) -> Vec<(&'static str, &'static str)> {
    let Some(typed) = input.strip_prefix('/') else {
        return Vec::new();
    };
    if typed.contains(char::is_whitespace) {
        return Vec::new();
    }
    chat::COMMANDS
        .iter()
        .copied()
        .filter(|(name, _)| name.starts_with(typed))
        .collect()
}

impl Screen {
    pub fn push(&mut self, line: Line) {
        self.lines.push(line);
        self.scroll = 0;
    }

    /// The welcome card at the top of the transcript.
    fn welcome(&self, width: usize, skin: &Skin, root: &str) -> Vec<Row> {
        if width < 36 {
            return Vec::new();
        }
        let muted = skin.muted();
        let mut body = vec![
            Row::new()
                .space(1, muted)
                .append(skin.solid("artificer"))
                .push("  a coding assistant for this directory", muted),
            Row::styled(format!(" {root}"), skin.secondary()),
            Row::styled(
                format!(
                    " {} conversation {}",
                    if self.resumed { "resumed" } else { "new" },
                    self.session
                ),
                muted,
            ),
        ];
        let mut tips = Row::new().space(1, muted);
        for (key, label) in [("/", "commands"), ("Tab", "complete"), ("Esc", "stop")] {
            tips = tips.append(skin.hint(key, label)).space(2, muted);
        }
        body.push(tips);
        let mut rows = skin.card(body, width, skin.theme.border);
        rows.push(Row::new());
        rows
    }

    /// The transcript as styled rows, laid out like a document: the agent's words as paragraphs, your messages on a raised
    /// bar, the assistant's steps small and dim, each section of a run under a badge and a rule, finished and failed work
    /// marked with ✓ and ✕, and a blank row wherever the topic changes. `**bold**` and `code` in the agent's text are
    /// rendered, not shown with their marks.
    #[allow(clippy::similar_names)]
    fn rows(&self, width: usize, skin: &Skin, root: &str) -> Vec<Row> {
        let mut rows: Vec<Row> = self.welcome(width, skin, root);
        let theme = skin.theme;
        for (n, line) in self.lines.iter().enumerate() {
            let prev = n.checked_sub(1).map(|i| self.lines[i].role);
            let gap = n > 0
                && match line.role {
                    Role::You | Role::Heading => true,
                    Role::Agent => !matches!(prev, Some(Role::Agent | Role::Heading)),
                    _ => false,
                };
            if gap {
                rows.push(Row::new());
            }
            if line.role == Role::Heading {
                let title: String = line.text.chars().take(width.saturating_sub(10)).collect();
                let used = title.chars().count() + 7;
                rows.push(
                    Row::styled("── ", skin.line())
                        .append(skin.tag(Tone::Brand, &title))
                        .push(
                            format!(" {}", "─".repeat(width.saturating_sub(used))),
                            skin.line(),
                        ),
                );
                continue;
            }
            // (first-row lead, other rows' lead, style of the lead, style of the text)
            let (first, rest, lead, body) = match line.role {
                Role::You => {
                    let bar = skin.on(theme.brand().c500, theme.surface_2);
                    ("▎ ", "▎ ", bar, skin.on(theme.text, theme.surface_2))
                }
                Role::Agent => ("● ", "  ", skin.accent(), skin.text()),
                Role::System => ("· ", "  ", skin.faint(), skin.muted()),
                Role::Ask => {
                    let s = skin.tone(Tone::Warning).bold();
                    ("? ", "  ", s, s)
                }
                Role::Note if line.text.starts_with("· ") => {
                    ("  ▸ ", "    ", skin.faint(), skin.muted())
                }
                Role::Note => ("    ", "    ", skin.faint(), skin.muted()),
                Role::Good => ("  ✓ ", "    ", skin.tone(Tone::Success), skin.text()),
                Role::Bad => ("  ✕ ", "    ", skin.tone(Tone::Error), skin.text()),
                Role::Warn => ("  ! ", "    ", skin.tone(Tone::Warning), skin.text()),
                Role::Heading => unreachable!("handled above"),
            };
            let text = line
                .text
                .strip_prefix("· ")
                .filter(|_| line.role == Role::Note)
                .unwrap_or(&line.text);
            let (mut bold, mut code) = (false, false);
            let room =
                width.saturating_sub(first.chars().count() + usize::from(line.role == Role::You));
            for (i, row) in wrap(text, room).into_iter().enumerate() {
                let mut out = Row::styled(if i == 0 { first } else { rest }, lead);
                if line.role == Role::Agent {
                    out = out.append(inline(&row, body, skin.code(), &mut bold, &mut code));
                } else if line.role == Role::Note && first == "  ▸ " && i == 0 {
                    // a step of the assistant: the tool in a stronger colour than what it was used on
                    let (tool, rest_of) = row.split_once(' ').unwrap_or((&row, ""));
                    out = out
                        .push(tool, skin.secondary())
                        .push(format!(" {rest_of}"), body);
                } else {
                    out = out.push(row, body);
                }
                if line.role == Role::You {
                    out = fill_to(out, width, body);
                }
                rows.push(out);
            }
        }
        rows
    }
}

/// One row as spans, switching style at `**` (bold) and `` ` `` (code); the state carries to the next row of the same
/// message because a marked phrase can wrap.
fn inline(row: &str, base: Style, code_style: Style, bold: &mut bool, code: &mut bool) -> Row {
    let style = |bold: bool, code: bool| {
        let s = if code { code_style } else { base };
        if bold { s.bold() } else { s }
    };
    let mut out = Row::new();
    let mut current = String::new();
    let chars: Vec<char> = row.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let marker = if chars[i] == '*' && chars.get(i + 1) == Some(&'*') {
            Some(2)
        } else if chars[i] == '`' {
            Some(1)
        } else {
            None
        };
        if let Some(len) = marker {
            if !current.is_empty() {
                out = out.push(std::mem::take(&mut current), style(*bold, *code));
            }
            if len == 2 {
                *bold = !*bold;
            } else {
                *code = !*code;
            }
            i += len;
        } else {
            current.push(chars[i]);
            i += 1;
        }
    }
    out.push(current, style(*bold, *code))
}

const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// The directory as the person knows it: the home directory as `~`.
fn tidy(path: &str) -> String {
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && path.starts_with(&home) => {
            format!("~{}", &path[home.len()..])
        }
        _ => path.to_string(),
    }
}

/// The rows of an open question, inside its card.
fn question_rows(picker: &Picker, skin: &Skin, width: usize) -> (Vec<Row>, Tone) {
    let tone = if picker.is_confirmation() {
        Tone::Warning
    } else {
        Tone::Brand
    };
    let mut out = Vec::new();
    for row in picker.rows(width.saturating_sub(4)) {
        out.push(match row {
            PickRow::Head(text) => Row::styled(" ", skin.raised()).append(skin.tag(tone, &text)),
            PickRow::Question(text) => Row::styled(format!("  {text}"), skin.text().bold()),
            PickRow::Option { on: true, text } => Row::styled(
                " ❯ ",
                skin.on(skin.theme.brand().c500, skin.theme.surface_hover),
            )
            .push(text, skin.selected().bold()),
            PickRow::Option { on: false, text } => {
                Row::styled(format!("   {text}"), skin.secondary())
            }
            PickRow::Description(text) => Row::styled(format!("      {text}"), skin.muted()),
            PickRow::Typing(text) => {
                Row::styled(format!("  Your answer: {text}▌"), skin.accent_text())
            }
            PickRow::Hint(keys) => {
                let mut spans = Row::styled(" ", skin.muted());
                for (key, label) in keys {
                    spans = spans.append(skin.hint(key, label)).space(2, skin.muted());
                }
                spans
            }
        });
    }
    (out, tone)
}

/// The list of commands that fit what is typed, as a card `rows` rows high (nothing when it does not fit).
fn commands_card(skin: &Skin, hints: &[(&str, &str)], rows: usize, width: usize) -> Vec<Row> {
    if hints.is_empty() || rows < 3 {
        return Vec::new();
    }
    let theme = skin.theme;
    let page = skin.page();
    let body: Vec<Row> = hints
        .iter()
        .take(rows - 2)
        .enumerate()
        .map(|(i, (name, what))| {
            let base = if i == 0 {
                skin.selected()
            } else {
                skin.raised()
            };
            let bg = base.bg.unwrap_or(theme.surface);
            let row = Row::styled(
                if i == 0 { " ❯ " } else { "   " },
                skin.on(theme.brand().c500, bg),
            )
            .push(
                format!("/{name:<10}"),
                skin.on(theme.brand().c300, bg).bold(),
            )
            .push(*what, skin.on(theme.text_tertiary, bg));
            if i == 0 {
                row.pad_to(width.saturating_sub(4), base)
            } else {
                row
            }
        })
        .collect();
    skin.card(body, width.saturating_sub(2), theme.border)
        .into_iter()
        .map(|r| Row::new().space(1, page).append(r))
        .collect()
}

/// One screenful: `height` rows of `width` columns on the page background, and where the cursor goes.
#[derive(Debug)]
pub struct Frame {
    pub rows: Vec<Row>,
    pub cursor: Option<(u16, u16)>,
}

/// One continuous feed on the page background.
///
/// A header with the directory and the state of the models, the transcript, a status line with the keys that matter
/// now, and under it the input card (or the open question in its place).
#[allow(clippy::too_many_lines)]
#[allow(clippy::similar_names)]
#[must_use]
pub fn frame(screen: &Screen, skin: &Skin, root: &str, width: usize, height: usize) -> Frame {
    let theme = skin.theme;
    let page = skin.page();

    // the question or the input, and the commands that fit what is typed
    let question = screen
        .picker
        .as_ref()
        .map(|p| question_rows(p, skin, width));
    let bottom = question.as_ref().map_or(3, |(rows, _)| {
        (rows.len() + 2).min(height.saturating_sub(5))
    });
    let hints = if screen.picker.is_none() {
        suggestions(&screen.input)
    } else {
        Vec::new()
    };
    let hint_rows = if hints.is_empty() {
        0
    } else {
        (hints.len().min(7) + 2).min(height.saturating_sub(8))
    };
    let transcript_h = height.saturating_sub(1 + hint_rows + 1 + bottom).max(1);

    // header: the name and directory on the left, the model servers on the right
    let mut right = Row::new();
    for (name, _, up) in &screen.models {
        right = right
            .append(skin.badge(if *up { Tone::Success } else { Tone::Error }, name))
            .space(1, page);
    }
    let room = width.saturating_sub(right.width() + 14);
    let dir: String = tidy(root).chars().take(room).collect();
    let mut head = Row::new()
        .space(1, page)
        .append(skin.solid("artificer"))
        .push(format!("  {dir}"), skin.muted());
    let gap = width.saturating_sub(head.width() + right.width());
    head = head.space(gap, page).append(right);

    // the transcript, with a margin of one column
    let rows = screen.rows(width.saturating_sub(2), skin, root);
    let end = rows.len().saturating_sub(screen.scroll);
    let start = end.saturating_sub(transcript_h);
    let mut shown: Vec<Row> = rows[start..end]
        .iter()
        .map(|r| Row::new().space(1, page).append(r.clone()))
        .collect();
    while shown.len() < transcript_h {
        shown.push(Row::new());
    }
    if screen.scroll > 0 && transcript_h > 1 {
        let chip = skin.tag(
            Tone::Gray,
            &format!("↓ {} rows below · PgDn", rows.len() - end),
        );
        let pad = width.saturating_sub(chip.width() + 1);
        shown[transcript_h - 1] = Row::new().space(pad, page).append(chip);
    }

    // commands that fit what is typed
    let hint_card = commands_card(skin, &hints, hint_rows, width);

    // status line: what is happening on the left, the keys that matter now on the right
    let mut left = Row::new().space(1, page);
    let mut keys = Row::new();
    if let Some(t) = screen.busy_since {
        let spin = (t.elapsed().as_millis() / 100) as usize % SPINNER.len();
        left = left
            .push(SPINNER[spin], skin.accent())
            .push(format!(" {}", screen.status), skin.secondary())
            .push(format!("  {}s", t.elapsed().as_secs()), skin.faint());
        if screen.tokens > 0 {
            left = left.push(format!(" · {} tokens", screen.tokens), skin.faint());
        }
        keys = keys.append(skin.hint("Esc", "stop"));
    } else {
        left = left
            .push("●", skin.tone(Tone::Success))
            .push(" ready", skin.muted());
        keys = keys
            .append(skin.hint("Enter", "send"))
            .space(2, page)
            .append(skin.hint("/", "commands"))
            .space(2, page)
            .append(skin.hint("PgUp", "scroll"));
    }
    keys = keys.space(1, page);
    let room = width.saturating_sub(keys.width() + 1);
    if left.width() > room {
        // a long status gives way to the keys
        left = left.truncate(room);
    }
    let gap = width.saturating_sub(left.width() + keys.width());
    let status = left.space(gap, page).append(keys);

    // the open question takes the place of the input
    let (bottom_rows, cursor_row, cursor_col) = if let Some((qrows, tone)) = question {
        let border = skin.theme.soft(tone).text;
        let take = bottom.saturating_sub(2);
        let body: Vec<Row> = qrows.into_iter().take(take).collect();
        let cards = skin.card(body, width.saturating_sub(2), border);
        (cards, None, 0)
    } else {
        let focus = if screen.busy_since.is_some() {
            theme.border_strong
        } else {
            theme.brand().c500
        };
        let inner = width.saturating_sub(4).max(1);
        let room = inner.saturating_sub(3).max(1);
        let before = screen.input.chars().take(screen.cursor).count();
        let skip = before.saturating_sub(room);
        let visible: String = screen.input.chars().skip(skip).take(room).collect();
        let prompt = Row::styled(" › ", skin.on(theme.brand().c500, theme.surface).bold());
        let body = if screen.input.is_empty() {
            let hint = if screen.busy_since.is_some() {
                "working… you can type the next message"
            } else {
                "Ask about the code, say what to change, or describe what to build"
            };
            Row::styled(hint, skin.on(theme.text_disabled, theme.surface))
        } else {
            Row::styled(visible, skin.raised())
        };
        let cards = skin.card(vec![prompt.append(body)], width.saturating_sub(2), focus);
        (cards, Some(1_usize), 3 + before - skip)
    };
    let bottom_rows: Vec<Row> = bottom_rows
        .into_iter()
        .map(|r| Row::new().space(1, page).append(r))
        .collect();

    let mut all: Vec<Row> = vec![head];
    all.extend(shown);
    all.extend(hint_card);
    all.push(status);
    let input_top = all.len();
    all.extend(bottom_rows);
    let cursor = cursor_row.map(|r| {
        (
            u16::try_from(2 + cursor_col).unwrap_or(u16::MAX),
            u16::try_from(input_top + r).unwrap_or(u16::MAX),
        )
    });
    let rows = fill_screen(all, width, height, theme.bg);
    let cursor = cursor.filter(|(_, row)| usize::from(*row) < rows.len());
    Frame { rows, cursor }
}

/// The result of a run as a small report: a ruled heading, the verdict, the numbers, then what is still open.
/// The failed steps of a run, as problems a follow-up run can work on. Entries such as `(time budget)`, `(interrupted)`
/// or `(declined)` say how the run ended, not what is wrong with the product: handed on as a task, one of them became the
/// requirement "complete within the time budget".
fn failed_steps(report: &Report) -> Vec<String> {
    report
        .steps
        .iter()
        .filter(|s| !s.ok && !s.title.starts_with('('))
        .map(|s| {
            format!(
                "{}: {}",
                s.title,
                s.note.chars().take(300).collect::<String>()
            )
        })
        .collect()
}

#[allow(clippy::too_many_lines)]
fn summary(report: &Report) -> (Vec<Line>, String) {
    let line = |role, text: String| Line { role, text };
    let mut lines = vec![line(Role::Heading, "Result".into())];
    let open = report.gaps.len();
    lines.push(match (report.ok, open) {
        (true, 0) if !report.has_to_check() => line(Role::Good, "Done".into()),
        (true, 0) => line(Role::Warn, "Done, check these".into()),
        // the build and tests pass, but the requirements check or a real run of the program found problems
        (true, n) => line(
            Role::Warn,
            format!(
                "Finished, with {n} open issue{}",
                if n == 1 { "" } else { "s" }
            ),
        ),
        (false, _) => line(Role::Bad, "It did not finish".into()),
    });
    lines.push(line(
        Role::Note,
        format!(
            "{} tests pass · {}m{:02}s",
            report.tests_passed,
            report.seconds / 60,
            report.seconds % 60
        ),
    ));
    lines.push(line(
        Role::Note,
        format!(
            "project: {}{}",
            report.worktree.display(),
            if report.readme {
                " (README.md written)"
            } else {
                ""
            }
        ),
    ));
    for step in report.steps.iter().filter(|s| !s.ok) {
        // A failure note often starts with a header line ("None of your edits were applied:"): show the reason after it too.
        let why: String = step
            .note
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .take(2)
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(220)
            .collect();
        if report.ok {
            // a step that failed and was then covered by a new plan is history, not a failure of the run
            lines.push(line(
                Role::Note,
                format!("needed a new plan after: {}", step.title),
            ));
        } else {
            lines.push(line(Role::Bad, format!("{}: {why}", step.title)));
        }
    }
    if open > 0 {
        lines.push(line(Role::Heading, "Open issues".into()));
    }
    for gap in &report.gaps {
        lines.push(line(Role::Warn, gap.replace("\n- ", "\n  - ")));
    }
    if !report.warnings.is_empty() {
        lines.push(line(Role::Heading, "Check these".into()));
    }
    for warning in &report.warnings {
        lines.push(line(Role::Warn, warning.clone()));
    }
    if !report.approved.is_empty() {
        lines.push(line(
            Role::Heading,
            "Test expectations changed (judge approved)".into(),
        ));
    }
    for change in &report.approved {
        lines.push(line(Role::Note, change.clone()));
    }
    if !report.mixed.is_empty() {
        lines.push(line(
            Role::Heading,
            "Tests of features together that fail (check them)".into(),
        ));
    }
    for failed in &report.mixed {
        lines.push(line(Role::Note, failed.clone()));
    }
    if !report.older_crashes.is_empty() {
        lines.push(line(
            Role::Heading,
            "Crashes in code that was not changed".into(),
        ));
    }
    for crash in &report.older_crashes {
        lines.push(line(Role::Note, crash.clone()));
    }
    for skipped in &report.unchecked {
        lines.push(line(Role::Note, format!("not checked: {skipped}")));
    }
    let mut short = format!(
        "{} ({} tests pass; steps: {}){}",
        if report.ok { "finished" } else { "failed" },
        report.tests_passed,
        report
            .steps
            .iter()
            .map(|s| format!("{} {}", if s.ok { "ok" } else { "failed" }, s.title))
            .collect::<Vec<_>>()
            .join(", "),
        if report.warnings.is_empty() {
            String::new()
        } else {
            format!(
                "; to check: {}",
                report
                    .warnings
                    .iter()
                    .take(6)
                    .map(|w| w.chars().take(240).collect::<String>())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        }
    );
    // the chat model is asked about the result afterwards, so it has to know about these too
    if !report.approved.is_empty() {
        let _ = write!(
            short,
            "; test expectations changed with the judge's approval: {}",
            report
                .approved
                .iter()
                .take(6)
                .map(|c| c.chars().take(240).collect::<String>())
                .collect::<Vec<_>>()
                .join("; ")
        );
    }
    if !report.mixed.is_empty() {
        let _ = write!(
            short,
            "; tests of features together that fail (a second look agreed with them): {}",
            report
                .mixed
                .iter()
                .map(|f| f.chars().take(240).collect::<String>())
                .collect::<Vec<_>>()
                .join("; ")
        );
    }
    if !report.older_crashes.is_empty() {
        let _ = write!(
            short,
            "; crashes at the edges in code this run did not change: {}",
            report
                .older_crashes
                .iter()
                .map(|c| c.chars().take(240).collect::<String>())
                .collect::<Vec<_>>()
                .join("; ")
        );
    }
    (lines, short)
}

struct Active {
    handle: JoinHandle<Result<Report>>,
    cancel: Option<oneshot::Sender<()>>,
    dir: PathBuf,
}

/// How the conversation begins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// A new one.
    New,
    /// The newest conversation of the directory, if there is one.
    Continue,
    /// A named one, or (no name) one picked from the list; a new one when there is none.
    Resume(Option<String>),
}

/// The session to use, whether it is an old one taken up again, and what to tell the person about it.
pub fn choose_session(
    root: &std::path::Path,
    start: &Start,
) -> Result<(Session, bool, Option<String>)> {
    let fresh = |why: &str| -> Result<(Session, bool, Option<String>)> {
        Ok((
            Session::create(root)?,
            false,
            (!why.is_empty()).then(|| why.to_string()),
        ))
    };
    match start {
        Start::New => fresh(""),
        Start::Continue => Session::latest(root).map_or_else(
            || fresh("Nothing to continue here; started a new conversation."),
            |s| Ok((s, true, None)),
        ),
        Start::Resume(Some(id)) => match Session::open(root, id) {
            Ok(s) => Ok((s, true, None)),
            Err(e) => fresh(&format!("{e:#}; started a new conversation.")),
        },
        Start::Resume(None) => {
            let all = session::list(root);
            if all.is_empty() {
                return fresh("Nothing to resume here; started a new conversation.");
            }
            println!("Conversations in {}:", root.display());
            for (n, i) in all.iter().take(9).enumerate() {
                println!("  {}  {}  ({} messages)  {}", n + 1, i.id, i.turns, i.first);
            }
            print!("Number to resume (Enter: the newest, n: a new one): ");
            std::io::Write::flush(&mut std::io::stdout())?;
            let mut answer = String::new();
            std::io::stdin().read_line(&mut answer)?;
            let answer = answer.trim();
            if answer == "n" {
                return fresh("");
            }
            let n = answer
                .parse::<usize>()
                .unwrap_or(1)
                .clamp(1, all.len().min(9));
            Ok((Session::open(root, &all[n - 1].id)?, true, None))
        }
    }
}

/// Run the conversation in `root` until the person quits.
#[allow(clippy::too_many_lines)]
pub async fn run_chat(cfg: Config, root: PathBuf, start: Start) -> Result<()> {
    std::fs::create_dir_all(&root)?;
    let (session, resumed, notice) = choose_session(&root, &start)?;
    let session_id = session.id.clone();
    let skin = Skin::detect();
    let mut chat = Chat::new(cfg.clone(), root.clone());
    let mut models = vec![(
        "planner".to_string(),
        chat::port_of(&cfg.models.planner.url),
        false,
    )];
    if chat::port_of(&cfg.models.worker.url) != models[0].1 {
        models.push((
            "worker".to_string(),
            chat::port_of(&cfg.models.worker.url),
            false,
        ));
    }
    let ports: Vec<u16> = models.iter().map(|m| m.1).collect();
    let mut screen = Screen {
        lines: Vec::new(),
        input: String::new(),
        cursor: 0,
        scroll: 0,
        status: String::new(),
        busy_since: None,
        picker: None,
        queued: Vec::new(),
        models,
        session: session_id,
        resumed,
        tokens: 0,
    };
    // whether the model servers answer, for the header (a quick look every few seconds, off the screen's thread)
    let (health_tx, mut health_rx) = mpsc::unbounded_channel::<Vec<bool>>();
    let health = tokio::spawn(async move {
        loop {
            let ports = ports.clone();
            let up = tokio::task::spawn_blocking(move || {
                ports
                    .iter()
                    .map(|p| models::healthy(*p))
                    .collect::<Vec<bool>>()
            })
            .await
            .unwrap_or_default();
            if health_tx.send(up).is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });

    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<Value>();
    let (ap_tx, mut ap_rx) = mpsc::unbounded_channel::<Approval>();
    let (info_tx, mut info_rx) = mpsc::unbounded_channel::<Line>();
    let mut approval_reply: Option<oneshot::Sender<bool>> = None;
    let mut active: Option<Active> = None;
    let mut turn: Option<JoinHandle<Result<Done>>> = None;
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Out>();
    // the answer to a question the assistant asked in the middle of its work
    let mut agent_ask: Option<oneshot::Sender<bool>> = None;

    crate::log::set_quiet(true);
    ensure_terminal()?;
    let mut term = Term::open(skin.level)?;
    let mut keys = read_keys();

    let mut pending: Vec<Effect> = chat.greeting();
    if let Some(text) = notice {
        pending.push(Effect::Say(Line {
            role: Role::System,
            text,
        }));
    }
    pending.extend(chat.attach(session, resumed));
    let mut tick = tokio::time::interval(Duration::from_millis(150));
    let root_label = root.display().to_string();
    let result: Result<()> = async {
        'main: loop {
            // carry out the effects the core asked for
            while !pending.is_empty() {
                let effect = pending.remove(0);
                if matches!(effect, Effect::ModelsUp | Effect::ModelsDown) {
                    let up = matches!(effect, Effect::ModelsUp);
                    let (cfg, run_dir, tx) = (cfg.clone(), chat.run_dir.clone(), info_tx.clone());
                    screen.busy_since = Some(Instant::now());
                    screen.status = "model servers".into();
                    tokio::task::spawn_blocking(move || {
                        let names: Vec<String> = cfg.servers.keys().cloned().collect();
                        let outcome: Vec<String> = if up {
                            names.iter().map(|n| models::start(&run_dir, n, &cfg.servers[n], false).unwrap_or_else(|e| format!("{n}: {e:#}"))).collect()
                        } else {
                            names.iter().rev().map(|n| models::stop(&run_dir, n).unwrap_or_else(|e| format!("{n}: {e:#}"))).collect()
                        };
                        let _ = tx.send(Line { role: Role::Agent, text: outcome.join("\n") });
                    });
                    continue;
                }
                match effect {
                    // a question waiting for yes or no becomes a list to pick from
                    Effect::Say(line) if line.role == Role::Ask => open(&mut screen, Picker::confirmation(&line.text)),
                    Effect::Choose(questions) => open(&mut screen, Picker::new(questions)),
                    Effect::Say(line) => screen.push(line),
                    Effect::Quit => break 'main,
                    Effect::Stop => {
                        if let Some(a) = active.as_mut() {
                            if let Some(c) = a.cancel.take() {
                                let _ = c.send(());
                            }
                            screen.status = "stopping...".into();
                        }
                    }
                    Effect::Approve(yes) => {
                        if let Some(reply) = approval_reply.take() {
                            let _ = reply.send(yes);
                        }
                    }
                    Effect::ModelsUp | Effect::ModelsDown => {
                        // (matched below, once the effect is known)
                        unreachable!("handled by the arms that follow")
                    }
                    Effect::Run { dir, task, scaffold } => {
                        if let Err(e) = chat.prepare(&dir, &scaffold) {
                            screen.push(Line { role: Role::System, text: format!("could not prepare {}: {e:#}", dir.display()) });
                            continue;
                        }
                        chat.running = true;
                        screen.busy_since = Some(Instant::now());
                        screen.status = "working".into();
                        let (cancel_tx, cancel_rx) = oneshot::channel();
                        let (cfg, run_dir, mem, events, approve, d) =
                            (cfg.clone(), chat.run_dir.clone(), chat.memory_dir(), ev_tx.clone(), ap_tx.clone(), dir.clone());
                        let handle = tokio::spawn(async move {
                            Box::pin(run::run(
                                &cfg,
                                Options {
                                    source: Source::Plain(d),
                                    task,
                                    run_dir,
                                    events: Some(events),
                                    memory_dir: Some(mem),
                                    cancel: Some(cancel_rx),
                                    approve: Some(approve),
                                },
                            ))
                            .await
                        });
                        active = Some(Active { handle, cancel: Some(cancel_tx), dir });
                    }
                }
            }
            let (columns, rows) = term.size();
            let shown = frame(&screen, &skin, &root_label, usize::from(columns), usize::from(rows));
            term.draw(&shown.rows, shown.cursor)?;

            tokio::select! {
                Some(key) = keys.recv() => {
                    if let Some(picker) = screen.picker.as_mut() {
                        let confirm = picker.confirm;
                        let from_assistant = picker.from_assistant;
                        let question = picker.questions.first().map(|q| q.question.clone()).unwrap_or_default();
                        match picker.key(key) {
                            Outcome::Open => {}
                            Outcome::Cancelled if confirm => {
                                next_picker(&mut screen);
                                screen.push(Line { role: Role::System, text: format!("{question} → No") });
                                if from_assistant { if let Some(r) = agent_ask.take() { let _ = r.send(false); } }
                                else if chat.has_pending() && let Submit::Done(e) = chat.submit("n") { pending.extend(without_echo(e)) }
                            }
                            Outcome::Cancelled => {
                                next_picker(&mut screen);
                                pending.extend(chat.choices_cancelled());
                            }
                            Outcome::Done(answers) if confirm => {
                                next_picker(&mut screen);
                                let yes = answers.first().is_some_and(|a| a.1 == "Yes");
                                screen.push(Line { role: Role::System, text: format!("{question} → {}", if yes { "Yes" } else { "No" }) });
                                if from_assistant { if let Some(r) = agent_ask.take() { let _ = r.send(yes); } }
                                else if chat.has_pending() && let Submit::Done(e) = chat.submit(if yes { "y" } else { "n" }) { pending.extend(without_echo(e)) }
                            }
                            Outcome::Done(answers) => {
                                next_picker(&mut screen);
                                match chat.choices_done(&answers) {
                                    Submit::Done(e) => pending.extend(e),
                                    Submit::Turn { message } => start_turn(&chat, &mut screen, &mut turn, &out_tx, message),
                                }
                            }
                        }
                        continue;
                    }
                    let ctrl = key.modifiers.ctrl;
                    match key.code {
                        KeyCode::Char('c') if ctrl => {
                            if chat.running { pending.push(Effect::Stop) } else { break 'main }
                        }
                        KeyCode::Char('d') if ctrl => break 'main,
                        KeyCode::Char('l') if ctrl => term.repaint()?,
                        KeyCode::Esc => {
                            if chat.running { pending.push(Effect::Stop) }
                            else if let Some(c) = turn.take() {
                                c.abort();
                                agent_ask = None;
                                if screen.picker.as_ref().is_some_and(|p| p.from_assistant) { next_picker(&mut screen); }
                                screen.busy_since = None;
                                screen.push(Line { role: Role::System, text: "cancelled".into() });
                            }
                            else { screen.input.clear(); screen.cursor = 0 }
                        }
                        KeyCode::Enter => {
                            let line = std::mem::take(&mut screen.input);
                            screen.cursor = 0;
                            if line.trim() == "/clear" { screen.lines.clear(); continue; }
                            if turn.is_some() { screen.push(Line { role: Role::System, text: "still working on the last message (Esc stops it)".into() }); continue; }
                            match chat.submit(&line) {
                                Submit::Done(effects) => pending.extend(effects),
                                Submit::Turn { message } => start_turn(&chat, &mut screen, &mut turn, &out_tx, message),
                            }
                        }
                        KeyCode::Backspace => { if screen.cursor > 0 { let at = byte_index(&screen.input, screen.cursor - 1); screen.input.remove(at); screen.cursor -= 1; } }
                        KeyCode::Delete => { if screen.cursor < screen.input.chars().count() { let at = byte_index(&screen.input, screen.cursor); screen.input.remove(at); } }
                        KeyCode::Left => screen.cursor = screen.cursor.saturating_sub(1),
                        KeyCode::Right => screen.cursor = (screen.cursor + 1).min(screen.input.chars().count()),
                        KeyCode::Home => screen.cursor = 0,
                        KeyCode::End => screen.cursor = screen.input.chars().count(),
                        KeyCode::Tab => {
                            if let Some((name, _)) = suggestions(&screen.input).first() {
                                screen.input = format!("/{name} ");
                                screen.cursor = screen.input.chars().count();
                            }
                        }
                        KeyCode::PageUp => screen.scroll += 8,
                        KeyCode::PageDown => screen.scroll = screen.scroll.saturating_sub(8),
                        KeyCode::Char(c) if !ctrl => { let at = byte_index(&screen.input, screen.cursor); screen.input.insert(at, c); screen.cursor += 1; }
                        _ => {}
                    }
                }
                Some(event) = ev_rx.recv() => {
                    for line in chat::event_lines(&event) { screen.push(line); }
                    if event["kind"] == "stage" { screen.status = format!("{}: {}", event["data"]["stage"].as_str().unwrap_or(""), event["data"]["detail"].as_str().unwrap_or("")); }
                }
                Some(Approval { reasons, reply }) = ap_rx.recv() => {
                    approval_reply = Some(reply);
                    pending.extend(chat.ask_plan(&reasons));
                }
                Some(line) = info_rx.recv() => { screen.busy_since = None; screen.push(line); }
                Some(up) = health_rx.recv() => {
                    for (model, now) in screen.models.iter_mut().zip(up) { model.2 = now; }
                }
                Some(out) = out_rx.recv() => match out {
                    Out::Line(line) => screen.push(line),
                    Out::Ask { question, reply } => {
                        agent_ask = Some(reply);
                        let mut picker = Picker::confirmation(&question);
                        picker.from_assistant = true;
                        open(&mut screen, picker);
                    }
                },
                done = async { match turn.as_mut() { Some(h) => h.await, None => std::future::pending().await } } => {
                    turn = None;
                    agent_ask = None;
                    screen.busy_since = None;
                    match done {
                        Ok(Ok(done)) => pending.extend(chat.turn_done(done)),
                        Ok(Err(e)) => screen.push(Line { role: Role::System, text: format!("I could not reach the planner model: {e:#}. /models up starts the servers.") }),
                        Err(_) => {}
                    }
                }
                finished = async { match active.as_mut() { Some(a) => (&mut a.handle).await, None => std::future::pending().await } } => {
                    let a = active.take().expect("an active run finished");
                    term.repaint()?; // nothing a run printed may linger on the screen
                    screen.busy_since = None;
                    chat.run_ended(a.dir.clone());
                    // a confirmation of the finished run has nothing left to decide
                    if screen.picker.as_ref().is_some_and(|p| p.confirm) { next_picker(&mut screen); }
                    screen.queued.retain(|p| !p.confirm);
                    match finished {
                        Ok(Ok(report)) => {
                            let (lines, short) = summary(&report);
                            for line in lines { screen.push(line); }
                            chat.note_summary(short);
                            let mut issues = report.gaps.clone();
                            if !report.ok {
                                issues.extend(failed_steps(&report));
                            }
                            let out_of_time = report.steps.iter().any(|s| s.title == "(time budget)");
                            pending.extend(chat.run_finished(issues, out_of_time));
                        }
                        Ok(Err(e)) => screen.push(Line { role: Role::System, text: format!("the run failed: {e:#}") }),
                        Err(e) => screen.push(Line { role: Role::System, text: format!("the run crashed: {e}") }),
                    }
                }
                _ = tick.tick() => { screen.tokens = crate::llm::streamed_tokens(); }
            }
        }
        Ok(())
    }
    .await;

    // leave cleanly: an unfinished run is stopped (its step is reverted), then the terminal is restored
    if let Some(mut a) = active.take() {
        if let Some(c) = a.cancel.take() {
            let _ = c.send(());
        }
        let _ = tokio::time::timeout(Duration::from_secs(60), a.handle).await;
    }
    drop(term);
    crate::log::set_quiet(false);
    health.abort();
    chat.discard_empty_session();
    result
}

/// Show a question now, or after the one being answered.
fn open(screen: &mut Screen, picker: Picker) {
    if screen.picker.is_some() {
        screen.queued.push(picker);
    } else {
        screen.picker = Some(picker);
    }
}

/// The open question is answered: the next waiting one, if any, takes its place.
fn next_picker(screen: &mut Screen) {
    screen.picker = if screen.queued.is_empty() {
        None
    } else {
        Some(screen.queued.remove(0))
    };
}

/// Echo the message and hand it to the assistant (the work runs in the background; its steps arrive through `out`).
fn start_turn(
    chat: &Chat,
    screen: &mut Screen,
    turn: &mut Option<JoinHandle<Result<Done>>>,
    out: &mpsc::UnboundedSender<Out>,
    message: String,
) {
    screen.push(Line {
        role: Role::You,
        text: message.clone(),
    });
    match chat.planner() {
        Ok(planner) => {
            screen.busy_since = Some(Instant::now());
            screen.status = "thinking".into();
            let (env, mut convo) = chat.turn_input();
            // the message just submitted is the last of the conversation: the assistant gets it on its own
            let last = convo
                .pop()
                .filter(|m| m.role == "user")
                .map_or(message, |m| m.content);
            let out = out.clone();
            *turn = Some(tokio::spawn(async move {
                assistant::answer(&planner, &env, &convo, &last, &out).await
            }));
        }
        Err(e) => screen.push(Line {
            role: Role::System,
            text: format!("{e:#}"),
        }),
    }
}

#[must_use]
pub fn byte_index(s: &str, char_index: usize) -> usize {
    s.char_indices().nth(char_index).map_or(s.len(), |(i, _)| i)
}
