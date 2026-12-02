//! Seeding a new Cargo project for the loop to work in.

use quench_core::ensure;
use quench_core::error::Result;
use std::path::Path;

/// Crate name for a directory: ASCII alphanumerics, `_` and `-` only.
#[must_use]
pub fn crate_name(dir: &Path) -> String {
    dir.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("project")
        .replace(
            |c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-',
            "_",
        )
}

/// The crate's identifier in `use` paths.
#[must_use]
pub fn crate_ident(name: &str) -> String {
    name.replace('-', "_")
}

/// Create `dir` (which must be missing or empty) with a Cargo manifest and a blank `lib.rs`.
///
/// A `bin` project also gets
/// a `main.rs`: the logic goes in the library, where tests can reach it, and `main` stays a thin shell around it. What
/// is written must satisfy `cargo fmt --check`: a run leaves a code base that does not as unformatted as it found it.
pub fn scaffold(dir: &Path, kind: &str) -> Result<String> {
    ensure!(
        kind == "bin" || kind == "lib",
        "kind must be `bin` or `lib`, not `{kind}`"
    );
    ensure!(
        !dir.exists() || dir.read_dir()?.next().is_none(),
        "{} already exists and is not empty",
        dir.display()
    );
    let name = crate_name(dir);
    std::fs::create_dir_all(dir.join("src"))?;
    std::fs::write(
        dir.join("Cargo.toml"),
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
    )?;
    // not empty: rustfmt asks for a newline in a file without any
    std::fs::write(dir.join("src/lib.rs"), "\n")?;
    if kind == "bin" {
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n")?;
    }
    std::fs::write(dir.join(".gitignore"), "target\n")?;
    Ok(name)
}

/// Decide whether a task wants a command-line program or a library, by asking the planner.
///
/// Falls back to `bin` when the
/// answer is unusable, since a binary is also a library here (the scaffold gives it both).
pub async fn choose_kind(planner: &crate::llm::Client, task: &str) -> String {
    let schema = quench_serde::json!({
        "type": "object",
        "properties": { "kind": { "type": "string", "enum": ["bin", "lib"] } },
        "required": ["kind"],
        "additionalProperties": false
    });
    let system = "Decide what kind of Rust project a task asks for. `bin`: the task describes something users run (a \
command-line program, a tool, a game, a server). `lib`: it describes functions, types or an API to be used by other code, \
with no program to run. Answer with the kind only.";
    let messages = [
        crate::llm::Message::system(system),
        crate::llm::Message::user(task.to_string()),
    ];
    match planner.chat(&messages, Some(("kind", &schema))).await {
        Ok(reply) => quench_serde::json::from_str::<quench_serde::Value>(&reply.text)
            .ok()
            .and_then(|v| v["kind"].as_str().map(str::to_string))
            .filter(|k| k == "bin" || k == "lib")
            .unwrap_or_else(|| "bin".to_string()),
        Err(_) => "bin".to_string(),
    }
}
