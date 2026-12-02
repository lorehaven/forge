//! A terminal view of a run: the plan with each step's state, what the pipeline is doing now, and the latest gate output.
//!
//! The view is a pure function of the run's log events (`App::apply`), so it works the same for a live run and for
//! watching a log file.

use crate::chat_ui::wrap;
use crate::skin::Skin;
use crate::term::{Term, ensure_terminal, read_keys};
use forge_tui::{Line as Row, Style, Tone, fill_screen};
use quench_cli::keys::KeyCode;
use quench_core::error::Result;
use quench_serde::Value;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    Pending,
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone)]
pub struct StepView {
    pub title: String,
    pub state: StepState,
    pub attempts: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Gate,
    Worker,
    Tests,
}

#[derive(Debug, Default)]
pub struct App {
    pub task: String,
    pub stage: String,
    pub detail: String,
    pub steps: Vec<StepView>,
    pub gate: String,
    pub worker: String,
    pub tests: String,
    pub log: Vec<String>,
    pub lessons: Vec<String>,
    pub tokens: u64,
    /// Things the finished run asks a person to check.
    pub to_check: usize,
    pub finished: Option<(bool, u64, Vec<String>)>,
    pub started_at: Option<u64>,
    pub last_at: u64,
    pub pane: Option<Pane>,
    pub scroll: u16,
}

fn titles(plan: &Value) -> Vec<String> {
    plan["steps"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| s["title"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

impl App {
    #[must_use]
    pub fn pane(&self) -> Pane {
        self.pane.unwrap_or(Pane::Gate)
    }

    pub fn next_pane(&mut self) {
        self.pane = Some(match self.pane() {
            Pane::Gate => Pane::Worker,
            Pane::Worker => Pane::Tests,
            Pane::Tests => Pane::Gate,
        });
        self.scroll = 0;
    }

    /// Replace the not-yet-run part of the list with a new plan, keeping the steps already finished.
    fn set_plan(&mut self, plan: &Value) {
        self.steps.retain(|s| matches!(s.state, StepState::Done));
        self.steps
            .extend(titles(plan).into_iter().map(|title| StepView {
                title,
                state: StepState::Pending,
                attempts: 0,
            }));
    }

    fn mark(&mut self, title: &str, state: StepState, attempts: u32) {
        if let Some(step) = self
            .steps
            .iter_mut()
            .find(|s| s.title == title && !matches!(s.state, StepState::Done))
        {
            step.state = state;
            if attempts > 0 {
                step.attempts = attempts;
            }
        }
    }

    #[allow(clippy::cast_possible_truncation, clippy::too_many_lines)]
    pub fn apply(&mut self, event: &Value) {
        let data = &event["data"];
        let at = event["at"].as_u64().unwrap_or(0);
        self.started_at.get_or_insert(at);
        self.last_at = at.max(self.last_at);
        let text = |k: &str| data[k].as_str().unwrap_or("").to_string();
        match event["kind"].as_str().unwrap_or("") {
            "start" => self.task = text("task"),
            "plan" | "replan" => {
                self.set_plan(data);
                self.log.push(format!(
                    "{}: {} steps",
                    event["kind"].as_str().unwrap_or(""),
                    titles(data).len()
                ));
            }
            "stage" => {
                self.stage = text("stage");
                self.detail = text("detail");
                self.log.push(format!("[{}] {}", self.stage, self.detail));
            }
            "step-start" => self.mark(&text("title"), StepState::Running, 0),
            "step-done" => self.mark(
                &text("title"),
                StepState::Done,
                data["attempts"].as_u64().unwrap_or(0) as u32,
            ),
            "step-failed" => {
                self.mark(
                    &text("title"),
                    StepState::Failed,
                    data["attempts"].as_u64().unwrap_or(0) as u32,
                );
                self.gate = text("why");
            }
            "tests" => self.tests = text("code"),
            "worker" => {
                self.tokens += data["tokens"].as_u64().unwrap_or(0);
                self.worker = format!(
                    "attempt {} by {}\n\n{}",
                    data["attempt"],
                    data["model"].as_str().unwrap_or("?"),
                    text("reply")
                );
                if let Some(step) = self
                    .steps
                    .iter_mut()
                    .find(|s| matches!(s.state, StepState::Running))
                {
                    step.attempts = data["attempt"].as_u64().unwrap_or(0) as u32;
                }
            }
            "gate" => {
                let ok = data["ok"].as_bool().unwrap_or(false);
                self.gate = if ok {
                    "build and tests passed".to_string()
                } else {
                    format!(
                        "{} failed\n\n{}",
                        data["command"].as_str().unwrap_or("gate"),
                        text("output")
                    )
                };
                self.log
                    .push(format!("gate: {}", if ok { "passed" } else { "failed" }));
            }
            "edit-error" => {
                self.gate = format!(
                    "edits not applied:\n{}",
                    data["errors"]
                        .as_array()
                        .map(|a| a
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("\n"))
                        .unwrap_or_default()
                );
                self.log.push("edits rejected".to_string());
            }
            "checks" => {
                if let Some(p) = data["problems"].as_array().filter(|p| !p.is_empty()) {
                    self.gate = format!(
                        "checks failed:\n{}",
                        p.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("\n")
                    );
                }
            }
            "lesson" => self.lessons.push(text("text")),
            "final-review" => self.log.push(format!(
                "final review: {}",
                if data["complete"].as_bool().unwrap_or(false) {
                    "complete".to_string()
                } else {
                    format!("{} gap(s)", data["gaps"].as_array().map_or(0, Vec::len))
                }
            )),
            "end" => {
                self.to_check = ["warnings", "mixed"]
                    .iter()
                    .map(|kind| data[kind].as_array().map_or(0, Vec::len))
                    .sum();
                self.finished = Some((
                    data["ok"].as_bool().unwrap_or(false),
                    data["tests"].as_u64().unwrap_or(0),
                    data["gaps"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default(),
                ));
                self.stage = "finished".into();
            }
            _ => {}
        }
        if self.log.len() > 200 {
            self.log.drain(..self.log.len() - 200);
        }
    }

    #[must_use]
    pub fn elapsed(&self) -> Duration {
        Duration::from_secs(
            self.last_at
                .saturating_sub(self.started_at.unwrap_or(self.last_at)),
        )
    }
}

/// `rows` laid out side by side, the left `left` columns wide, the right one the rest, row by row (the shorter column is
/// filled with blanks).
fn side_by_side(left: &[Row], right: &[Row], left_width: usize, page: Style) -> Vec<Row> {
    (0..left.len().max(right.len()))
        .map(|n| {
            let l = left
                .get(n)
                .cloned()
                .unwrap_or_default()
                .pad_to(left_width, page);
            l.append(right.get(n).cloned().unwrap_or_default())
        })
        .collect()
}

/// A card of exactly `height` rows: a bold title, then the body, cut or padded.
fn pane(
    skin: &Skin,
    title: &str,
    mut body: Vec<Row>,
    width: usize,
    height: usize,
    focus: bool,
) -> Vec<Row> {
    let edge = if focus {
        skin.theme.brand().c500
    } else {
        skin.theme.border_strong
    };
    let inner = height.saturating_sub(3).max(1);
    body.truncate(inner);
    while body.len() < inner {
        body.push(Row::new());
    }
    let mut rows = vec![Row::styled(
        format!(" {title}"),
        skin.secondary().bold().bg(skin.theme.surface),
    )];
    rows.extend(body);
    skin.card(rows, width, edge)
}

/// The last `height` rows of `text` wrapped to `width`, `scroll` rows up from the end.
fn tail_rows(text: &str, width: usize, height: usize, scroll: u16) -> Vec<String> {
    let rows: Vec<String> = text.lines().flat_map(|l| wrap(l, width.max(8))).collect();
    let end = rows.len().saturating_sub(scroll as usize);
    let start = end.saturating_sub(height.max(1));
    rows[start..end].to_vec()
}

/// One screenful of the dashboard: `height` rows of `width` columns on the page background.
#[allow(clippy::too_many_lines)]
#[must_use]
pub fn frame(app: &App, skin: &Skin, width: usize, height: usize) -> Vec<Row> {
    let theme = skin.theme;
    let page = skin.page();
    let raised = skin.raised();
    let (status, tone) = match &app.finished {
        Some((true, tests, gaps)) => (
            format!(
                "Done · {tests} tests pass{}{}",
                if gaps.is_empty() {
                    String::new()
                } else {
                    format!(" · {} open gap(s)", gaps.len())
                },
                if app.to_check == 0 {
                    String::new()
                } else {
                    format!(" · {} thing(s) to check", app.to_check)
                }
            ),
            if gaps_or_checks(app) {
                Tone::Warning
            } else {
                Tone::Success
            },
        ),
        Some((false, _, _)) => ("Failed".to_string(), Tone::Error),
        None => (format!("{} · {}", app.stage, app.detail), Tone::Brand),
    };
    let secs = app.elapsed().as_secs();
    let header = skin.card(
        vec![
            Row::styled(" ", raised)
                .append(skin.solid("artificer"))
                .push(
                    format!(" {}", app.task.chars().take(90).collect::<String>()),
                    skin.on(theme.text_secondary, theme.surface),
                ),
            Row::styled(" ", raised)
                .append(skin.badge(tone, &status))
                .push(
                    format!(
                        "   {:02}:{:02}   {} tokens generated",
                        secs / 60,
                        secs % 60,
                        app.tokens
                    ),
                    skin.on(theme.text_tertiary, theme.surface),
                ),
        ],
        width,
        theme.border_strong,
    );
    let log_h = 7.min(height.saturating_sub(10)).max(3);
    let body_h = height.saturating_sub(header.len() + log_h + 1).max(4);
    let left_w = width * 36 / 100;
    let right_w = width - left_w;

    let steps: Vec<Row> = app
        .steps
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let (mark, mark_style, text_style) = match s.state {
                StepState::Pending => (
                    "·",
                    skin.on(theme.text_disabled, theme.surface),
                    skin.on(theme.text_tertiary, theme.surface),
                ),
                StepState::Running => (
                    "▶",
                    skin.on(theme.soft(Tone::Warning).text, theme.surface),
                    skin.raised().bold(),
                ),
                StepState::Done => (
                    "✓",
                    skin.on(theme.soft(Tone::Success).text, theme.surface),
                    raised,
                ),
                StepState::Failed => (
                    "✕",
                    skin.on(theme.soft(Tone::Error).text, theme.surface),
                    raised,
                ),
            };
            let attempts = if s.attempts > 0 {
                format!("  ({} att.)", s.attempts)
            } else {
                String::new()
            };
            Row::styled(format!(" {mark} "), mark_style)
                .push(format!("{}. {}", i + 1, s.title), text_style)
                .push(attempts, skin.on(theme.text_disabled, theme.surface))
        })
        .collect();
    let (title, body) = match app.pane() {
        Pane::Gate => ("Gate and checks", &app.gate),
        Pane::Worker => ("Last worker reply", &app.worker),
        Pane::Tests => ("The planner's tests for this step", &app.tests),
    };
    let detail: Vec<Row> = tail_rows(
        body,
        right_w.saturating_sub(4),
        body_h.saturating_sub(3),
        app.scroll,
    )
    .into_iter()
    .map(|t| {
        Row::styled(
            format!(" {t}"),
            skin.on(theme.text_secondary, theme.surface),
        )
    })
    .collect();
    let mut rows = header;
    rows.extend(side_by_side(
        &pane(skin, "Steps", steps, left_w, body_h, false),
        &pane(skin, title, detail, right_w, body_h, true),
        left_w,
        page,
    ));
    let mut log: Vec<String> = app.log.iter().rev().take(5).rev().cloned().collect();
    if let Some(lesson) = app.lessons.last() {
        log.push(format!("lesson learned: {lesson}"));
    }
    let log_rows: Vec<Row> = log
        .iter()
        .map(|l| Row::styled(format!(" {l}"), skin.on(theme.text_tertiary, theme.surface)))
        .collect();
    rows.extend(pane(skin, "Log", log_rows, width, log_h, false));
    let mut keys = Row::styled(" ", page);
    for (key, label) in [("q", "quit"), ("Tab", "next pane"), ("↑/↓", "scroll")] {
        keys = keys.append(skin.hint(key, label)).space(2, page);
    }
    rows.push(keys);
    fill_screen(rows, width, height, theme.bg)
}

/// A finished run that still has gaps or things to check is shown as a warning, not as plain success.
const fn gaps_or_checks(app: &App) -> bool {
    app.to_check > 0 || matches!(&app.finished, Some((true, _, gaps)) if !gaps.is_empty())
}

// ---- running it -------------------------------------------------------------------------------------------------

use std::path::PathBuf;
use tokio::sync::mpsc;

/// Show a run live: `events` is the channel the pipeline logs to, `done` resolves when the run task ends.
pub async fn show(
    mut events: mpsc::UnboundedReceiver<Value>,
    mut done: tokio::task::JoinHandle<()>,
    cancel: tokio::sync::oneshot::Sender<()>,
) -> Result<()> {
    ensure_terminal()?;
    crate::log::set_quiet(true);
    let skin = Skin::detect();
    let result = match Term::open(skin.level) {
        Ok(mut term) => event_loop(&mut term, &skin, &mut events, Some(&mut done)).await,
        Err(e) => Err(e),
    };
    crate::log::set_quiet(false);
    match result {
        // Quit while the run is still going: ask it to stop the way Ctrl-C does (revert the step, write the report).
        Ok(false) => {
            let _ = cancel.send(());
            if tokio::time::timeout(Duration::from_secs(60), &mut done)
                .await
                .is_err()
            {
                done.abort();
            }
            Ok(())
        }
        Ok(true) => Ok(()),
        Err(e) => {
            done.abort();
            Err(e)
        }
    }
}

/// Follow a log file (one that is still being written, or a finished one).
pub async fn watch(path: PathBuf) -> Result<()> {
    let (tx, rx) = mpsc::unbounded_channel();
    let reader = tokio::spawn(async move {
        let mut seen = 0usize;
        loop {
            if let Ok(text) = tokio::fs::read_to_string(&path).await {
                let lines: Vec<&str> = text.lines().collect();
                for line in lines.iter().skip(seen) {
                    if let Ok(v) = quench_serde::json::from_str::<Value>(line)
                        && tx.send(v).is_err()
                    {
                        return;
                    }
                }
                seen = lines.len();
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
    });
    let (cancel, _never) = tokio::sync::oneshot::channel();
    let result = show(rx, tokio::spawn(async {}), cancel).await;
    reader.abort();
    result
}

async fn event_loop(
    term: &mut Term,
    skin: &Skin,
    events: &mut mpsc::UnboundedReceiver<Value>,
    mut done: Option<&mut tokio::task::JoinHandle<()>>,
) -> Result<bool> {
    let mut app = App::default();
    let mut keys = read_keys();
    let mut tick = tokio::time::interval(Duration::from_millis(150));
    let mut run_over = false;
    loop {
        let (columns, rows) = term.size();
        term.draw(
            &frame(&app, skin, usize::from(columns), usize::from(rows)),
            None,
        )?;
        tokio::select! {
            Some(v) = events.recv() => app.apply(&v),
            Some(key) = keys.recv() => match key.code {
                KeyCode::Char('q') | KeyCode::Esc => return Ok(run_over),
                KeyCode::Tab => app.next_pane(),
                KeyCode::Up => app.scroll = app.scroll.saturating_add(3),
                KeyCode::Down => app.scroll = app.scroll.saturating_sub(3),
                _ => {}
            },
            () = async { if let Some(d) = done.as_deref_mut() { let _ = d.await; } }, if !run_over && done.is_some() => run_over = true,
            _ = tick.tick() => {}
        }
        // Drain what is already queued so the screen shows the final state before the run task is reaped.
        while let Ok(v) = events.try_recv() {
            app.apply(&v);
        }
    }
}
