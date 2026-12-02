//! Tests of `artificer::session`.

use artificer::session::*;

#[quench_test::test]
fn a_time_is_written_as_utc_date_and_clock() {
    assert_eq!(stamp(0), "19700101-000000");
    assert_eq!(stamp(1_700_000_000), "20231114-221320");
    assert_eq!(stamp(951_782_400), "20000229-000000", "a leap day");
}

#[quench_test::test]
fn a_session_is_written_read_and_found_again() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let s = Session::create(dir.path()).unwrap();
    s.append("user", "build me a parser");
    s.append("assistant", "done");
    let again = Session::open(dir.path(), &s.id[..8]).unwrap();
    assert_eq!(again.id, s.id);
    let items = again.items();
    assert_eq!(items.len(), 2);
    assert_eq!(
        (items[0].role.as_str(), items[1].text.as_str()),
        ("user", "done")
    );
    assert_eq!(Session::latest(dir.path()).unwrap().id, s.id);
    assert_eq!(
        std::fs::read_to_string(dir.path().join(DIR).join(".gitignore")).unwrap(),
        "*\n"
    );
}

#[quench_test::test]
fn sessions_started_in_the_same_second_get_different_names() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let a = Session::create(dir.path()).unwrap();
    let b = Session::create(dir.path()).unwrap();
    assert_ne!(a.id, b.id);
    assert!(
        Session::latest(dir.path()).is_none(),
        "nothing was said in either"
    );
    b.append("user", "x");
    assert_eq!(
        Session::latest(dir.path()).unwrap().id,
        b.id,
        "the newer one with something in it"
    );
    a.discard_if_empty();
    b.discard_if_empty();
    assert_eq!(list(dir.path()).len(), 1);
    assert!(
        !sessions_dir(dir.path())
            .join(format!("{}.jsonl", a.id))
            .exists(),
        "the empty one is gone"
    );
}

#[quench_test::test]
fn an_unknown_or_ambiguous_session_is_an_error() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    assert!(Session::latest(dir.path()).is_none());
    assert!(Session::open(dir.path(), "x").is_err());
    let a = Session::create(dir.path()).unwrap();
    let _b = Session::create(dir.path()).unwrap();
    let e = Session::open(dir.path(), &a.id[..4])
        .unwrap_err()
        .to_string();
    assert!(e.contains("fits 2 sessions"), "{e}");
}

#[quench_test::test]
fn the_listing_shows_sessions_with_something_in_them_newest_first() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let empty = Session::create(dir.path()).unwrap();
    let a = Session::create(dir.path()).unwrap();
    a.append("user", "first question\nmore");
    a.append("user", "second");
    let b = Session::create(dir.path()).unwrap();
    b.append("user", "other");
    let listed = list(dir.path());
    assert_eq!(listed.len(), 2, "{empty:?} holds nothing");
    assert_eq!(listed[0].id, b.id);
    assert_eq!(
        (listed[1].first.as_str(), listed[1].turns),
        ("first question", 2)
    );
}

#[quench_test::test]
fn notes_are_kept_per_scope_listed_and_removed_by_number() {
    let (work, home) = (
        quench_core::tmp::TempDir::new().unwrap(),
        quench_core::tmp::TempDir::new().unwrap(),
    );
    let p = Places {
        root: work.path().to_path_buf(),
        global: Some(home.path().to_path_buf()),
    };
    assert!(p.add(Scope::Project, "uses  tabs").unwrap());
    assert!(!p.add(Scope::Project, "uses tabs").unwrap(), "no duplicate");
    assert!(p.add(Scope::Project, "tests live in tests/").unwrap());
    assert!(p.add(Scope::Global, "answers in English").unwrap());
    assert_eq!(
        p.notes(Scope::Project),
        ["uses tabs", "tests live in tests/"]
    );
    assert_eq!(p.notes(Scope::Global), ["answers in English"]);
    let prompt = p.for_prompt();
    assert!(
        prompt.contains("every project:\n- answers in English"),
        "{prompt}"
    );
    assert!(
        prompt.contains("this directory:\n- uses tabs\n- tests live in tests/"),
        "{prompt}"
    );
    assert_eq!(
        p.remove(Scope::Project, 1).unwrap().as_deref(),
        Some("uses tabs")
    );
    assert_eq!(p.remove(Scope::Project, 5).unwrap(), None);
    assert_eq!(p.notes(Scope::Project), ["tests live in tests/"]);
    assert!(home.path().join("notes.md").exists());
    // a hand-edited file with prose around the list still works
    std::fs::write(
        work.path().join(DIR).join("notes.md"),
        "# Notes\n\nSome words.\n- a\n- b\n",
    )
    .unwrap();
    assert_eq!(p.notes(Scope::Project), ["a", "b"]);
    // without a home there are no global notes, and adding one says why
    let none = Places {
        root: work.path().to_path_buf(),
        global: None,
    };
    assert!(none.notes(Scope::Global).is_empty());
    assert!(none.add(Scope::Global, "x").is_err());
}
