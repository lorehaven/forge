use wordfreq::word_freq;

fn v(items: &[(&str, usize)]) -> Vec<(String, usize)> {
    items.iter().map(|(w, c)| (w.to_string(), *c)).collect()
}

#[test]
fn counts_and_orders() {
    assert_eq!(word_freq("the cat the dog The end"), v(&[("the", 3), ("cat", 1), ("dog", 1), ("end", 1)]));
    assert_eq!(word_freq("b a c"), v(&[("a", 1), ("b", 1), ("c", 1)]));
    assert_eq!(word_freq("x y y z z z"), v(&[("z", 3), ("y", 2), ("x", 1)]));
}

#[test]
fn punctuation_and_digits() {
    assert_eq!(word_freq("Hello, world! Hello."), v(&[("hello", 2), ("world", 1)]));
    assert_eq!(word_freq("a1 b2 a1"), v(&[("a1", 2), ("b2", 1)]));
    assert_eq!(word_freq("don't stop"), v(&[("don", 1), ("stop", 1), ("t", 1)]));
    assert_eq!(word_freq("one-two\nthree\tone"), v(&[("one", 2), ("three", 1), ("two", 1)]));
}

#[test]
fn empty() {
    assert!(word_freq("").is_empty());
    assert!(word_freq("  ,.;! ").is_empty());
}
