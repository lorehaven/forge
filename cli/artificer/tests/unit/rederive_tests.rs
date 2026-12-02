//! Tests of `artificer::rederive`.

use artificer::rederive::*;

const FILE: &str = "use demo::*;\n\n// double(4) is 8\n#[test]\nfn t() {\n    assert_eq!(double(4), 8);\n    assert_eq!(Some(\"a, (b\".to_string()), name(), \"message {}\", 1);\n    assert_eq!(parse(\"x\"), Ok(vec![\"x\"]));\n    assert_eq!(double(2), double(1) * 2);\n    assert!(double(1) == 2);\n}\n";

#[quench_test::test]
fn literal_expectations_are_found_and_masked() {
    let found = slots(FILE);
    let values: Vec<&str> = found.iter().map(|s| s.value.as_str()).collect();
    assert_eq!(
        values,
        ["8", "Some(\"a, (b\".to_string())", "Ok(vec![\"x\"])"]
    );
    let hidden = masked(FILE, &found);
    assert!(
        hidden.contains("assert_eq!(double(4), ANSWER_1);"),
        "{hidden}"
    );
    assert!(hidden.contains("assert_eq!(ANSWER_2, name()"));
    assert!(hidden.contains("assert_eq!(parse(\"x\"), ANSWER_3);"));
    assert!(!hidden.contains("double(4) is 8"), "comments give it away");
}

#[quench_test::test]
fn spellings_of_one_value_agree() {
    for (a, b) in [
        ("8", "8"),
        ("Some(\"a b\".to_string())", "Some( String::from(\"a b\") )"),
        ("vec![1, 2,]", "vec![1,2]"),
        ("2.0", "2f64"),
        ("1_000", "1000"),
    ] {
        assert!(same(a, b), "{a} / {b}");
    }
    for (a, b) in [
        ("8", "9"),
        ("\"a b\"", "\"ab\""),
        ("None", "Some(0)"),
        ("0.1", "0.2"),
    ] {
        assert!(!same(a, b), "{a} / {b}");
    }
}
