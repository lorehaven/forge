use calc::eval;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn arithmetic() {
    assert!(close(eval("1+2*3").unwrap(), 7.0));
    assert!(close(eval("(1+2)*3").unwrap(), 9.0));
    assert!(close(eval("10 / 4").unwrap(), 2.5));
    assert!(close(eval("1.5 + 1.5").unwrap(), 3.0));
    assert!(close(eval("  7  ").unwrap(), 7.0));
    assert!(close(eval("2 * (3 + (4 - 1)) / 3").unwrap(), 4.0));
    assert!(close(eval("8 - 3 - 2").unwrap(), 3.0));
    assert!(close(eval("100 / 10 / 5").unwrap(), 2.0));
    assert!(close(eval(".5 + .25").unwrap(), 0.75));
}

#[test]
fn unary_minus() {
    assert!(close(eval("-4 + 10").unwrap(), 6.0));
    assert!(close(eval("2 * -3").unwrap(), -6.0));
    assert!(close(eval("-(1 + 2)").unwrap(), -3.0));
    assert!(close(eval("3 - -2").unwrap(), 5.0));
}

#[test]
fn errors() {
    for bad in ["1/0", "", "   ", "2 +", "(1", "1)", "1 + a", "1 2", "*3", "()", "2 / (1 - 1)"] {
        assert!(eval(bad).is_err(), "{bad:?} should be an error");
    }
}
