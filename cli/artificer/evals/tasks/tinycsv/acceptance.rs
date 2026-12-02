use tinycsv::{Stats, column_stats, parse};

fn rows(r: &[&[&str]]) -> Vec<Vec<String>> {
    r.iter().map(|row| row.iter().map(|c| c.to_string()).collect()).collect()
}

#[test]
fn plain_records() {
    assert_eq!(parse("a,b,c\n1,2,3\n").unwrap(), rows(&[&["a", "b", "c"], &["1", "2", "3"]]));
    assert_eq!(parse("a,b\r\n1,2").unwrap(), rows(&[&["a", "b"], &["1", "2"]]));
    assert_eq!(parse("x,,z\n").unwrap(), rows(&[&["x", "", "z"]]));
    assert_eq!(parse("one\n").unwrap(), rows(&[&["one"]]));
}

#[test]
fn empty_input_and_lines() {
    assert!(parse("").unwrap().is_empty());
    assert_eq!(parse("a\n\nb\n").unwrap(), rows(&[&["a"], &[""], &["b"]]));
}

#[test]
fn quoted_fields() {
    assert_eq!(parse("\"a,b\",c\n").unwrap(), rows(&[&["a,b", "c"]]));
    assert_eq!(parse("\"say \"\"hi\"\"\",x").unwrap(), rows(&[&["say \"hi\"", "x"]]));
    assert_eq!(parse("\"line1\nline2\",z\n").unwrap(), rows(&[&["line1\nline2", "z"]]));
    assert_eq!(parse("\"\",\"\"\n").unwrap(), rows(&[&["", ""]]));
}

#[test]
fn malformed_input_is_an_error() {
    for bad in ["a\"b,c\n", "\"open,c\n", "\"a\"b,c\n", "\"a\" ,c\n"] {
        assert!(parse(bad).is_err(), "{bad:?} should be an error");
    }
}

#[test]
fn column_statistics() {
    let data = parse("name,score\nann,10\nbob,2.5\ncy,abc\ndee,7.5\n").unwrap();
    assert_eq!(column_stats(&data, 1), Some(Stats { count: 3, min: 2.5, max: 10.0, mean: 20.0 / 3.0 }));
    assert_eq!(column_stats(&data, 0), None);
    assert_eq!(column_stats(&data, 5), None);
    let ragged = rows(&[&["1"], &["2", "4"], &["3", "8"]]);
    assert_eq!(column_stats(&ragged, 1), Some(Stats { count: 2, min: 4.0, max: 8.0, mean: 6.0 }));
}
