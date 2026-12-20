//! Shared setup for the tests that need a real Postgres.
//!
//! Skipped unless `SCRIPTORIUM_TEST_DATABASE_URL` is set. Point it at a throwaway database - every test truncates
//! scriptorium's tables before it runs.
//!
//! ```bash
//! docker run --rm -d --name scriptorium-test-pg -e POSTGRES_PASSWORD=postgres \
//!     -p 55433:5432 pgvector/pgvector:pg18
//! cargo run -p foundry -- apply \
//!     --catalog services/foundry/service/migrations \
//!     --database-url postgres://postgres:postgres@localhost:55433/postgres \
//!     --install scriptorium
//! SCRIPTORIUM_TEST_DATABASE_URL=postgres://postgres:postgres@localhost:55433/postgres \
//!     cargo test -p scriptorium --test integration
//! ```

#![allow(dead_code)]

use quench_db::prelude::{Database, Db};
use std::path::PathBuf;
use std::sync::OnceLock;
use tokio::sync::{Mutex, MutexGuard};

fn lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub const READER: &str = "scriptorium-tests";

/// A connected database with scriptorium's tables emptied, or `None` when no test database is configured.
pub async fn database() -> Option<(Db, MutexGuard<'static, ()>)> {
    let url = std::env::var("SCRIPTORIUM_TEST_DATABASE_URL").ok()?;
    if url.trim().is_empty() {
        return None;
    }
    let guard = lock().lock().await;
    let db = Db::connect(&url)
        .await
        .expect("connect to the test database");
    for table in [
        "device_books",
        "devices",
        "progress",
        "book_tags",
        "tags",
        "book_files",
        "book_authors",
        "books",
        "series",
        "authors",
    ] {
        db.execute(&format!("DELETE FROM scriptorium.{table}"))
            .await
            .expect("empty the table");
    }
    db.execute(&format!(
        "INSERT INTO auth.users (username, password, roles) VALUES ('{READER}', 'x', '[]'::jsonb) ON CONFLICT DO NOTHING"
    ))
    .await
    .expect("seed the reader");
    Some((db, guard))
}

pub fn skipped(test: &str) {
    println!("skipping {test}: SCRIPTORIUM_TEST_DATABASE_URL is not set");
}

/// A folder of books, as the library has them, that is removed when it goes out of scope.
pub struct Shelf {
    pub root: PathBuf,
}

impl Shelf {
    pub fn new(files: &[&str]) -> Self {
        let root = std::env::temp_dir().join(format!(
            "scriptorium-test-{}",
            quench_core::uuid::Uuid::new_v4()
        ));
        let shelf = Self { root };
        for file in files {
            shelf.put(file);
        }
        shelf
    }

    pub fn put(&self, relative: &str) {
        let path = self.root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"book").unwrap();
    }

    pub fn put_bytes(&self, relative: &str, bytes: &[u8]) {
        let path = self.root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    pub fn remove(&self, relative: &str) {
        std::fs::remove_file(self.root.join(relative)).unwrap();
    }
}

impl Drop for Shelf {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
