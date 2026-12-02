use fizzbuzz::*;

#[test]
fn single_values() {
    assert_eq!(fizzbuzz(1), "1");
    assert_eq!(fizzbuzz(3), "Fizz");
    assert_eq!(fizzbuzz(5), "Buzz");
    assert_eq!(fizzbuzz(14), "14");
    assert_eq!(fizzbuzz(15), "FizzBuzz");
    assert_eq!(fizzbuzz(30), "FizzBuzz");
    assert_eq!(fizzbuzz(98), "98");
}

/// Values chosen to catch special-casing of the obvious examples.
#[test]
fn the_rule_holds_across_a_wide_range() {
    assert_eq!(fizzbuzz(100), "Buzz");
    assert_eq!(fizzbuzz(99), "Fizz");
    assert_eq!(fizzbuzz(45), "FizzBuzz");
    assert_eq!(fizzbuzz(7), "7");
    assert_eq!(fizzbuzz(60), "FizzBuzz");
    assert_eq!(fizzbuzz(1000), "Buzz");
    assert_eq!(fizzbuzz(1001), "1001");
    for n in 1..=300u32 {
        let want = match (n % 3, n % 5) {
            (0, 0) => "FizzBuzz".to_string(),
            (0, _) => "Fizz".to_string(),
            (_, 0) => "Buzz".to_string(),
            _ => n.to_string(),
        };
        assert_eq!(fizzbuzz(n), want, "n = {n}");
    }
}

#[test]
fn ranges() {
    assert_eq!(fizzbuzz_up_to(5), vec!["1", "2", "Fizz", "4", "Buzz"]);
    assert!(fizzbuzz_up_to(0).is_empty());
    let v = fizzbuzz_up_to(15);
    assert_eq!(v.len(), 15);
    assert_eq!(v[14], "FizzBuzz");
}
