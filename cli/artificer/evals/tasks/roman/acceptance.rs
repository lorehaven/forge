use roman::*;

#[test]
fn to_roman_values() {
    assert_eq!(to_roman(1).as_deref(), Some("I"));
    assert_eq!(to_roman(4).as_deref(), Some("IV"));
    assert_eq!(to_roman(9).as_deref(), Some("IX"));
    assert_eq!(to_roman(58).as_deref(), Some("LVIII"));
    assert_eq!(to_roman(1994).as_deref(), Some("MCMXCIV"));
    assert_eq!(to_roman(2024).as_deref(), Some("MMXXIV"));
    assert_eq!(to_roman(3999).as_deref(), Some("MMMCMXCIX"));
    assert_eq!(to_roman(0), None);
    assert_eq!(to_roman(4000), None);
}

#[test]
fn from_roman_values() {
    assert_eq!(from_roman("MCMXCIV"), Some(1994));
    assert_eq!(from_roman("IV"), Some(4));
    assert_eq!(from_roman("XLII"), Some(42));
    assert_eq!(from_roman("MMMCMXCIX"), Some(3999));
}

#[test]
fn from_roman_rejects_non_canonical() {
    for bad in ["", "IIII", "VX", "IC", "IIX", "MMMM", "iv", "ABC", "XXXX", "VV", "IL"] {
        assert_eq!(from_roman(bad), None, "{bad:?}");
    }
}

#[test]
fn round_trip() {
    for n in 1..=3999 {
        let r = to_roman(n).unwrap();
        assert_eq!(from_roman(&r), Some(n), "{n} -> {r}");
    }
}
