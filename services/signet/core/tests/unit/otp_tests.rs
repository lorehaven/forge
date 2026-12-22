use signet_core::otp::{Account, MAX_ACCOUNTS, OtpRefusal, Vault};

const SECRET: &str = "JBSWY3DPEHPK3PXP";

fn uri(rest: &str) -> String {
    format!("otpauth://totp/{rest}")
}

#[quench_test::test]
fn the_codes_match_rfc_6238() {
    // RFC 6238 appendix B, with the secrets of each algorithm, at 59 seconds (the last digits are the 6-digit codes).
    let sha1 = Account::from_uri(&uri(
        "Test:a?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&digits=8",
    ))
    .unwrap();
    assert_eq!(sha1.code_at(59), "94287082");
    assert_eq!(sha1.code_at(1_111_111_109), "07081804");
    assert_eq!(sha1.code_at(20_000_000_000), "65353130");
    let sha256 = Account::from_uri(&uri(
        "Test:a?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZA&digits=8&algorithm=SHA256",
    ))
    .unwrap();
    assert_eq!(sha256.code_at(59), "46119246");
    let sha512 = Account::from_uri(&uri(
        "Test:a?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNA&digits=8&algorithm=SHA512",
    ))
    .unwrap();
    assert_eq!(sha512.code_at(59), "90693936");
}

#[quench_test::test]
fn six_digits_by_default_and_a_code_lives_thirty_seconds() {
    let a = Account::manual("Forge", "alice", SECRET).unwrap();
    assert_eq!(a.code_at(1_000_000_000).len(), 6);
    assert_eq!(a.code_at(30), a.code_at(59));
    assert_ne!(a.code_at(30), a.code_at(60));
    assert_eq!(a.remaining_at(60), 30);
    assert_eq!(a.remaining_at(89), 1);
    assert_eq!(a.period(), 30);
}

#[quench_test::test]
fn the_label_and_the_issuer_parameter_are_read_the_way_other_apps_do() {
    let a = Account::from_uri(&uri(&format!(
        "Forge%20Co:ola%40example.com?secret={SECRET}"
    )))
    .unwrap();
    assert_eq!(
        (a.issuer.as_str(), a.name.as_str()),
        ("Forge Co", "ola@example.com")
    );
    let b = Account::from_uri(&uri(&format!("Old:ola?secret={SECRET}&issuer=New+Name"))).unwrap();
    assert_eq!(b.issuer, "New Name");
    let c = Account::from_uri(&uri(&format!("ola?secret={SECRET}"))).unwrap();
    assert_eq!((c.issuer.as_str(), c.name.as_str()), ("ola", "ola"));
}

#[quench_test::test]
fn what_the_app_does_not_do_is_refused_not_guessed_at() {
    let bad = |u: String| Account::from_uri(&u).unwrap_err();
    assert_eq!(bad("https://example.com".into()), OtpRefusal::NotALink);
    assert_eq!(
        bad("otpauth://hotp/A:b?secret=JBSWY3DPEHPK3PXP&counter=1".into()),
        OtpRefusal::NotTotp
    );
    assert_eq!(
        bad("otpauth://other/A:b?secret=JBSWY3DPEHPK3PXP".into()),
        OtpRefusal::NotALink
    );
    assert_eq!(bad(uri("A:b")), OtpRefusal::BadSecret);
    assert_eq!(bad(uri("A:b?secret=!!!!")), OtpRefusal::BadSecret);
    assert_eq!(
        bad(uri("A:b?secret=MFRGG")),
        OtpRefusal::BadSecret,
        "too short"
    );
    assert_eq!(
        bad(uri(&format!("A:b?secret={SECRET}&digits=5"))),
        OtpRefusal::BadSetting
    );
    assert_eq!(
        bad(uri(&format!("A:b?secret={SECRET}&digits=9"))),
        OtpRefusal::BadSetting
    );
    assert_eq!(
        bad(uri(&format!("A:b?secret={SECRET}&digits=x"))),
        OtpRefusal::BadSetting
    );
    assert_eq!(
        bad(uri(&format!("A:b?secret={SECRET}&period=0"))),
        OtpRefusal::BadSetting
    );
    assert_eq!(
        bad(uri(&format!("A:b?secret={SECRET}&period=301"))),
        OtpRefusal::BadSetting
    );
    assert_eq!(
        bad(uri(&format!("A:b?secret={SECRET}&algorithm=MD5"))),
        OtpRefusal::BadSetting
    );
    assert_eq!(
        bad(uri(&format!("A:%zz?secret={SECRET}"))),
        OtpRefusal::BadName
    );
    assert_eq!(
        bad(uri(&format!("A:?secret={SECRET}"))),
        OtpRefusal::BadName
    );
    let long = "x".repeat(101);
    assert_eq!(
        bad(uri(&format!("A:{long}?secret={SECRET}"))),
        OtpRefusal::BadName
    );
}

#[quench_test::test]
fn a_secret_is_forgiven_for_the_way_people_copy_it() {
    let plain = Account::manual("Forge", "a", SECRET).unwrap();
    for text in [
        "jbswy3dp ehpk3pxp",
        "JBSW-Y3DP-EHPK-3PXP",
        "  jbswy3dpehpk3pxp==  ",
    ] {
        let a = Account::manual("Forge", "a", text).unwrap();
        assert_eq!(a.code_at(12345), plain.code_at(12345), "{text}");
    }
    assert_eq!(
        Account::manual("", "a", SECRET).unwrap_err(),
        OtpRefusal::BadName
    );
    assert_eq!(
        Account::manual("F", "a\nb", SECRET).unwrap_err(),
        OtpRefusal::BadName
    );
    let big = "A".repeat(120);
    assert_eq!(
        Account::manual("F", "a", &big).unwrap_err(),
        OtpRefusal::BadSecret
    );
}

#[quench_test::test]
fn the_secret_is_not_in_debug_output() {
    let a = Account::manual("Forge", "alice", SECRET).unwrap();
    assert!(!format!("{a:?}").contains(SECRET));
    assert!(!format!("{:?}", Vault::default()).contains(SECRET));
    let mut v = Vault::default();
    v.add(a).unwrap();
    assert!(!format!("{v:?}").contains(SECRET));
}

#[quench_test::test]
fn the_vault_adds_replaces_removes_and_is_bounded() {
    let mut v = Vault::default();
    let a = Account::manual("Forge", "alice", SECRET).unwrap();
    let id = a.id.clone();
    v.add(a).unwrap();
    // The same service and name again: the entry is replaced and keeps its id.
    v.add(Account::manual("Forge", "alice", "MFRGGZDFMZTWQ2LK").unwrap())
        .unwrap();
    assert_eq!(v.accounts().len(), 1);
    assert_eq!(v.accounts()[0].id, id);
    assert_ne!(
        v.accounts()[0].code_at(59),
        Account::manual("Forge", "alice", SECRET)
            .unwrap()
            .code_at(59)
    );
    assert!(v.remove(&id));
    assert!(!v.remove(&id));
    for n in 0..MAX_ACCOUNTS {
        v.add(Account::manual("Forge", &format!("user{n}"), SECRET).unwrap())
            .unwrap();
    }
    assert_eq!(
        v.add(Account::manual("Forge", "one-too-many", SECRET).unwrap()),
        Err(OtpRefusal::Full)
    );
}

#[quench_test::test]
fn the_vault_survives_being_sealed_and_opened() {
    let mut v = Vault::default();
    v.add(Account::manual("Forge", "alice", SECRET).unwrap())
        .unwrap();
    let again = Vault::from_json(&v.to_json()).unwrap();
    assert_eq!(again, v);
    assert_eq!(again.accounts()[0].code_at(59), v.accounts()[0].code_at(59));
    assert!(Vault::from_json("not json").is_none());
}
