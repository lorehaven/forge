//! What the app keeps in its data directory: the session and the few settings. Files are written whole to a temporary
//! name and renamed into place. The session file can be read only by the user.

use std::path::{Path, PathBuf};

use forge_appdir::AppDir;

use daybook_core::ListRef;

/// What the person chose and the app should remember.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Settings {
    /// Where the services are (`https://host`, no trailing slash).
    pub server: String,
    pub user: String,
    /// The view that was open.
    pub list: ListRef,
}

impl Settings {
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            match line.split_once('=') {
                Some(("server", v)) => s.server = v.trim().to_string(),
                Some(("user", v)) => s.user = v.trim().to_string(),
                Some(("list", v)) => s.list = ListRef::parse(v.trim()),
                _ => {}
            }
        }
        s
    }

    #[must_use]
    pub fn to_text(&self) -> String {
        format!(
            "server={}\nuser={}\nlist={}\n",
            self.server,
            self.user,
            self.list.key(),
        )
    }
}

/// The token as it is written: sealed with the device's key where there is a client (a program), as it is in a browser.
#[cfg(feature = "client")]
fn seal_token(token: &str) -> String {
    gatehouse_client::vault::seal(token)
}

#[cfg(not(feature = "client"))]
fn seal_token(token: &str) -> String {
    token.to_string()
}

#[cfg(feature = "client")]
fn open_token(stored: &str) -> Option<String> {
    gatehouse_client::vault::open(stored)
}

#[cfg(not(feature = "client"))]
#[allow(
    clippy::unnecessary_wraps,
    reason = "the same signature as the `client` build's, whose vault can fail to open a token"
)]
fn open_token(stored: &str) -> Option<String> {
    Some(stored.trim().to_string())
}

/// The data directory's files.
#[derive(Debug, Clone)]
pub struct Store {
    dir: AppDir,
}

impl Store {
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: AppDir::new(dir),
        }
    }

    /// `$XDG_DATA_HOME/daybook`, else `$HOME/.local/share/daybook`. (On Android the host sets `HOME` to the app's files
    /// directory.)
    #[must_use]
    pub fn standard() -> Self {
        Self {
            dir: AppDir::standard("daybook"),
        }
    }

    #[must_use]
    pub fn dir(&self) -> &Path {
        self.dir.path()
    }

    fn write(&self, name: &str, text: &str, private: bool) {
        self.dir.write(name, text, private);
    }

    fn read(&self, name: &str) -> Option<String> {
        self.dir.read(name)
    }

    /// The refresh token kept by an earlier run (or by the other program of this app: the widget's refresh).
    #[must_use]
    pub fn token(&self) -> Option<String> {
        self.read("session")
            .and_then(|t| open_token(&t))
            .filter(|t| !t.is_empty())
    }

    pub fn set_token(&self, token: &str) {
        self.write("session", &format!("{}\n", seal_token(token)), true);
    }

    /// Signs out: the token goes.
    pub fn clear_token(&self) {
        self.dir.remove("session");
        self.dir.remove("outbox");
        self.dir.remove("cache");
    }

    /// The changes made while the services could not be reached, one JSON line each, oldest first.
    #[must_use]
    pub fn outbox(&self) -> String {
        self.read("outbox").unwrap_or_default()
    }

    pub fn set_outbox(&self, lines: &str) {
        if lines.trim().is_empty() {
            self.dir.remove("outbox");
        } else {
            self.write("outbox", lines, true);
        }
    }

    /// The lists, labels and tasks as last known (JSON), so the app has something to show and change without the
    /// services.
    #[must_use]
    pub fn cache(&self) -> Option<String> {
        self.read("cache")
    }

    pub fn set_cache(&self, json: &str) {
        self.write("cache", json, true);
    }

    /// What the home-screen widget draws (see `daybook_core::widget`), kept where the widget's Kotlin reads it.
    pub fn set_widget_snapshot(&self, json: &str) {
        self.write("widget.json", json, false);
    }

    /// No widget content: nobody is signed in.
    pub fn clear_widget_snapshot(&self) {
        self.dir.remove("widget.json");
    }

    /// What the host (a tap on the widget's **+**) asked the program to show, once: the file is removed as it is read.
    #[must_use]
    pub fn take_launch(&self) -> Option<String> {
        let text = self.read("launch")?;
        self.dir.remove("launch");
        Some(text)
    }

    #[must_use]
    pub fn settings(&self) -> Settings {
        self.read("settings")
            .map(|t| Settings::from_text(&t))
            .unwrap_or_default()
    }

    pub fn set_settings(&self, settings: &Settings) {
        self.write("settings", &settings.to_text(), false);
    }
}
