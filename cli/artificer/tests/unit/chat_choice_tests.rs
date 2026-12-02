//! Tests of `artificer::chat_choice`.

use artificer::chat::{Choice, Question};
use quench_cli::keys::{KeyCode, KeyEvent};

use artificer::chat_choice::*;
fn press(code: KeyCode) -> KeyEvent {
    KeyEvent::from(code)
}

fn question(text: &str, labels: &[&str], multi: bool) -> Question {
    Question {
        header: "Scope".into(),
        question: text.into(),
        options: labels
            .iter()
            .map(|l| Choice {
                label: l.to_string(),
                description: format!("about {l}"),
            })
            .collect(),
        multi,
    }
}

#[quench_test::test]
fn arrows_and_enter_pick_an_option_and_the_recommended_marker_is_dropped() {
    let mut p = Picker::new(vec![question(
        "Which?",
        &["Full (Recommended)", "Subset"],
        false,
    )]);
    assert!(matches!(p.key(press(KeyCode::Down)), Outcome::Open));
    assert!(matches!(p.key(press(KeyCode::Up)), Outcome::Open));
    match p.key(press(KeyCode::Enter)) {
        Outcome::Done(a) => assert_eq!(a, vec![("Which?".to_string(), "Full".to_string())]),
        _ => panic!("expected an answer"),
    }
}

#[quench_test::test]
fn several_questions_are_asked_in_turn_and_a_free_answer_is_taken_as_typed() {
    let mut p = Picker::new(vec![
        question("One?", &["a", "b"], false),
        question("Two?", &["c", "d"], false),
    ]);
    assert!(
        matches!(p.key(press(KeyCode::Char('2'))), Outcome::Open),
        "digit picks and moves on"
    );
    // the free-text row is after the options
    p.key(press(KeyCode::Down));
    p.key(press(KeyCode::Down));
    assert!(matches!(p.key(press(KeyCode::Enter)), Outcome::Open));
    for c in "mine".chars() {
        p.key(press(KeyCode::Char(c)));
    }
    match p.key(press(KeyCode::Enter)) {
        Outcome::Done(a) => assert_eq!(
            a,
            vec![
                ("One?".to_string(), "b".to_string()),
                ("Two?".to_string(), "mine".to_string())
            ]
        ),
        _ => panic!("expected both answers"),
    }
}

#[quench_test::test]
fn several_choice_questions_collect_the_ticked_options() {
    let mut p = Picker::new(vec![question("Flags?", &["-l", "-w", "-c"], true)]);
    p.key(press(KeyCode::Char('1')));
    p.key(press(KeyCode::Char('3')));
    match p.key(press(KeyCode::Enter)) {
        Outcome::Done(a) => assert_eq!(a[0].1, "-l, -c"),
        _ => panic!(),
    }
}

#[quench_test::test]
fn a_confirmation_starts_on_no_and_escape_means_no() {
    let mut p = Picker::confirmation("Continue? [y/N]");
    assert_eq!(p.questions[0].question, "Continue?");
    match p.key(press(KeyCode::Enter)) {
        Outcome::Done(a) => assert_eq!(a[0].1, "No", "Enter alone must not allow anything"),
        _ => panic!(),
    }
    let mut p = Picker::confirmation("Go? [y/N]");
    match p.key(press(KeyCode::Char('y'))) {
        Outcome::Done(a) => assert_eq!(a[0].1, "Yes"),
        _ => panic!(),
    }
    let mut p = Picker::confirmation("Go? [y/N]");
    assert!(matches!(p.key(press(KeyCode::Esc)), Outcome::Cancelled));
}

#[quench_test::test]
fn the_rows_show_the_cursor_the_descriptions_and_fit_the_width() {
    let p = Picker::new(vec![question(
        "Which one do you want to build today?",
        &["Full", "Subset"],
        false,
    )]);
    let rows = p.rows(30);
    assert_eq!(rows[0], PickRow::Head("Scope".into()));
    assert!(
        rows.iter().any(|r| *r
            == PickRow::Option {
                on: true,
                text: "1. Full".into()
            }),
        "{rows:?}"
    );
    assert!(rows.iter().any(|r| *r
        == PickRow::Option {
            on: false,
            text: "2. Subset".into()
        }));
    assert!(
        rows.iter()
            .any(|r| matches!(r, PickRow::Description(d) if d == "about Subset"))
    );
    assert!(rows.iter().any(
        |r| matches!(r, PickRow::Option { text, .. } if text.contains("3. Type something else"))
    ));
    assert!(matches!(rows.last(), Some(PickRow::Hint(h)) if h[0].0 == "↑/↓"));
    for r in &rows {
        if let PickRow::Question(t) | PickRow::Description(t) = r {
            assert!(t.chars().count() <= 30, "{t}");
        }
    }
    // a confirmation says so, with its own keys
    let c = Picker::confirmation("Go? [y/N]");
    assert!(c.is_confirmation());
    assert!(matches!(c.rows(40).last(), Some(PickRow::Hint(h)) if h.iter().any(|k| k.0 == "y/n")));
}
