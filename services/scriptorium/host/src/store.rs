//! What the app keeps in its data directory.
//!
//! The sealed session, the settings, the list of the library as last seen, the shelf (the books on the device and the
//! changes not yet sent), and the books and covers themselves.

use std::path::{Path, PathBuf};

use forge_appdir::AppDir;
use scriptorium_core::Book;
use scriptorium_core::offline::Shelf;

/// What the app remembers besides the books.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Settings {
    /// Where the services are (`https://host`, no trailing slash).
    pub server: String,
    pub user: String,
    /// This device's id in the service; empty until it has registered.
    pub device: String,
    /// The size of the reader's text; 0 until one is chosen.
    pub size: u32,
}

impl Settings {
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            match line.split_once('=') {
                Some(("server", v)) => s.server = v.trim().to_string(),
                Some(("user", v)) => s.user = v.trim().to_string(),
                Some(("device", v)) => s.device = v.trim().to_string(),
                Some(("size", v)) => s.size = v.trim().parse().unwrap_or(0),
                _ => {}
            }
        }
        s
    }

    #[must_use]
    pub fn to_text(&self) -> String {
        format!(
            "server={}\nuser={}\ndevice={}\nsize={}\n",
            self.server, self.user, self.device, self.size
        )
    }
}

/// A file name made of a book's id: nothing of it can leave the directory.
fn safe(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect()
}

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

    /// `$XDG_DATA_HOME/scriptorium`, else `$HOME/.local/share/scriptorium` (on Android `HOME` is the app's files).
    #[must_use]
    pub fn standard() -> Self {
        Self {
            dir: AppDir::standard("scriptorium"),
        }
    }

    #[must_use]
    pub fn token(&self) -> Option<String> {
        self.dir
            .read("session")
            .and_then(|t| gatehouse_client::vault::open(&t))
            .filter(|t| !t.is_empty())
    }

    pub fn set_token(&self, token: &str) {
        self.dir.write(
            "session",
            &format!("{}\n", gatehouse_client::vault::seal(token)),
            true,
        );
    }

    pub fn clear_token(&self) {
        self.dir.remove("session");
    }

    #[must_use]
    pub fn settings(&self) -> Settings {
        self.dir
            .read("settings")
            .map(|t| Settings::from_text(&t))
            .unwrap_or_default()
    }

    pub fn set_settings(&self, settings: &Settings) {
        self.dir.write("settings", &settings.to_text(), false);
    }

    #[must_use]
    pub fn library(&self) -> Vec<Book> {
        self.dir
            .read("library.json")
            .and_then(|t| quench_serde::json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn set_library(&self, books: &[Book]) {
        self.dir
            .write("library.json", &quench_serde::json::to_string(&books), true);
    }

    #[must_use]
    pub fn shelf(&self) -> Shelf {
        self.dir
            .read("shelf.json")
            .and_then(|t| quench_serde::json::from_str(&t).ok())
            .unwrap_or_default()
    }

    #[allow(clippy::similar_names)]
    pub fn set_shelf(&self, shelf: &Shelf) {
        self.dir
            .write("shelf.json", &quench_serde::json::to_string(shelf), true);
    }

    /// Where a book's EPUB is kept.
    #[must_use]
    pub fn book(&self, id: &str) -> PathBuf {
        self.dir.file(&format!("book-{}.epub", safe(id)))
    }

    /// Where a book's cover is kept.
    #[must_use]
    pub fn cover(&self, id: &str) -> PathBuf {
        self.dir.file(&format!("cover-{}", safe(id)))
    }

    /// Writes a file whole, to a temporary name first.
    ///
    /// # Errors
    /// The file system's.
    pub fn keep(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let part = path.with_extension("part");
        std::fs::write(&part, bytes)?;
        std::fs::rename(&part, path)
    }
}
