use intervals::IntervalSet;

fn set(r: &[(i64, i64)]) -> IntervalSet {
    let mut s = IntervalSet::new();
    for &(a, b) in r {
        s.insert(a, b);
    }
    s
}

#[test]
fn inserting_merges_overlap_and_touch() {
    assert_eq!(set(&[(5, 8), (1, 3), (3, 5)]).intervals(), vec![(1, 8)]);
    assert_eq!(set(&[(1, 3), (4, 6)]).intervals(), vec![(1, 3), (4, 6)]);
    assert_eq!(set(&[(1, 10), (3, 4)]).intervals(), vec![(1, 10)]);
    assert_eq!(set(&[(1, 2), (5, 6), (9, 10), (0, 20)]).intervals(), vec![(0, 20)]);
    assert_eq!(set(&[(3, 3), (5, 1)]).intervals(), vec![]);
}

#[test]
fn removing_splits_and_trims() {
    let mut s = set(&[(0, 10), (20, 30)]);
    s.remove(3, 5);
    assert_eq!(s.intervals(), vec![(0, 3), (5, 10), (20, 30)]);
    s.remove(8, 25);
    assert_eq!(s.intervals(), vec![(0, 3), (5, 8), (25, 30)]);
    s.remove(9, 2);
    s.remove(4, 4);
    assert_eq!(s.intervals(), vec![(0, 3), (5, 8), (25, 30)]);
    s.remove(-100, 100);
    assert_eq!(s, IntervalSet::new());
}

#[test]
fn queries() {
    let s = set(&[(0, 3), (5, 8)]);
    assert!(s.contains(0) && s.contains(2) && !s.contains(3) && !s.contains(4) && s.contains(5) && !s.contains(8));
    assert_eq!(s.total_length(), 6);
    assert_eq!(set(&[(i64::MIN, i64::MAX)]).total_length(), u64::MAX);
    assert_eq!(s.gaps(-2, 10), vec![(-2, 0), (3, 5), (8, 10)]);
    assert_eq!(s.gaps(1, 2), vec![]);
    assert_eq!(s.gaps(2, 6), vec![(3, 5)]);
    assert_eq!(s.gaps(6, 2), vec![]);
    assert_eq!(IntervalSet::new().gaps(1, 4), vec![(1, 4)]);
}

#[test]
fn parsing_lists() {
    let s = IntervalSet::from_str_list(" 1-5, 8 ,10-12,6 ").unwrap();
    assert_eq!(s.intervals(), vec![(1, 7), (8, 9), (10, 13)]);
    assert_eq!(IntervalSet::from_str_list("").unwrap(), IntervalSet::new());
    assert_eq!(IntervalSet::from_str_list("4-4").unwrap().intervals(), vec![(4, 5)]);
    for bad in ["5-1", "1,,2", "a", "1-", "-3", "1-2-3", "1,"] {
        assert!(IntervalSet::from_str_list(bad).is_err(), "{bad:?}");
    }
}
