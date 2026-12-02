//! What a plan does that deserves a question before it runs.
//!
//! Editing source files of the project is the normal case and
//! is never asked about; the rest is: touching anything that can run code outside the build (`build.rs`, scripts),
//! changing the dependencies, working outside `src/` and `tests/`, and wording that says something existing is removed,
//! renamed or replaced (a breaking change).

use crate::plan::{Plan, Step};

/// One reason to ask, in words for the person.
pub type Reason = String;

const BREAKING_WORDS: [&str; 9] = [
    "remove",
    "delete",
    "rename",
    "replace the existing",
    "drop ",
    "breaking",
    "no longer",
    "deprecate",
    "rewrite the",
];

fn is_ordinary(path: &str) -> bool {
    path.starts_with("src/")
        || path.starts_with("tests/")
        || path == "README.md"
        || path.starts_with("examples/")
}

/// Reasons to ask before running `plan` in a project that already has `existing` files (empty for a fresh project).
#[must_use]
pub fn assess(plan: &Plan, existing: &[String]) -> Vec<Reason> {
    let mut reasons = Vec::new();
    for step in &plan.steps {
        for file in &step.files {
            match file.as_str() {
                "Cargo.toml" => reasons.push(format!(
                    "step \"{}\" edits Cargo.toml (dependencies and build settings)",
                    step.title
                )),
                f if f == "build.rs" || f.ends_with("/build.rs") => reasons.push(format!(
                    "step \"{}\" writes {f}, which cargo runs during every build",
                    step.title
                )),
                f if !is_ordinary(f) && f != "Cargo.toml" => reasons.push(format!(
                    "step \"{}\" touches {f}, outside src/ and tests/",
                    step.title
                )),
                _ => {}
            }
        }
        if touches_existing(step, existing) && breaking_wording(step) {
            reasons.push(format!(
                "step \"{}\" looks like a breaking change to existing code: {}",
                step.title,
                first_sentence(&step.instructions)
            ));
        }
    }
    reasons.dedup();
    reasons
}

fn touches_existing(step: &Step, existing: &[String]) -> bool {
    step.files.iter().any(|f| existing.iter().any(|e| e == f))
}

fn breaking_wording(step: &Step) -> bool {
    // Sentences that forbid or protect ("Do not modify or remove the existing function", "keep the old behaviour") are the
    // opposite of a breaking change; only the others are searched for the breaking words.
    const PROTECTIVE: [&str; 9] = [
        "not ",
        "n't",
        "never",
        "without",
        "keep",
        "preserve",
        "unchanged",
        "intact",
        "retain",
    ];
    let text = format!("{}. {}", step.title, step.instructions).to_lowercase();
    text.split(['.', '\n', ';'])
        .filter(|sentence| !PROTECTIVE.iter().any(|p| sentence.contains(p)))
        .any(|sentence| BREAKING_WORDS.iter().any(|w| sentence.contains(w)))
}

fn first_sentence(text: &str) -> String {
    let s = text.split(['.', '\n']).next().unwrap_or("").trim();
    if s.chars().count() > 140 {
        s.chars().take(140).collect::<String>() + "..."
    } else {
        s.to_string()
    }
}
