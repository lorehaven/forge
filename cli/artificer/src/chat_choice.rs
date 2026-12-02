//! The interactive questions of `artificer chat`: a list of options moved with the arrow keys, like Claude Code's.
//!
//! Used for
//! the agent's clarifying questions (several options, a free-text "other") and for every yes/no confirmation. Pure state
//! and rendering, no terminal: `chat_ui.rs` feeds it keys and draws its rows.

use crate::chat::{Choice, Question};
use crate::chat_ui::wrap;
use quench_cli::keys::{KeyCode, KeyEvent};

#[derive(Debug)]
pub enum Outcome {
    /// Still choosing.
    Open,
    /// Every question answered, as (question, answer).
    Done(Vec<(String, String)>),
    Cancelled,
}

#[derive(Debug)]
pub struct Picker {
    pub questions: Vec<Question>,
    /// A yes/no confirmation: the answer goes back as `y` or `n`.
    pub confirm: bool,
    /// The question comes from the assistant in the middle of its work, not from the chat itself.
    pub from_assistant: bool,
    index: usize,
    cursor: usize,
    checked: Vec<bool>,
    typing: Option<String>,
    answers: Vec<(String, String)>,
}

const OTHER: &str = "Type something else";

impl Picker {
    #[must_use]
    pub fn new(questions: Vec<Question>) -> Self {
        let mut p = Self {
            questions,
            confirm: false,
            from_assistant: false,
            index: 0,
            cursor: 0,
            checked: Vec::new(),
            typing: None,
            answers: Vec::new(),
        };
        p.reset_question();
        p
    }

    /// A yes/no question. The cursor starts on "No": an accidental Enter never allows anything.
    #[must_use]
    pub fn confirmation(text: &str) -> Self {
        let text = text
            .trim()
            .trim_end_matches("[y/N]")
            .trim_end_matches("Allow it?")
            .trim();
        let mut p = Self::new(vec![Question {
            header: "Confirm".into(),
            question: text.to_string(),
            options: vec![
                Choice {
                    label: "Yes".into(),
                    description: String::new(),
                },
                Choice {
                    label: "No".into(),
                    description: String::new(),
                },
            ],
            multi: false,
        }]);
        p.confirm = true;
        p.cursor = 1;
        p
    }

    fn current(&self) -> &Question {
        &self.questions[self.index]
    }

    fn reset_question(&mut self) {
        self.cursor = 0;
        self.typing = None;
        self.checked = vec![
            false;
            self.questions
                .get(self.index)
                .map_or(0, |q| q.options.len())
        ];
    }

    /// Rows in the list: the options and, unless this is a confirmation, the free-text row.
    fn rows_in_list(&self) -> usize {
        self.current().options.len() + usize::from(!self.confirm)
    }

    fn finish(&mut self, answer: String) -> Outcome {
        let q = self.current().question.clone();
        self.answers.push((q, answer));
        self.index += 1;
        if self.index >= self.questions.len() {
            return Outcome::Done(std::mem::take(&mut self.answers));
        }
        self.reset_question();
        Outcome::Open
    }

    fn label(choice: &Choice) -> String {
        choice
            .label
            .replace(" (Recommended)", "")
            .trim()
            .to_string()
    }

    /// Choose the highlighted row (for several-choice questions: the ticked ones).
    fn choose(&mut self) -> Outcome {
        let n = self.current().options.len();
        if self.cursor >= n {
            self.typing = Some(String::new());
            return Outcome::Open;
        }
        if self.current().multi {
            let mut picked: Vec<String> = self
                .current()
                .options
                .iter()
                .zip(&self.checked)
                .filter(|(_, on)| **on)
                .map(|(o, _)| Self::label(o))
                .collect();
            if picked.is_empty() {
                picked.push(Self::label(&self.current().options[self.cursor]));
            }
            return self.finish(picked.join(", "));
        }
        let answer = Self::label(&self.current().options[self.cursor]);
        self.finish(answer)
    }

    pub fn key(&mut self, key: KeyEvent) -> Outcome {
        let ctrl = key.modifiers.ctrl;
        if let Some(text) = self.typing.as_mut() {
            match key.code {
                KeyCode::Esc => self.typing = None,
                KeyCode::Enter => {
                    let answer = text.trim().to_string();
                    if !answer.is_empty() {
                        return self.finish(answer);
                    }
                }
                KeyCode::Backspace => {
                    text.pop();
                }
                KeyCode::Char('c') if ctrl => return Outcome::Cancelled,
                KeyCode::Char(c) if !ctrl => text.push(c),
                _ => {}
            }
            return Outcome::Open;
        }
        let n = self.rows_in_list();
        match key.code {
            KeyCode::Esc => return Outcome::Cancelled,
            KeyCode::Char('c') if ctrl => return Outcome::Cancelled,
            KeyCode::Up | KeyCode::Char('k') => self.cursor = (self.cursor + n - 1) % n,
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
                self.cursor = (self.cursor + 1) % n;
            }
            KeyCode::Char('y' | 'Y') if self.confirm => {
                self.cursor = 0;
                return self.choose();
            }
            KeyCode::Char('n' | 'N') if self.confirm => {
                self.cursor = 1;
                return self.choose();
            }
            KeyCode::Char(' ') if self.current().multi && self.cursor < self.checked.len() => {
                self.checked[self.cursor] = !self.checked[self.cursor];
            }
            KeyCode::Char(d) if d.is_ascii_digit() && d != '0' => {
                let at = d as usize - '1' as usize;
                if at < n {
                    self.cursor = at;
                    if self.current().multi && at < self.checked.len() {
                        self.checked[at] = !self.checked[at];
                    } else {
                        return self.choose();
                    }
                }
            }
            KeyCode::Enter => return self.choose(),
            _ => {}
        }
        Outcome::Open
    }

    /// What to draw, `width` columns wide, as rows that say what each is; the screen gives them their look.
    pub fn rows(&self, width: usize) -> Vec<PickRow> {
        let q = self.current();
        let mut rows = Vec::new();
        let head = if q.header.is_empty() {
            "Question"
        } else {
            &q.header
        };
        let progress = if self.questions.len() > 1 {
            format!("  ({}/{})", self.index + 1, self.questions.len())
        } else {
            String::new()
        };
        rows.push(PickRow::Head(format!("{head}{progress}")));
        rows.extend(wrap(&q.question, width).into_iter().map(PickRow::Question));
        let mut list: Vec<(String, String)> = q
            .options
            .iter()
            .map(|o| (o.label.clone(), o.description.clone()))
            .collect();
        if !self.confirm {
            list.push((OTHER.to_string(), String::new()));
        }
        for (i, (label, description)) in list.iter().enumerate() {
            let on = i == self.cursor && self.typing.is_none();
            let mark = if q.multi && i < self.checked.len() {
                if self.checked[i] { "[x] " } else { "[ ] " }
            } else {
                ""
            };
            let shown = if i == q.options.len() && !self.confirm {
                format!("{label}…")
            } else {
                label.clone()
            };
            rows.push(PickRow::Option {
                on,
                text: format!("{}. {mark}{shown}", i + 1),
            });
            if !description.is_empty() {
                rows.extend(
                    wrap(description, width.saturating_sub(5))
                        .into_iter()
                        .map(PickRow::Description),
                );
            }
        }
        if let Some(text) = &self.typing {
            rows.push(PickRow::Typing(text.clone()));
            rows.push(PickRow::Hint(vec![("Enter", "send"), ("Esc", "back")]));
        } else {
            rows.push(PickRow::Hint(if self.confirm {
                vec![
                    ("↑/↓", "move"),
                    ("Enter", "select"),
                    ("y/n", "answer"),
                    ("Esc", "no"),
                ]
            } else if q.multi {
                vec![
                    ("↑/↓", "move"),
                    ("Space", "tick"),
                    ("Enter", "confirm"),
                    ("Esc", "cancel"),
                ]
            } else {
                vec![
                    ("↑/↓", "move"),
                    ("Enter", "select"),
                    ("1-9", "jump"),
                    ("Esc", "cancel"),
                ]
            }));
        }
        rows
    }

    /// Whether this is a yes/no question (the screen colours it as a warning).
    #[must_use]
    pub const fn is_confirmation(&self) -> bool {
        self.confirm
    }
}

/// One row of an open question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickRow {
    /// The header and, with several questions, how far along they are.
    Head(String),
    Question(String),
    Option {
        on: bool,
        text: String,
    },
    Description(String),
    /// What is being typed as a free answer.
    Typing(String),
    /// Keys and what they do.
    Hint(Vec<(&'static str, &'static str)>),
}
