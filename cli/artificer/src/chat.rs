//! `artificer chat`: a conversation with the agent.
//!
//! The core here is headless (no terminal): it decides what a message
//! means, what needs a yes first, and what to do next, and returns *effects* for the front end (`chat_ui.rs`) to carry out.
//!
//! Rules of the session:
//! * files inside the working directory may be created and edited without asking (that is the job);
//! * anything breaking, destructive or potentially harmful is asked first: running the code the models write (once per
//!   session), plans that touch `Cargo.toml`, build scripts or files outside `src/` and `tests/`, plans that look like a
//!   breaking change to existing code (`risk.rs`), starting or stopping model servers, deleting a memory entry;
//! * git is never used: the session switches it off for the whole process (`repo::forbid_git`) and works in plain directories;
//! * nothing outside the working directory is touched.

use crate::config::Config;
use crate::llm::{Client, Message};
use crate::session::{self, Places, Scope, Session};
use crate::{assistant, memory, models, project, repo};
use quench_core::error::Result;
use quench_serde::Deserialize;
use quench_serde::Value;
use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    You,
    Agent,
    System,
    /// A question that waits for yes or no.
    Ask,
    /// A section title of a run's progress ("Plan", "Step 1/2 · ...").
    Heading,
    /// Detail under a heading: attempts, notes, lessons.
    Note,
    /// A finished piece of work.
    Good,
    /// A failure.
    Bad,
    /// Finished, but with something left open.
    Warn,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub role: Role,
    pub text: String,
}

fn say(role: Role, text: impl Into<String>) -> Effect {
    Effect::Say(Line {
        role,
        text: text.into(),
    })
}

/// One option of a question the agent asks.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Choice {
    pub label: String,
    #[serde(default)]
    pub description: String,
}

/// A question with options to pick from (the front end adds a free-text "other" itself).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Question {
    #[serde(default)]
    pub header: String,
    pub question: String,
    #[serde(default)]
    pub options: Vec<Choice>,
    #[serde(default)]
    pub multi: bool,
}

/// Keep what a front end can show: at most 3 questions with 2 to 4 options each.
fn usable_questions(raw: &[Question]) -> Vec<Question> {
    raw.iter()
        .filter(|q| !q.question.trim().is_empty())
        .filter_map(|q| {
            let options: Vec<Choice> = q
                .options
                .iter()
                .filter(|o| !o.label.trim().is_empty())
                .take(4)
                .cloned()
                .collect();
            (options.len() >= 2).then(|| Question {
                header: q.header.trim().chars().take(14).collect(),
                question: q.question.trim().to_string(),
                options,
                multi: q.multi,
            })
        })
        .take(3)
        .collect()
}

/// What the front end should do.
#[derive(Debug)]
pub enum Effect {
    Say(Line),
    /// Ask these questions one after the other; the answers come back through [`Chat::choices_done`].
    Choose(Vec<Question>),
    /// Start the pipeline in `dir` (created with `scaffold` first when it is a new project).
    Run {
        dir: PathBuf,
        task: String,
        scaffold: Option<String>,
    },
    /// Stop the current run the way Ctrl-C does.
    Stop,
    /// Answer the pipeline's pending approval question.
    Approve(bool),
    ModelsUp,
    ModelsDown,
    Quit,
}

/// What a message turned out to want (the planner's classification).
#[derive(Debug, Clone, Deserialize)]
pub struct Intent {
    pub intent: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub task: String,
    #[serde(default)]
    pub reply: String,
    /// For `clarify`: the questions, with options to pick from.
    #[serde(default)]
    pub questions: Vec<Question>,
}

/// A question waiting for the person's answer.
#[derive(Debug)]
pub enum Pending {
    /// Before the first run of code the models wrote.
    FirstRun {
        dir: PathBuf,
        task: String,
        scaffold: Option<String>,
    },
    /// The pipeline's own question about a risky plan (answered through `Effect::Approve`).
    Plan,
    ModelsUp,
    ModelsDown,
    Forget(usize),
    ForgetNote(Scope, usize),
    /// After a run that left open issues: fix them in a follow-up run.
    FixIssues {
        dir: PathBuf,
        task: String,
    },
}

/// What `submit` found in a line of input.
#[derive(Debug)]
pub enum Submit {
    /// Fully handled here.
    Done(Vec<Effect>),
    /// A message for the assistant: call [`Chat::turn_input`], let `assistant::answer` work on it, and hand the result to
    /// [`Chat::turn_done`].
    Turn { message: String },
}

#[derive(Debug)]
pub struct Chat {
    pub cfg: Config,
    pub root: PathBuf,
    pub run_dir: PathBuf,
    pub project: Option<PathBuf>,
    /// The conversation as the assistant sees it: what the person said and what it answered.
    pub convo: Vec<Message>,
    pub session: Option<Session>,
    pub places: Places,
    pub pending: Option<Pending>,
    /// The person already agreed to run model-written code in this session.
    pub code_ok: bool,
    pub running: bool,
    last_summary: String,
    /// The last requested task and what its run left open, so "fix those" has something to work from.
    last_task: String,
    open_issues: Vec<String>,
}

fn yes(answer: &str) -> bool {
    matches!(
        answer.trim().to_lowercase().as_str(),
        "y" | "yes" | "ok" | "okay" | "go" | "sure" | "do it" | "proceed" | "tak"
    )
}

/// The slash commands and what each does in a few words: the list shown under the input as you type `/`.
pub const COMMANDS: [(&str, &str); 13] = [
    ("help", "list the commands"),
    ("new", "start a new conversation here"),
    ("sessions", "earlier conversations in this directory"),
    ("memory", "show your notes"),
    ("remember", "add a note: [global] <text>"),
    ("forget", "remove a note: p1 or g1"),
    ("lessons", "what earlier runs taught me"),
    ("project", "work on a Cargo project: <dir>"),
    ("status", "directory, run and model servers"),
    ("models", "show the servers, or: up, down"),
    ("stop", "stop the current run"),
    ("clear", "clear the screen"),
    ("quit", "leave"),
];

/// A safe directory name from what the planner proposed.
#[must_use]
pub fn slug(name: &str) -> String {
    let mut s: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    let s = s.trim_matches('-').to_string();
    if s.is_empty() {
        "project".to_string()
    } else {
        s.chars().take(40).collect()
    }
}

/// `dir` resolved against `root`, only if it stays inside it.
#[must_use]
pub fn inside(root: &Path, dir: &str) -> Option<PathBuf> {
    let p = Path::new(dir);
    if p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir)) {
        return None;
    }
    Some(root.join(p))
}

impl Chat {
    /// Start a session in `root`. Git is switched off for the whole process.
    #[must_use]
    pub fn new(mut cfg: Config, root: PathBuf) -> Self {
        repo::forbid_git();
        // A person is waiting: a run that goes on for half an hour has to say so instead of looping on.
        if cfg.limits.max_run_secs == 0 {
            cfg.limits.max_run_secs = 1800;
        }
        let run_dir = root.join(".artificer");
        let places = Places::new(&root);
        // a chat opened in a Cargo project is about that project: `build` without a name changes it
        let project = root.join("Cargo.toml").exists().then(|| root.clone());
        Self {
            cfg,
            root,
            run_dir,
            project,
            convo: Vec::new(),
            session: None,
            places,
            pending: None,
            code_ok: false,
            running: false,
            last_summary: String::new(),
            last_task: String::new(),
            open_issues: Vec::new(),
        }
    }

    pub fn planner(&self) -> Result<Client> {
        Client::new(self.cfg.models.planner.clone())
    }

    #[must_use]
    pub fn memory_dir(&self) -> PathBuf {
        self.run_dir.join("memory")
    }

    #[must_use]
    pub fn greeting(&self) -> Vec<Effect> {
        let notes =
            self.places.notes(Scope::Global).len() + self.places.notes(Scope::Project).len();
        vec![
            say(
                Role::Agent,
                format!(
                    "Working in {}. Ask me about the code here, tell me what to change or run, or describe a program to build.{}",
                    self.root.display(),
                    if notes > 0 {
                        format!(" {notes} note{} loaded.", if notes == 1 { "" } else { "s" })
                    } else {
                        String::new()
                    }
                ),
            ),
            say(
                Role::System,
                "I read and change files in this directory without asking. I ask before running commands (harmless ones like `cargo test` excepted), before the first run of generated code, and before starting or stopping servers. I never use git. /help lists commands.",
            ),
        ]
    }

    pub fn note_summary(&mut self, summary: String) {
        self.record("note", &summary);
        self.last_summary = summary;
    }

    /// The run finished (or was stopped).
    pub fn run_ended(&mut self, project: PathBuf) {
        self.running = false;
        self.pending = None;
        self.project = Some(project);
    }

    /// Remember what a finished run left open and offer to fix it. `out_of_time`: the run stopped at its time limit
    /// with work left, which is offered as finishing the task rather than as a problem to fix.
    pub fn run_finished(&mut self, issues: Vec<String>, out_of_time: bool) -> Vec<Effect> {
        self.open_issues = issues;
        let Some(dir) = self.project.clone() else {
            return Vec::new();
        };
        if self.open_issues.is_empty() && !out_of_time {
            return Vec::new();
        }
        let n = self.open_issues.len();
        let list = self
            .open_issues
            .iter()
            .map(|i| format!("- {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        // The original task stays the specification (it also names a real command to compare with, if any).
        let (mut task, question) = if out_of_time {
            (
                format!(
                    "{}\n\nThe project in this directory already implements part of this task: an earlier run was stopped before it was done. Build what is missing and keep everything that works.",
                    self.last_task
                ),
                "The run stopped at its time limit. Finish it now? [y/N]".to_string(),
            )
        } else {
            (
                format!(
                    "{}\n\nThe project in this directory already implements this task except for the problems below, found by the review of the last run. Fix exactly these and keep everything that works.",
                    self.last_task
                ),
                format!(
                    "Fix the {n} open issue{} now? [y/N]",
                    if n == 1 { "" } else { "s" }
                ),
            )
        };
        if n > 0 {
            if out_of_time {
                task.push_str("\nProblems already known:");
            }
            let _ = write!(task, "\n{list}");
        }
        self.pending = Some(Pending::FixIssues { dir, task });
        vec![say(Role::Ask, question)]
    }

    pub fn ask_plan(&mut self, reasons: &[String]) -> Vec<Effect> {
        self.pending = Some(Pending::Plan);
        let list = reasons
            .iter()
            .map(|r| format!("  - {r}"))
            .collect::<Vec<_>>()
            .join("\n");
        vec![say(
            Role::Ask,
            format!("Before I continue: this plan\n{list}\nAllow it? [y/N]"),
        )]
    }

    #[must_use]
    pub fn context(&self) -> String {
        let mut out = String::new();
        match &self.project {
            Some(dir) => {
                let _ = writeln!(out, "Current project: {}", dir.display());
                let files: Vec<String> = repo::walk_files(dir);
                let _ = writeln!(out, "Files: {}", files.join(", "));
                let _ = write!(out, "Code outline:\n{}\n", repo::outline(dir, &files, 3500));
            }
            None => out.push_str("There is no current project yet.\n"),
        }
        if !self.last_summary.is_empty() {
            let _ = writeln!(out, "Last run: {}", self.last_summary);
        }
        if !self.open_issues.is_empty() {
            let _ = write!(
                out,
                "Task of the last run: {}\nOpen issues it left:\n{}\n",
                self.last_task.chars().take(900).collect::<String>(),
                self.open_issues
                    .iter()
                    .take(6)
                    .map(|i| format!("- {}", i.chars().take(300).collect::<String>()))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
        }
        out
    }

    /// The person answered the questions of an `Effect::Choose`: the answers go back through the router as a message, so the
    /// request is built (or asked about further) with them.
    pub fn choices_done(&mut self, answers: &[(String, String)]) -> Submit {
        let message = format!(
            "Answers to your questions:\n{}",
            answers
                .iter()
                .map(|(q, a)| format!("- {q} {a}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        self.remember(Role::You, &message);
        Submit::Turn { message }
    }

    /// The person dismissed the questions.
    pub fn choices_cancelled(&mut self) -> Vec<Effect> {
        self.remember(Role::You, "(did not answer the questions)");
        vec![say(
            Role::Agent,
            "Okay. Tell me what you want instead, or rephrase the request.",
        )]
    }

    /// A yes/no question is waiting for its answer.
    #[must_use]
    pub const fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Keep a line of the conversation, in memory and in the session file.
    fn remember(&mut self, role: Role, text: &str) {
        let name = if role == Role::You {
            "user"
        } else {
            "assistant"
        };
        self.convo.push(if role == Role::You {
            Message::user(text)
        } else {
            Message::assistant(text)
        });
        self.record(name, text);
    }

    fn record(&self, role: &str, text: &str) {
        if let Some(session) = &self.session {
            session.append(role, text);
        }
    }

    /// Use `session` for this conversation. With `resume`, what it holds is taken up again: the conversation goes back to
    /// the assistant, and the last of it is shown.
    pub fn attach(&mut self, session: Session, resume: bool) -> Vec<Effect> {
        let mut effects = Vec::new();
        if resume {
            let items = session.items();
            let turns = items.iter().filter(|i| i.role == "user").count();
            for item in &items {
                match item.role.as_str() {
                    "user" => self.convo.push(Message::user(&item.text)),
                    "assistant" => self.convo.push(Message::assistant(&item.text)),
                    "note" => self.last_summary.clone_from(&item.text),
                    _ => {}
                }
            }
            effects.push(say(
                Role::System,
                format!(
                    "Resumed session {} ({turns} message{} of yours).",
                    session.id,
                    if turns == 1 { "" } else { "s" }
                ),
            ));
            let shown: Vec<&session::Item> = items
                .iter()
                .filter(|i| i.role == "user" || i.role == "assistant")
                .collect();
            for item in shown.iter().skip(shown.len().saturating_sub(6)) {
                let role = if item.role == "user" {
                    Role::You
                } else {
                    Role::Agent
                };
                effects.push(say(role, item.text.clone()));
            }
        }
        self.session = Some(session);
        effects
    }

    /// What the assistant works with for the next message: its surroundings, and the conversation so far (the message
    /// just submitted is the last of it).
    #[must_use]
    pub fn turn_input(&self) -> (assistant::Env, Vec<Message>) {
        let env = assistant::Env {
            root: self.root.clone(),
            gate: self.cfg.gate.clone(),
            places: self.places.clone(),
            project: self.project.clone(),
            busy: self.running,
            context: self.context(),
            limits: self.cfg.assistant_limits(),
        };
        // the last part of the conversation, in turns that alternate, starting with the person
        let mut convo: Vec<Message> = Vec::new();
        for m in self.convo.iter().rev().take(30).rev() {
            match convo.last_mut() {
                Some(last) if last.role == m.role => {
                    last.content.push_str("\n\n");
                    last.content.push_str(&m.content);
                }
                _ => convo.push(m.clone()),
            }
        }
        while convo.first().is_some_and(|m| m.role != "user") {
            convo.remove(0);
        }
        (env, convo)
    }

    /// The assistant finished a message.
    pub fn turn_done(&mut self, done: assistant::Done) -> Vec<Effect> {
        for step in &done.steps {
            self.record("step", step);
        }
        match done.outcome {
            assistant::Outcome::Reply(text) => {
                let text = if text.trim().is_empty() {
                    "(no answer)".to_string()
                } else {
                    text
                };
                self.remember(Role::Agent, &text);
                vec![say(Role::Agent, text)]
            }
            assistant::Outcome::Build { name, kind, task } => {
                let existing = self.project.is_some() && name.trim().is_empty();
                self.intent(Intent {
                    intent: if existing { "change" } else { "new_project" }.to_string(),
                    name: if name.trim().is_empty() {
                        "project".to_string()
                    } else {
                        name
                    },
                    kind,
                    task,
                    reply: String::new(),
                    questions: Vec::new(),
                })
            }
        }
    }

    /// On leaving: a conversation in which nothing was said leaves no file.
    pub fn discard_empty_session(&self) {
        if let Some(session) = &self.session {
            session.discard_if_empty();
        }
    }

    /// Start a new conversation in the same directory.
    pub fn new_session(&mut self) -> Result<Vec<Effect>> {
        self.discard_empty_session();
        let session = Session::create(&self.root)?;
        let id = session.id.clone();
        self.session = Some(session);
        self.convo.clear();
        self.last_summary.clear();
        self.last_task.clear();
        self.open_issues.clear();
        Ok(vec![say(
            Role::System,
            format!("New conversation {id}. The earlier one stays in .artificer/sessions."),
        )])
    }

    /// One line typed by the person.
    pub fn submit(&mut self, line: &str) -> Submit {
        let line = line.trim();
        if line.is_empty() {
            return Submit::Done(Vec::new());
        }
        let echo = say(Role::You, line);
        // A question is waiting: this line is its answer, whatever it says.
        if let Some(pending) = self.pending.take() {
            let mut effects = vec![echo];
            effects.extend(self.answer(pending, yes(line)));
            return Submit::Done(effects);
        }
        if let Some(command) = line.strip_prefix('/') {
            let mut effects = vec![echo];
            effects.extend(self.command(command));
            return Submit::Done(effects);
        }
        if self.running {
            return Submit::Done(vec![
                echo,
                say(
                    Role::System,
                    "A run is in progress. Wait for it to finish, or press Esc / type /stop to stop it.",
                ),
            ]);
        }
        self.remember(Role::You, line);
        // the echo is shown by the front end before the (slow) work starts
        Submit::Turn {
            message: line.to_string(),
        }
    }

    fn answer(&mut self, pending: Pending, yes: bool) -> Vec<Effect> {
        match (pending, yes) {
            (Pending::Plan, answer) => {
                let mut e = vec![Effect::Approve(answer)];
                if !answer {
                    e.push(say(Role::Agent, "Understood, I won't run that plan."));
                }
                self.pending = None;
                e
            }
            (
                Pending::FirstRun {
                    dir,
                    task,
                    scaffold,
                },
                true,
            ) => {
                self.code_ok = true;
                vec![
                    say(Role::Agent, "Starting."),
                    Effect::Run {
                        dir,
                        task,
                        scaffold,
                    },
                ]
            }
            (Pending::FirstRun { .. }, false) => {
                vec![say(Role::Agent, "Okay, nothing was run or changed.")]
            }
            (Pending::FixIssues { dir, task }, true) => {
                self.code_ok = true;
                vec![
                    say(Role::Agent, "Continuing in the same project."),
                    Effect::Run {
                        dir,
                        task,
                        scaffold: None,
                    },
                ]
            }
            (Pending::ModelsUp, true) => vec![
                say(Role::Agent, "Starting the model servers..."),
                Effect::ModelsUp,
            ],
            (Pending::ModelsDown, true) => vec![
                say(Role::Agent, "Stopping the model servers..."),
                Effect::ModelsDown,
            ],
            (Pending::Forget(n), true) => {
                let store = memory::Store::open(&self.memory_dir(), "_global");
                match store.remove(n) {
                    Ok(Some(e)) => vec![say(Role::Agent, format!("Forgot: {}", e.text))],
                    _ => vec![say(Role::Agent, format!("There is no entry {n}."))],
                }
            }
            (Pending::ForgetNote(scope, n), true) => match self.places.remove(scope, n) {
                Ok(Some(text)) => vec![say(Role::Agent, format!("Forgot: {text}"))],
                _ => vec![say(
                    Role::Agent,
                    format!("There is no {} note {n}.", scope.word()),
                )],
            },
            (_, false) => vec![say(Role::Agent, "Okay, I left it.")],
        }
    }

    #[allow(clippy::too_many_lines)]
    pub fn command(&mut self, command: &str) -> Vec<Effect> {
        let mut parts = command.split_whitespace();
        let name = parts.next().unwrap_or("");
        let rest: Vec<&str> = parts.collect();
        match name {
            "help" | "?" => vec![say(
                Role::System,
                "/status  what I am working on and which models answer\n/new  start a new conversation here\n/sessions  the conversations held in this directory\n/memory  your notes; /remember [global] <text> adds one, /forget p1|g1 removes one\n/lessons  what runs taught me [forget N]\n/project <dir>  work on an existing Cargo project in this directory\n/stop  stop the current run (Esc does too)\n/models [up|down]  show the model servers, or start/stop them (asks first)\n/clear  clear the screen\n/quit  leave\nAnything else is a message to me: ask about the code, have me change something, run something, or describe a program to build.",
            )],
            "quit" | "exit" | "q" => vec![Effect::Quit],
            "stop" => {
                if self.running {
                    vec![Effect::Stop]
                } else {
                    vec![say(Role::System, "Nothing is running.")]
                }
            }
            "status" => {
                let planner = models::healthy(port_of(&self.cfg.models.planner.url));
                let worker = models::healthy(port_of(&self.cfg.models.worker.url));
                vec![say(
                    Role::System,
                    format!(
                        "directory {}\nproject {}\nrun {}\nplanner model {} · worker model {}\ngit: never used · generated code run: {}",
                        self.root.display(),
                        self.project
                            .as_ref()
                            .map_or_else(|| "none".to_string(), |p| p.display().to_string()),
                        if self.running { "in progress" } else { "idle" },
                        if planner { "up" } else { "DOWN" },
                        if worker { "up" } else { "DOWN" },
                        if self.code_ok {
                            "allowed for this session"
                        } else {
                            "asks first"
                        },
                    ),
                )]
            }
            "project" => match rest.first() {
                None => vec![say(
                    Role::System,
                    "Usage: /project <dir>  (a directory with a Cargo.toml, inside the working directory)",
                )],
                Some(d) => match inside(&self.root, d) {
                    Some(dir) if dir.join("Cargo.toml").exists() => {
                        self.project = Some(dir.clone());
                        vec![say(
                            Role::Agent,
                            format!("Now working on {}. Tell me what to change.", dir.display()),
                        )]
                    }
                    Some(dir) => vec![say(
                        Role::System,
                        format!("{} has no Cargo.toml.", dir.display()),
                    )],
                    None => vec![say(
                        Role::System,
                        "I only work inside the working directory: no absolute paths or `..`.",
                    )],
                },
            },
            "models" => match rest.first().copied() {
                None => {
                    let line = |label: &str, url: &str| {
                        format!(
                            "{label}: {}",
                            if models::healthy(port_of(url)) {
                                "up"
                            } else {
                                "down"
                            }
                        )
                    };
                    vec![say(
                        Role::System,
                        format!(
                            "{}\n{}",
                            line("planner", &self.cfg.models.planner.url),
                            line("worker", &self.cfg.models.worker.url)
                        ),
                    )]
                }
                Some("up") => {
                    self.pending = Some(Pending::ModelsUp);
                    let needed: Option<f64> = self
                        .cfg
                        .servers
                        .values()
                        .map(|s| s.estimate().ok().map(|e| e.total_gib()))
                        .sum();
                    let needed = needed
                        .filter(|gib| *gib > 0.0)
                        .map_or(String::new(), |gib| {
                            format!(" (about {gib:.0} GiB of VRAM)")
                        });
                    vec![say(
                        Role::Ask,
                        format!("Start the configured model servers{needed}? [y/N]"),
                    )]
                }
                Some("down") => {
                    self.pending = Some(Pending::ModelsDown);
                    vec![say(
                        Role::Ask,
                        "Stop the configured model servers I started? [y/N]",
                    )]
                }
                Some(_) => vec![say(Role::System, "Usage: /models [up|down]")],
            },
            "memory" | "notes" => {
                let mut lines = Vec::new();
                for (scope, tag) in [(Scope::Global, "g"), (Scope::Project, "p")] {
                    for (i, note) in self.places.notes(scope).iter().enumerate() {
                        lines.push(format!("{tag}{}  {note}", i + 1));
                    }
                }
                let lessons = memory::Store::open(&self.memory_dir(), "_global")
                    .entries()
                    .len();
                let mut text = if lines.is_empty() {
                    "No notes yet. /remember <text> keeps one for this directory, /remember global <text> for every directory.".to_string()
                } else {
                    format!(
                        "Notes (g: every directory, p: this one; /forget p1 removes one):\n{}",
                        lines.join("\n")
                    )
                };
                if lessons > 0 {
                    let _ = write!(text, "\n{lessons} lessons from earlier runs: /lessons");
                }
                vec![say(Role::System, text)]
            }
            "remember" => {
                let (scope, text) = match rest.first().copied() {
                    Some("global") => (Scope::Global, rest[1..].join(" ")),
                    _ => (Scope::Project, rest.join(" ")),
                };
                if text.trim().is_empty() {
                    return vec![say(Role::System, "Usage: /remember [global] <text>")];
                }
                match self.places.add(scope, &text) {
                    Ok(true) => vec![say(Role::Agent, format!("Noted ({}).", scope.word()))],
                    Ok(false) => vec![say(Role::Agent, "I have that note already.")],
                    Err(e) => vec![say(Role::System, format!("Could not save the note: {e:#}"))],
                }
            }
            "forget" => {
                let target = rest.first().copied().unwrap_or("");
                let parsed = target
                    .strip_prefix('p')
                    .map(|n| (Scope::Project, n))
                    .or_else(|| target.strip_prefix('g').map(|n| (Scope::Global, n)))
                    .and_then(|(scope, n)| n.parse::<usize>().ok().map(|n| (scope, n)));
                match parsed {
                    Some((scope, n)) => match self.places.notes(scope).get(n.wrapping_sub(1)) {
                        Some(text) => {
                            let question =
                                format!("Delete the {} note \"{}\"? [y/N]", scope.word(), text);
                            self.pending = Some(Pending::ForgetNote(scope, n));
                            vec![say(Role::Ask, question)]
                        }
                        None => vec![say(
                            Role::System,
                            format!("There is no note {target}. /memory lists them."),
                        )],
                    },
                    None => vec![say(
                        Role::System,
                        "Usage: /forget p1 (a note of this directory) or /forget g1 (a global one)",
                    )],
                }
            }
            "lessons" => {
                let store = memory::Store::open(&self.memory_dir(), "_global");
                if let (Some("forget"), Some(n)) = (
                    rest.first().copied(),
                    rest.get(1).and_then(|n| n.parse::<usize>().ok()),
                ) {
                    self.pending = Some(Pending::Forget(n));
                    vec![say(
                        Role::Ask,
                        format!("Delete lesson {n} from memory? [y/N]"),
                    )]
                } else {
                    let entries = store.entries();
                    if entries.is_empty() {
                        vec![say(
                            Role::System,
                            "I have not learned any lessons from runs yet.",
                        )]
                    } else {
                        let list = entries
                            .iter()
                            .enumerate()
                            .map(|(i, e)| format!("{i:>3}  {}", e.text))
                            .collect::<Vec<_>>()
                            .join("\n");
                        vec![say(
                            Role::System,
                            format!("{list}\n(/lessons forget N removes one)"),
                        )]
                    }
                }
            }
            "sessions" => {
                let all = session::list(&self.root);
                if all.is_empty() {
                    return vec![say(
                        Role::System,
                        "No earlier conversations in this directory.",
                    )];
                }
                let list = all
                    .iter()
                    .take(12)
                    .map(|i| format!("{}  {:>3}  {}", i.id, i.turns, i.first))
                    .collect::<Vec<_>>()
                    .join("\n");
                vec![say(
                    Role::System,
                    format!(
                        "Conversations here (newest first, with your messages in each):\n{list}\nContinue one with `artificer --resume <id>`, or the newest with `artificer --continue`."
                    ),
                )]
            }
            "new" => match self.new_session() {
                Ok(effects) => effects,
                Err(e) => vec![say(
                    Role::System,
                    format!("Could not start a new conversation: {e:#}"),
                )],
            },
            "git" => vec![say(
                Role::Agent,
                "I never use git: not for commits, branches or listings. I work in plain directories.",
            )],
            "clear" => Vec::new(), // the front end clears the screen
            other => vec![say(
                Role::System,
                format!("Unknown command /{other}. /help lists them."),
            )],
        }
    }

    /// The planner's reading of a message.
    pub fn intent(&mut self, intent: Intent) -> Vec<Effect> {
        match intent.intent.as_str() {
            "git" => {
                let text = if intent.reply.trim().is_empty() {
                    "I never use git; I work in plain directories.".to_string()
                } else {
                    intent.reply.clone()
                };
                self.remember(Role::Agent, &text);
                vec![say(Role::Agent, text)]
            }
            "clarify" if !usable_questions(&intent.questions).is_empty() => {
                let questions = usable_questions(&intent.questions);
                let lead = if intent.reply.trim().is_empty() {
                    "Before I build this, a few choices:".to_string()
                } else {
                    intent.reply.trim().to_string()
                };
                self.remember(
                    Role::Agent,
                    &format!(
                        "{lead} {}",
                        questions
                            .iter()
                            .map(|q| q.question.as_str())
                            .collect::<Vec<_>>()
                            .join(" ")
                    ),
                );
                vec![say(Role::Agent, lead), Effect::Choose(questions)]
            }
            "chat" | "question" | "clarify" => {
                let text = if intent.reply.trim().is_empty() {
                    "I did not catch that; could you say it differently?".to_string()
                } else {
                    intent.reply.clone()
                };
                self.remember(Role::Agent, &text);
                vec![say(Role::Agent, text)]
            }
            "new_project" => {
                let mut name = slug(&intent.name);
                let mut n = 2;
                while self.root.join(&name).exists() {
                    name = format!("{}-{n}", slug(&intent.name));
                    n += 1;
                }
                let dir = self.root.join(&name);
                let kind = if intent.kind == "lib" { "lib" } else { "bin" }.to_string();
                self.start(
                    dir,
                    intent.task,
                    Some(kind),
                    format!(
                        "I'll build a new {} project in ./{name}.",
                        if intent.kind == "lib" {
                            "library"
                        } else {
                            "program"
                        }
                    ),
                )
            }
            "change" => {
                if let Some(dir) = self.project.clone() {
                    self.start(
                        dir.clone(),
                        intent.task,
                        None,
                        format!("I'll change {}.", dir.display()),
                    )
                } else {
                    let text = "There is no current project to change. Describe something to build, or open one with /project <dir>.";
                    self.remember(Role::Agent, text);
                    vec![say(Role::Agent, text)]
                }
            }
            other => vec![say(
                Role::System,
                format!("I could not tell what '{other}' means."),
            )],
        }
    }

    fn start(
        &mut self,
        dir: PathBuf,
        task: String,
        scaffold: Option<String>,
        announce: String,
    ) -> Vec<Effect> {
        self.last_task.clone_from(&task);
        self.open_issues.clear();
        self.remember(Role::Agent, &announce);
        let mut effects = vec![say(Role::Agent, announce)];
        if self.code_ok {
            effects.push(Effect::Run {
                dir,
                task,
                scaffold,
            });
        } else {
            self.pending = Some(Pending::FirstRun {
                dir: dir.clone(),
                task,
                scaffold,
            });
            effects.push(say(
                Role::Ask,
                format!(
                    "This builds and runs code the models write, here in {}: `cargo test`, and the program itself for a program. {} Continue? [y/N]",
                    dir.display(),
                    if crate::sandbox::active(&self.cfg.gate).unwrap_or(false) {
                        "It runs in a sandbox: it can write only to the project and the build directory, and has no network."
                    } else {
                        "Nothing is sandboxed."
                    }
                ),
            ));
        }
        effects
    }

    /// Create the project directory for a new project (the front end calls this before starting the run).
    pub fn prepare(&self, dir: &Path, scaffold: &Option<String>) -> Result<()> {
        if let Some(kind) = scaffold {
            project::scaffold(dir, kind)?;
        }
        Ok(())
    }
}

#[must_use]
pub fn port_of(url: &str) -> u16 {
    url.rsplit(':')
        .next()
        .and_then(|rest| rest.split('/').next())
        .and_then(|p| p.parse().ok())
        .unwrap_or(0)
}

/// One line of the transcript for a pipeline event, or `None` for the ones that are too detailed to show.
#[allow(clippy::too_many_lines)]
pub fn event_lines(event: &Value) -> Vec<Line> {
    let data = &event["data"];
    let text = |k: &str| data[k].as_str().unwrap_or("").to_string();
    let first = |s: &str| {
        s.lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim()
            .chars()
            .take(160)
            .collect::<String>()
    };
    let one = |role: Role, t: String| vec![Line { role, text: t }];
    let titles = || -> Vec<String> {
        data["steps"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|s| s["title"].as_str())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let plan = |heading: &str| -> Vec<Line> {
        let mut lines = vec![Line {
            role: Role::Heading,
            text: heading.to_string(),
        }];
        lines.extend(titles().into_iter().enumerate().map(|(i, t)| Line {
            role: Role::Note,
            text: format!("{}. {t}", i + 1),
        }));
        lines
    };
    let Some(kind) = event["kind"].as_str() else {
        return Vec::new();
    };
    match kind {
        "requirements" => one(
            Role::Note,
            format!(
                "understood {} requirements",
                data["requirements"].as_array().map_or(0, Vec::len)
            ),
        ),
        "reference" => one(
            Role::Note,
            format!(
                "the real `{}` is the specification; it is only run read-only, in a scratch directory, to compare outputs",
                text("command")
            ),
        ),
        "parity" => one(
            Role::Note,
            format!(
                "{} difference(s) from the real `{}`",
                data["differences"].as_array().map_or(0, Vec::len),
                text("command")
            ),
        ),
        "plan" => plan("Plan"),
        "replan" => plan("New plan"),
        "step-start" => one(
            Role::Heading,
            format!(
                "Step {}/{} · {}",
                data["index"].as_u64().unwrap_or(0) + 1,
                data["of"],
                text("title")
            ),
        ),
        "step-done" => one(
            Role::Good,
            format!(
                "{} · {} attempt{}",
                text("title"),
                data["attempts"],
                if data["attempts"] == 1 { "" } else { "s" }
            ),
        ),
        "step-failed" => {
            // the note often starts with a header line ("`cargo test` fails:"): show the reason after it too
            let why: String = text("why")
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .take(2)
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(200)
                .collect();
            one(Role::Bad, format!("{} gave up: {why}", text("title")))
        }
        "stage" => match data["stage"].as_str().unwrap_or("") {
            "work" => one(Role::Note, text("detail").replacen(" by ", " · ", 1)),
            "dispute" => one(Role::Note, "checking whether the test is wrong".to_string()),
            "smoke" => one(Role::Note, "running the finished program".to_string()),
            "probe" => one(Role::Note, "calling the library at its edges".to_string()),
            "final-review" => vec![
                Line {
                    role: Role::Heading,
                    text: "Review".to_string(),
                },
                Line {
                    role: Role::Note,
                    text: "checking the result against every requirement".to_string(),
                },
            ],
            "readme" => one(Role::Note, "writing the README".to_string()),
            _ => Vec::new(),
        },
        "gate" if data["ok"] == false => one(
            Role::Note,
            format!("build/tests failed: {}", first(&text("output"))),
        ),
        "lesson" => one(Role::Note, format!("learned: {}", text("text"))),
        "baseline-failing" => one(
            Role::Warn,
            "the project's build or tests already fail before any change".to_string(),
        ),
        "format-off" => one(
            Role::Note,
            "the code is not `cargo fmt`-clean, so nothing will be reformatted".to_string(),
        ),
        "test-target" => one(
            Role::Note,
            format!(
                "added a [[test]] entry for {} to Cargo.toml (automatic tests are off there)",
                text("path")
            ),
        ),
        "characterized" => one(
            Role::Note,
            format!(
                "recorded {} test(s) of what the project does today in {}",
                data["tests"],
                text("path")
            ),
        ),
        "tests-stripped" => one(
            Role::Note,
            format!(
                "removed unit tests the coder added to {} (the step already has its tests)",
                text("path")
            ),
        ),
        "readme-kept" => one(
            Role::Note,
            "README.md was not written by artificer: left as it is".to_string(),
        ),
        "final-review" => {
            let gaps = data["gaps"].as_array().map_or(0, Vec::len);
            if gaps == 0 {
                one(Role::Good, "all requirements covered".to_string())
            } else {
                one(Role::Warn, format!("{gaps} requirement(s) not yet covered"))
            }
        }
        "auto-fixes" => one(
            Role::Note,
            format!(
                "applied {} compiler suggestion(s)",
                data["added"].as_array().map_or(0, Vec::len)
            ),
        ),
        "test-change" => {
            if data["accepted"] == true {
                one(
                    Role::Note,
                    "changed expected values in a test: checked".to_string(),
                )
            } else {
                one(
                    Role::Note,
                    format!(
                        "refused a change of expected values: {}",
                        first(&text("reason"))
                    ),
                )
            }
        }
        "interrupted" => one(
            Role::Bad,
            "stopped; the step in progress was reverted".to_string(),
        ),
        "files-changed" => one(
            Role::Bad,
            "stopped: files I was working on were changed by someone else, and I left them as they are".to_string(),
        ),
        "tests-rederived" if data["kept"] == true => one(
            Role::Note,
            format!(
                "corrected {} expected value(s) after working them out a second time",
                data["changed"].as_array().map_or(0, Vec::len)
            ),
        ),
        "library-probe" => {
            let found = data["found"].as_array().map_or(0, Vec::len);
            if found == 0 && data["cut_short"] == true {
                one(
                    Role::Note,
                    "edges only partly probed: a call ran out of memory".to_string(),
                )
            } else if found == 0 {
                let partly = data["cut_off"] == true
                    || data["left_out"].as_u64() > Some(0)
                    || data["variants_unfinished"].is_string();
                match data["older"].as_array().map_or(0, Vec::len) {
                    0 if partly => one(
                        Role::Note,
                        "edges only partly probed, no crash in what ran".to_string(),
                    ),
                    0 => one(Role::Note, "no crash at the edges".to_string()),
                    n => one(
                        Role::Note,
                        format!("{n} crash(es) at the edges, all in code that was not changed"),
                    ),
                }
            } else {
                one(Role::Warn, format!("{found} problem(s) at the edges"))
            }
        }
        "library-probe-skipped" => one(
            Role::Note,
            format!("not probed: {}", data["reason"].as_str().unwrap_or("")),
        ),
        _ => Vec::new(),
    }
}
