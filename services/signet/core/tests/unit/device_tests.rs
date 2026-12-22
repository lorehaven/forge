use phone_signin_wire::{ChallengeView, Decision, Link, enrol_message, signin_message};
use quench_core::base64::URL_SAFE_NO_PAD;
use quench_crypto::ed25519::verify;
use signet_core::{Device, Refusal, begin_enrolment};

const ORIGIN: &str = "https://gate.example.com";

fn enrol_link() -> String {
    Link::Enrol {
        origin: ORIGIN.into(),
        prefix: "/gatehouse".into(),
        code: "code-1".into(),
    }
    .to_url()
}

/// A phone, and the seed its host would open for an answer.
fn phone() -> (Device, String) {
    let e = begin_enrolment(&enrol_link()).unwrap();
    let seed = e.seed.clone();
    (
        e.finish("dev1", "Pixel", "alice", "sealed-blob").unwrap(),
        seed,
    )
}

fn shown(id: &str) -> ChallengeView {
    ChallengeView {
        id: id.into(),
        nonce: "nonce-1".into(),
        ip: "203.0.113.5".into(),
        user_agent: "Firefox".into(),
        expires_in: 100,
    }
}

fn sign_link(origin: &str, prefix: &str, id: &str) -> String {
    Link::SignIn {
        origin: origin.into(),
        prefix: prefix.into(),
        challenge: id.into(),
    }
    .to_url()
}

#[quench_test::test]
fn enrolling_proves_the_phone_holds_the_key_it_presents() {
    let e = begin_enrolment(&enrol_link()).unwrap();
    let key = URL_SAFE_NO_PAD.decode(&e.request.public_key).unwrap();
    let signature = URL_SAFE_NO_PAD.decode(&e.request.signature).unwrap();
    let message = enrol_message(ORIGIN, "code-1", &e.request.public_key);
    assert!(verify(&key, &message, &signature));
    // Not valid for another code or another server.
    assert!(!verify(
        &key,
        &enrol_message(ORIGIN, "code-2", &e.request.public_key),
        &signature
    ));
    assert!(!verify(
        &key,
        &enrol_message("https://evil.test", "code-1", &e.request.public_key),
        &signature
    ));
    assert_eq!(
        (e.origin.as_str(), e.prefix.as_str()),
        (ORIGIN, "/gatehouse")
    );
}

#[quench_test::test]
fn every_enrolment_makes_a_new_key() {
    let a = begin_enrolment(&enrol_link()).unwrap();
    let b = begin_enrolment(&enrol_link()).unwrap();
    assert_ne!(a.request.public_key, b.request.public_key);
    assert_ne!(a.seed, b.seed);
}

#[quench_test::test]
fn only_an_enrolment_link_enrols() {
    for bad in [
        sign_link(ORIGIN, "", "abc"),
        "https://gate.example.com/x".into(),
        String::new(),
    ] {
        assert!(
            matches!(begin_enrolment(&bad), Err(Refusal::NotALink)),
            "{bad}"
        );
    }
}

#[quench_test::test]
fn an_answer_is_signed_over_everything_the_person_saw_and_decided() {
    let (p, seed) = phone();
    let key = URL_SAFE_NO_PAD.decode(&p.public_key).unwrap();
    let r = p
        .answer(&seed, "chal", &shown("chal"), Decision::Approve, "42")
        .unwrap();
    assert_eq!(
        (
            r.id.as_str(),
            r.device_id.as_str(),
            r.decision.as_str(),
            r.number.as_str()
        ),
        ("chal", "dev1", "approve", "42")
    );
    let sig = URL_SAFE_NO_PAD.decode(&r.signature).unwrap();
    let message = signin_message(ORIGIN, "dev1", "chal", "nonce-1", Decision::Approve, "42");
    assert!(verify(&key, &message, &sig));
    for other in [
        signin_message(ORIGIN, "dev1", "chal", "nonce-1", Decision::Approve, "43"),
        signin_message(ORIGIN, "dev1", "chal", "nonce-1", Decision::Deny, "42"),
        signin_message(ORIGIN, "dev1", "chal", "nonce-2", Decision::Approve, "42"),
        signin_message(ORIGIN, "dev1", "other", "nonce-1", Decision::Approve, "42"),
        signin_message(ORIGIN, "dev2", "chal", "nonce-1", Decision::Approve, "42"),
        signin_message(
            "https://evil.test",
            "dev1",
            "chal",
            "nonce-1",
            Decision::Approve,
            "42",
        ),
    ] {
        assert!(!verify(&key, &other, &sig));
    }
}

#[quench_test::test]
fn a_denial_carries_no_number_whatever_was_typed() {
    let (p, seed) = phone();
    let r = p
        .answer(&seed, "chal", &shown("chal"), Decision::Deny, "42")
        .unwrap();
    assert_eq!((r.decision.as_str(), r.number.as_str()), ("deny", ""));
    let key = URL_SAFE_NO_PAD.decode(&p.public_key).unwrap();
    let sig = URL_SAFE_NO_PAD.decode(&r.signature).unwrap();
    assert!(verify(
        &key,
        &signin_message(ORIGIN, "dev1", "chal", "nonce-1", Decision::Deny, ""),
        &sig
    ));
}

#[quench_test::test]
fn the_number_must_be_two_digits_to_approve() {
    let (p, seed) = phone();
    for bad in ["", "4", "123", "4a", " 42", "4\n", "٤٢"] {
        assert_eq!(
            p.answer(&seed, "chal", &shown("chal"), Decision::Approve, bad)
                .unwrap_err(),
            Refusal::BadNumber,
            "{bad:?}"
        );
    }
}

#[quench_test::test]
fn the_server_cannot_swap_the_challenge_after_the_link_was_read() {
    let (p, seed) = phone();
    // The link named "chal", the server answers with another id or a nonce that could break the signed text.
    assert_eq!(
        p.answer(&seed, "chal", &shown("other"), Decision::Approve, "42")
            .unwrap_err(),
        Refusal::WrongChallenge
    );
    let mut odd = shown("chal");
    odd.nonce = "a\nb".into();
    assert_eq!(
        p.answer(&seed, "chal", &odd, Decision::Approve, "42")
            .unwrap_err(),
        Refusal::WrongChallenge
    );
    odd.nonce = String::new();
    assert_eq!(
        p.answer(&seed, "chal", &odd, Decision::Approve, "42")
            .unwrap_err(),
        Refusal::WrongChallenge
    );
}

#[quench_test::test]
fn a_link_for_another_server_is_not_obeyed() {
    let (p, _) = phone();
    assert_eq!(
        p.accept_link(&sign_link(ORIGIN, "/gatehouse", "chal")),
        Ok("chal".to_string())
    );
    for (origin, prefix) in [
        ("https://evil.test", "/gatehouse"),
        ("https://gate.example.com.evil.test", "/gatehouse"),
        ("http://gate.example.com", "/gatehouse"),
        (ORIGIN, ""),
        (ORIGIN, "/other"),
    ] {
        assert_eq!(
            p.accept_link(&sign_link(origin, prefix, "chal")),
            Err(Refusal::OtherServer),
            "{origin}{prefix}"
        );
    }
    assert_eq!(
        p.accept_link(&enrol_link()),
        Err(Refusal::NotALink),
        "an enrolment link does not sign anybody in"
    );
    assert_eq!(
        p.accept_link("forge-phone://signin"),
        Err(Refusal::NotALink)
    );
}

#[quench_test::test]
fn the_key_is_not_in_the_debug_text_and_another_key_signs_nothing() {
    let (p, seed) = phone();
    assert!(!format!("{p:?}").contains("sealed-blob"));
    assert!(!format!("{p:?}").contains(&seed));
    // A seed that is not this phone's, or not a seed at all, is refused: nothing is signed with it.
    let other = begin_enrolment(&enrol_link()).unwrap().seed;
    for bad in [other.as_str(), "zz", ""] {
        assert_eq!(
            p.answer(bad, "chal", &shown("chal"), Decision::Approve, "42")
                .unwrap_err(),
            Refusal::BadKey,
            "{bad:?}"
        );
    }
}

#[quench_test::test]
fn what_gatehouse_sends_back_must_be_plain_before_it_is_kept() {
    let e = || begin_enrolment(&enrol_link()).unwrap();
    assert!(e().finish("dev1", "Pixel", "alice", "blob").is_ok());
    assert!(e().finish("dev 1", "Pixel", "alice", "blob").is_err());
    assert!(e().finish("dev1", "<b>", "alice", "blob").is_err());
    assert!(e().finish("dev1", "Pixel", "", "blob").is_err());
    assert!(
        e().finish("dev1", "Pixel", "alice", "").is_err(),
        "a key that was not sealed is not kept"
    );
}
