use phone_signin_wire::{
    Decision, ENROL_CONTEXT, Link, SIGNIN_CONTEXT, enrol_message, is_token, signin_message,
    valid_name, valid_origin, valid_prefix,
};

#[quench_test::test]
fn the_signed_message_names_every_part_in_order() {
    let m = signin_message(
        "https://g.test",
        "dev",
        "chal",
        "nonce",
        Decision::Approve,
        "42",
    );
    assert_eq!(
        String::from_utf8(m).unwrap(),
        format!("{SIGNIN_CONTEXT}\nhttps://g.test\ndev\nchal\nnonce\napprove\n42")
    );
    let d = signin_message("https://g.test", "dev", "chal", "nonce", Decision::Deny, "");
    assert!(String::from_utf8(d).unwrap().ends_with("\ndeny\n"));
    assert_eq!(
        String::from_utf8(enrol_message("https://g.test", "code", "key")).unwrap(),
        format!("{ENROL_CONTEXT}\nhttps://g.test\ncode\nkey")
    );
}

#[quench_test::test]
fn identifiers_origins_and_names_are_checked() {
    assert!(is_token("abc-DEF_123"));
    for bad in ["", "a b", "a\nb", "a/b", &"x".repeat(129)] {
        assert!(!is_token(bad), "{bad:?}");
    }
    assert!(valid_origin("https://gate.example.com"));
    assert!(valid_origin("http://10.0.2.2:8080"));
    for bad in [
        "",
        "gate.example.com",
        "ftp://x",
        "https://",
        "https://x/y",
        "https://x?y",
        "https://x y",
        "https://x\nz",
        "https://u@x",
    ] {
        assert!(!valid_origin(bad), "{bad:?}");
    }
    assert!(valid_name("Pixel 8"));
    for bad in ["", "  ", "<b>", "a\nb", &"x".repeat(41)] {
        assert!(!valid_name(bad), "{bad:?}");
    }
}

#[quench_test::test]
fn links_round_trip_and_nothing_else_is_a_link() {
    let sign = Link::SignIn {
        origin: "https://gate.example.com:8443".into(),
        prefix: "/gatehouse".into(),
        challenge: "abc-DEF_1".into(),
    };
    assert_eq!(Link::parse(&sign.to_url()), Some(sign.clone()));
    assert_eq!(
        sign.to_url(),
        "forge-phone://signin?c=abc-DEF_1&o=https%3A%2F%2Fgate.example.com%3A8443&p=%2Fgatehouse"
    );
    let enrol = Link::Enrol {
        origin: "http://10.0.2.2:8080".into(),
        prefix: String::new(),
        code: "code_1".into(),
    };
    assert_eq!(Link::parse(&enrol.to_url()), Some(enrol));

    for bad in [
        "",
        "https://gate.example.com/ui/phone?c=abc",
        "forge-phone://signin",
        "forge-phone://signin?c=abc",
        "forge-phone://signin?o=https%3A%2F%2Fx.test",
        "forge-phone://signin?c=a%0Ab&o=https%3A%2F%2Fx.test&p=",
        "forge-phone://signin?c=abc&o=https%3A%2F%2Fx.test%2Fpath&p=",
        "forge-phone://signin?c=abc&o=javascript%3Aalert",
        "forge-phone://signin?c=abc&c=def&o=https%3A%2F%2Fx.test&p=",
        "forge-phone://signin?c=abc&o=https%3A%2F%2Fx.test&p=&extra=1",
        "forge-phone://enrol?c=abc&o=https%3A%2F%2Fx.test&p=",
        "forge-phone://signin?code=abc&o=https%3A%2F%2Fx.test&p=",
        "forge-phone://other?c=abc&o=https%3A%2F%2Fx.test&p=",
        "forge-phone://signin?c=abc&o=%zz",
    ] {
        assert_eq!(Link::parse(bad), None, "{bad:?}");
    }
}

#[quench_test::test]
fn a_prefix_is_a_plain_path_or_nothing() {
    for good in ["", "/gatehouse", "/a/b-c_d.e"] {
        assert!(valid_prefix(good), "{good:?}");
    }
    for bad in [
        "/",
        "gatehouse",
        "/gatehouse/",
        "/a//b",
        "/..",
        "/a/../b",
        "/a b",
        "/a?x",
        &format!("/{}", "x".repeat(70)),
    ] {
        assert!(!valid_prefix(bad), "{bad:?}");
    }
}

#[quench_test::test]
fn the_web_address_of_a_code_wraps_the_link_and_belongs_to_its_own_server() {
    for link in [
        Link::SignIn {
            origin: "https://ennor.example".into(),
            prefix: "/gatehouse".into(),
            challenge: "abc_DEF-1".into(),
        },
        Link::Enrol {
            origin: "http://10.0.2.2:8097".into(),
            prefix: String::new(),
            code: "ONE-TIME".into(),
        },
    ] {
        let web = link.to_web_url();
        assert!(web.starts_with("http"), "{web}");
        assert!(
            web.contains("/ui/phone/open?l=forge-phone%3A%2F%2F"),
            "{web}"
        );
        assert_eq!(Link::from_web_url(&web), Some(link.clone()), "{web}");
    }
    // The page of one server never carries another server's link.
    let web = "https://ennor.example/gatehouse/ui/phone/open?l=".to_string()
        + "forge-phone%3A%2F%2Fsignin%3Fc%3Dabc%26o%3Dhttps%253A%252F%252Fevil.example%26p%3D%252Fgatehouse";
    assert_eq!(Link::from_web_url(&web), None);
    assert_eq!(
        Link::from_web_url("https://x.test/ui/phone/open?l=nonsense"),
        None
    );
    assert_eq!(
        Link::from_web_url("https://x.test/other?l=forge-phone%3A%2F%2Fsignin"),
        None
    );
}
