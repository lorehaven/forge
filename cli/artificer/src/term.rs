//! The terminal under the full-screen views: raw mode, the alternate screen, a reader of key presses, and a painter that
//! writes only the rows that changed since the last frame.
//!
//! Built on `quench-cli` (`tty`, `term`, `keys`) and the styled
//! lines of `forge-tui`; nothing else touches the terminal while a view is open.

use forge_tui::{ColorLevel, Line};
use quench_cli::keys::{KeyEvent, Keys};
use quench_cli::term::{
    CLEAR_ALL, ENTER_ALTERNATE_SCREEN, HIDE_CURSOR, LEAVE_ALTERNATE_SCREEN, SHOW_CURSOR, move_to,
    size,
};
use quench_cli::tty::RawMode;
use quench_core::bail;
use quench_core::error::{Context, Result};
use std::io::Write;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// How often the size of the terminal is asked for again (the question starts a process).
const SIZE_EVERY: Duration = Duration::from_millis(500);

/// A full-screen terminal session. Dropping it gives the terminal back.
#[derive(Debug)]
pub struct Term {
    _raw: RawMode,
    level: ColorLevel,
    /// What each row of the screen shows now (rendered), to paint only what changed.
    shown: Vec<String>,
    size: (u16, u16),
    asked: Instant,
}

impl Term {
    /// Take over the terminal: raw mode, the alternate screen, no cursor until a frame places one.
    pub fn open(level: ColorLevel) -> Result<Self> {
        let raw = RawMode::enable(0)
            .context("could not switch the terminal to raw mode")?
            .context("this needs a terminal (standard input is not one)")?;
        let (columns, rows) = size().unwrap_or((80, 24));
        let mut out = std::io::stdout();
        out.write_all(format!("{ENTER_ALTERNATE_SCREEN}{CLEAR_ALL}{HIDE_CURSOR}").as_bytes())?;
        out.flush()?;
        Ok(Self {
            _raw: raw,
            level,
            shown: Vec::new(),
            size: (columns.max(1), rows.max(1)),
            asked: Instant::now(),
        })
    }

    /// The size (columns, rows), asked for again when it was last asked for a moment ago.
    pub fn size(&mut self) -> (u16, u16) {
        if self.asked.elapsed() >= SIZE_EVERY {
            if let Ok((columns, rows)) = size() {
                let now = (columns.max(1), rows.max(1));
                if now != self.size {
                    self.size = now;
                    self.shown.clear();
                }
            }
            self.asked = Instant::now();
        }
        self.size
    }

    /// Forget what is on the screen and paint everything again (what a run printed over it does not linger).
    pub fn repaint(&mut self) -> Result<()> {
        self.shown.clear();
        let mut out = std::io::stdout();
        out.write_all(CLEAR_ALL.as_bytes())?;
        out.flush()?;
        Ok(())
    }

    /// Paint `rows` (row 0 at the top) and put the cursor at `cursor` (column, row), or hide it. Rows equal to what is
    /// there are not written again.
    pub fn draw(&mut self, rows: &[Line], cursor: Option<(u16, u16)>) -> Result<()> {
        let mut frame = String::new();
        frame.push_str(HIDE_CURSOR);
        for (n, line) in rows.iter().enumerate() {
            let text = line.render(self.level);
            if self.shown.get(n) != Some(&text) {
                frame.push_str(&move_to(0, u16::try_from(n).unwrap_or(u16::MAX)));
                frame.push_str(&text);
                if self.shown.len() <= n {
                    self.shown.resize(n + 1, String::new());
                }
                self.shown[n] = text;
            }
        }
        if let Some((column, row)) = cursor {
            frame.push_str(&move_to(column, row));
            frame.push_str(SHOW_CURSOR);
        }
        let mut out = std::io::stdout();
        out.write_all(frame.as_bytes())?;
        out.flush()?;
        Ok(())
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        let mut out = std::io::stdout();
        let _ = out.write_all(format!("{SHOW_CURSOR}{LEAVE_ALTERNATE_SCREEN}").as_bytes());
        let _ = out.flush();
    }
}

/// Key presses from standard input, read on a thread of their own and sent to the returned channel. The thread ends
/// when the channel is dropped or the input ends.
#[must_use]
pub fn read_keys() -> mpsc::UnboundedReceiver<KeyEvent> {
    let (tx, rx) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let mut keys = Keys::stdin();
        loop {
            match keys.poll(Duration::from_millis(200)) {
                Ok(true) => match keys.read() {
                    Ok(key) => {
                        if tx.send(key).is_err() {
                            return;
                        }
                    }
                    Err(_) => return,
                },
                Ok(false) => {
                    if tx.is_closed() {
                        return;
                    }
                }
                Err(_) => return,
            }
        }
    });
    rx
}

/// Refuse early, with a sentence, when there is no terminal to draw on.
pub fn ensure_terminal() -> Result<()> {
    if !quench_cli::term::stdin_is_tty() || !quench_cli::term::stdout_is_tty() {
        bail!("this needs a terminal: standard input and output must both be one");
    }
    Ok(())
}
