//! The data directory of a forge app on a device, and whole-file reads and writes in it. Files are written to a
//! temporary name and renamed into place, so a reader never sees half a file.

use std::io::Write;
use std::path::{Path, PathBuf};

/// A directory an app keeps its files in.
#[derive(Debug, Clone)]
pub struct AppDir {
    dir: PathBuf,
}

impl AppDir {
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// `$XDG_DATA_HOME/<app>`, else `$HOME/.local/share/<app>`, else the temporary directory. (On Android the host
    /// sets `HOME` to the app's files directory.)
    #[must_use]
    pub fn standard(app: &str) -> Self {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .unwrap_or_else(std::env::temp_dir);
        Self::new(base.join(app))
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.dir
    }

    /// The path of a file in the directory.
    #[must_use]
    pub fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Writes `text` whole (the directory is made if needed). `private` makes the file readable by the user only
    /// (on Unix). A failure leaves the old file as it was.
    pub fn write(&self, name: &str, text: &str, private: bool) {
        let _ = std::fs::create_dir_all(&self.dir);
        let target = self.dir.join(name);
        let temp = self.dir.join(format!("{name}.tmp"));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        if private {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        #[cfg(not(unix))]
        let _ = private;
        if let Ok(mut file) = options.open(&temp)
            && file.write_all(text.as_bytes()).is_ok()
            && file.sync_all().is_ok()
        {
            let _ = std::fs::rename(&temp, &target);
        }
    }

    #[must_use]
    pub fn read(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.dir.join(name)).ok()
    }

    /// Removes a file; a file that is not there is fine.
    pub fn remove(&self, name: &str) {
        let _ = std::fs::remove_file(self.dir.join(name));
    }
}
