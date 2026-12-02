use kvconf::Config;

#[test]
fn sections_keys_and_comments() {
    let c = Config::parse("top = 1\r\n# c\r\n; c\r\n\r\n  [ a ]  \r\n k = v # not a comment \r\n[b]\r\nk=x=y\r\ne =\r\n[a]\r\nk2 = 2\r\n").unwrap();
    assert_eq!(c.get("", "top"), Some("1"));
    assert_eq!(c.get("a", "k"), Some("v # not a comment"));
    assert_eq!(c.get("a", "k2"), Some("2"));
    assert_eq!(c.get("b", "k"), Some("x=y"));
    assert_eq!(c.get("b", "e"), Some(""));
    assert_eq!(c.get("b", "nope"), None);
    assert_eq!(c.get("nope", "k"), None);
    assert_eq!(c.sections(), vec!["a", "b"]);
}

#[test]
fn later_wins_and_empty_input() {
    let c = Config::parse("k=1\nk=2\n").unwrap();
    assert_eq!(c.get("", "k"), Some("2"));
    assert!(c.sections().is_empty());
    assert_eq!(Config::parse("").unwrap().get("", "k"), None);
}

#[test]
fn quoted_values() {
    let c = Config::parse("a = \"  x  \"\nb = \"say \\\"hi\\\"\"\nc = \"back\\\\slash\"\nd = \"\"\ne = say \"hi\"\n").unwrap();
    assert_eq!(c.get("", "a"), Some("  x  "));
    assert_eq!(c.get("", "b"), Some("say \"hi\""));
    assert_eq!(c.get("", "c"), Some("back\\slash"));
    assert_eq!(c.get("", "d"), Some(""));
    assert_eq!(c.get("", "e"), Some("say \"hi\""));
}

#[test]
fn errors_carry_the_line() {
    for (text, line) in [("a=1\n[]\n", 2), ("[ ]\n", 1), ("\n\nnonsense\n", 3), ("= v\n", 1), ("a=1\nb = \"open\n", 2), ("b = \"x\" y\n", 1), ("[open\n", 1), ("# ok\n\"\n", 2)] {
        let e = Config::parse(text).expect_err(text);
        assert_eq!(e.line, line, "{text:?}: {}", e.message);
    }
}
