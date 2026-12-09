use folio_core::schedule::*;

fn run(grades: &[Grade]) -> State {
    grades.iter().fold(State::new_card(), |s, g| review(s, *g))
}

#[quench_test::test]
fn grades_round_trip_through_their_numbers() {
    for n in 0..4 {
        assert_eq!(Grade::of(n).unwrap().number(), n);
    }
    assert_eq!(Grade::of(4), None);
}

#[quench_test::test]
fn good_answers_stretch_the_interval() {
    let first = run(&[Grade::Good]);
    assert_eq!((first.interval, first.reps), (1, 1));
    let second = run(&[Grade::Good, Grade::Good]);
    assert_eq!(second.interval, 3);
    let third = run(&[Grade::Good, Grade::Good, Grade::Good]);
    assert_eq!(third.interval, 8, "3 days at ease 2.5");
    assert!((third.ease - START_EASE).abs() < f32::EPSILON);
}

#[quench_test::test]
fn forgetting_starts_over_and_lowers_the_ease() {
    let s = run(&[Grade::Good, Grade::Good, Grade::Good, Grade::Again]);
    assert_eq!((s.interval, s.reps, s.lapses), (0, 0, 1));
    assert!(s.ease < START_EASE);
    let again = run(&[
        Grade::Good,
        Grade::Good,
        Grade::Good,
        Grade::Again,
        Grade::Good,
    ]);
    assert_eq!(again.interval, 1);
}

#[quench_test::test]
fn the_ease_never_falls_under_the_floor() {
    let mut s = State::new_card();
    for _ in 0..20 {
        s = review(s, Grade::Again);
    }
    assert!((s.ease - MIN_EASE).abs() < f32::EPSILON);
}

#[quench_test::test]
fn easy_grows_faster_than_good_and_hard_slower() {
    let base = run(&[Grade::Good, Grade::Good, Grade::Good]);
    let (hard, good, easy) = (
        review(base, Grade::Hard),
        review(base, Grade::Good),
        review(base, Grade::Easy),
    );
    assert!(hard.interval < good.interval && good.interval < easy.interval);
    assert!(hard.ease < base.ease && easy.ease > base.ease);
}

#[quench_test::test]
fn no_card_waits_more_than_a_year() {
    let mut s = State::new_card();
    for _ in 0..30 {
        s = review(s, Grade::Easy);
    }
    assert_eq!(s.interval, MAX_INTERVAL);
}

#[quench_test::test]
fn previews_label_the_buttons() {
    let s = State::new_card();
    assert_eq!(preview(s, Grade::Again), "10 min");
    assert_eq!(preview(s, Grade::Good), "1 d");
    let old = State {
        ease: 2.5,
        interval: 60,
        reps: 5,
        lapses: 0,
    };
    assert_eq!(preview(old, Grade::Good), "5 mo");
    assert!(mature(old) && !mature(s));
}
