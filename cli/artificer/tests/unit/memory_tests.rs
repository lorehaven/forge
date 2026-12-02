//! Tests of `artificer::memory`.

use artificer::memory::*;

#[quench_test::test]
fn extracts_error_codes() {
    assert_eq!(
        error_codes("error[E0499]: cannot borrow\nerror[E0382] and E0499 again; XE0001"),
        vec!["E0382", "E0499"]
    );
}

#[quench_test::test]
fn recall_prefers_tagged_and_overlapping_entries_and_ignores_the_rest() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let store = Store::open(dir.path(), "proj");
    assert!(
        store
            .add(
                "lesson",
                "Swap two elements of one Vec with v.swap(i, j), not mem::swap on two borrows.",
                vec!["E0499".into()]
            )
            .unwrap()
    );
    assert!(
        store
            .add(
                "note",
                "Prefer the standard library over extra crates for parsing numbers.",
                vec![]
            )
            .unwrap()
    );
    assert!(
        store
            .add(
                "lesson",
                "Unrelated note about database migrations.",
                vec![]
            )
            .unwrap()
    );
    assert!(
        !store
            .add(
                "lesson",
                "Unrelated note about database migrations.",
                vec![]
            )
            .unwrap(),
        "duplicates are not stored twice"
    );

    let hits = store.recall(
        "error[E0499]: cannot borrow `m` as mutable more than once",
        3,
    );
    assert_eq!(hits.len(), 1);
    assert!(hits[0].contains("v.swap"));
    let hits = store.recall("write a parser for numbers using the standard library", 3);
    assert_eq!(hits.len(), 1);
    assert!(hits[0].contains("standard library"));
    assert!(store.recall("completely different topic", 3).is_empty());
}

#[quench_test::test]
fn global_lessons_reach_other_projects() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let a = Memory::open(dir.path(), "alpha");
    a.learn(
        "Use slice.swap(i, j) instead of mem::swap on two indexes of one slice.",
        vec!["E0499".into()],
    )
    .unwrap();
    a.project
        .add(
            "note",
            "alpha prefers anyhow for errors in the binary",
            vec![],
        )
        .unwrap();
    let b = Memory::open(dir.path(), "beta");
    let hits = b.recall("error[E0499]: cannot borrow as mutable more than once", 3);
    assert_eq!(hits.len(), 1);
    assert!(hits[0].contains("slice.swap"));
    assert!(
        b.recall("anyhow errors binary", 3).is_empty(),
        "project notes stay in their project"
    );
    assert_eq!(a.recall("anyhow for errors in the binary", 3).len(), 1);
}

#[quench_test::test]
fn entries_can_be_removed_by_index() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let store = Store::open(dir.path(), "p/q");
    store.add("note", "first note here", vec![]).unwrap();
    store.add("note", "second note here", vec![]).unwrap();
    assert_eq!(store.remove(0).unwrap().unwrap().text, "first note here");
    assert_eq!(store.entries().len(), 1);
    assert!(store.remove(5).unwrap().is_none());
}
