//! Tests of `artificer::risk`.

use artificer::plan::{Plan, Step};

use artificer::risk::*;

fn step(title: &str, files: &[&str], instructions: &str) -> Step {
    Step {
        title: title.into(),
        files: files.iter().map(std::string::ToString::to_string).collect(),
        context_files: vec![],
        instructions: instructions.into(),
        behaviors: vec![],
        public_api: vec![],
        size_estimate: 10,
    }
}

fn plan(steps: Vec<Step>) -> Plan {
    Plan {
        summary: "s".into(),
        steps,
        folded: Vec::new(),
    }
}

fn existing() -> Vec<String> {
    vec![
        "Cargo.toml".into(),
        "src/lib.rs".into(),
        "src/shapes.rs".into(),
    ]
}

#[quench_test::test]
fn ordinary_source_edits_are_never_asked_about() {
    let p = plan(vec![
        step("Add perimeter", &["src/lib.rs"], "Add a perimeter method."),
        step(
            "Add module",
            &["src/new.rs", "src/lib.rs"],
            "Create the module.",
        ),
    ]);
    assert!(assess(&p, &existing()).is_empty());
}

#[quench_test::test]
fn dependencies_build_scripts_and_outside_files_are_asked_about() {
    let p = plan(vec![
        step("Use a crate", &["Cargo.toml", "src/lib.rs"], "Add serde."),
        step(
            "Generate code",
            &["build.rs"],
            "Generate tables at build time.",
        ),
        step("Install hook", &["scripts/install.sh"], "A script."),
    ]);
    let reasons = assess(&p, &existing());
    assert_eq!(reasons.len(), 3, "{reasons:?}");
    assert!(
        reasons[0].contains("Cargo.toml")
            && reasons[1].contains("build.rs")
            && reasons[2].contains("scripts/install.sh")
    );
}

#[quench_test::test]
fn a_sentence_that_forbids_removal_is_not_a_breaking_change() {
    // from a real chat session: adding a function, and telling the worker to leave the old one alone
    let adding = step(
        "Add longest_word function to wordcount library",
        &["src/lib.rs"],
        "Add a new public function `longest_word` to src/lib.rs. Return the longest word. Do not modify or remove the existing `count_words` function.",
    );
    assert!(assess(&plan(vec![adding]), &existing()).is_empty());
    let keeping = step(
        "Add flag",
        &["src/lib.rs"],
        "Add a flag. Keep the old behaviour; never rename existing items.",
    );
    assert!(assess(&plan(vec![keeping]), &existing()).is_empty());
    // while a plain statement of removal still is one
    let removing = step(
        "Clean up",
        &["src/lib.rs"],
        "Remove the count_words function and callers.",
    );
    assert_eq!(assess(&plan(vec![removing]), &existing()).len(), 1);
}

#[quench_test::test]
fn breaking_wording_counts_only_for_existing_files() {
    let removing = step(
        "Remove the old area function",
        &["src/shapes.rs"],
        "Delete area() and replace it with area_of(). Callers change.",
    );
    let reasons = assess(&plan(vec![removing]), &existing());
    assert_eq!(reasons.len(), 1);
    assert!(reasons[0].contains("breaking change") && reasons[0].contains("Delete area()"));
    // the same words about a file that does not exist yet are just a new file
    let fresh = step(
        "Remove duplicates helper",
        &["src/new_helper.rs"],
        "Write a helper that removes duplicates from a list.",
    );
    assert!(assess(&plan(vec![fresh]), &existing()).is_empty());
}
