//! Runs the phone's side against a running Gatehouse (`foreman start gatehouse`), end to end, with the real code of
//! `signet-core`: enrol a phone, sign in with it, refuse, get the number wrong, replay, remove the phone.
//!
//! `cargo run -p signet-surface --example live -- https://localhost:5443 admin password [--limits]`
//!
//! HTTP is done by `curl -k` so that a development certificate does not matter; nothing here is for production.

use phone_signin_wire::{ChallengeView, Decision};
use quench_serde::json;
use signet_core::{Device, begin_enrolment};

#[path = "support/mod.rs"]
mod support;
use support::{Gate, check, text};

#[allow(
    clippy::too_many_lines,
    reason = "a script: one run, top to bottom, read as a story"
)]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (base, user, password) = (args[1].clone(), args[2].clone(), args[3].clone());
    let g = Gate { base };

    // The person signs in on the web and adds a phone (the password again).
    let (s, login) = g.call(
        "POST",
        "/api/v1/auth/login",
        None,
        Some(format!(
            r#"{{"username":"{user}","password":"{password}"}}"#
        )),
    );
    check("password sign-in still works", s == 200);
    let session = text(&login, "access_token");
    let (s, _) = g.call(
        "POST",
        "/api/v1/me/devices/enrol",
        Some(&session),
        Some(r#"{"name":"Live test","password":"wrong"}"#.into()),
    );
    check(
        "adding a phone with the wrong password is refused",
        s == 401 || s == 403,
    );
    let (s, started) = g.call(
        "POST",
        "/api/v1/me/devices/enrol",
        Some(&session),
        Some(format!(r#"{{"name":"Live test","password":"{password}"}}"#)),
    );
    check("adding a phone with the password gives a code", s == 201);
    let link = text(&started, "link");

    // The phone makes its key and presents it.
    let enrolment = begin_enrolment(&link).expect("an enrolment link");
    let seed = enrolment.seed.clone();
    let (s, done) = g.call(
        "POST",
        "/api/v1/phone/enrol",
        None,
        Some(json::to_string(&enrolment.request)),
    );
    check("the phone is enrolled", s == 201);
    let (s, again) = g.call(
        "POST",
        "/api/v1/phone/enrol",
        None,
        Some(json::to_string(&enrolment.request)),
    );
    check(
        "the code works once",
        s != 201 && again.get("device_id").is_none(),
    );
    let device: Device = enrolment
        .finish(
            &text(&done, "device_id"),
            &text(&done, "name"),
            &text(&done, "username"),
            "sealed-elsewhere",
        )
        .expect("an acceptable device");
    check("the account is the one that asked", device.username == user);

    // Another screen asks to sign in.
    let ask = |g: &Gate| {
        let (s, c) = g.call("POST", "/api/v1/auth/phone/start", None, Some("{}".into()));
        assert!(s == 200 || s == 201, "start {s}");
        (
            text(&c, "id"),
            text(&c, "number"),
            text(&c, "poll_secret"),
            text(&c, "link"),
        )
    };
    let view_of = |g: &Gate, id: &str| -> ChallengeView {
        let (s, v) = g.call(
            "GET",
            &format!("/api/v1/auth/phone/challenges/{id}"),
            None,
            None,
        );
        assert_eq!(s, 200, "view");
        json::from_str(&json::to_string(&v)).expect("a view")
    };
    let redeem = |g: &Gate, id: &str, secret: &str| {
        g.call(
            "POST",
            "/api/v1/auth/phone/redeem",
            None,
            Some(format!(r#"{{"id":"{id}","poll_secret":"{secret}"}}"#)),
        )
    };

    let (id, number, secret, qr) = ask(&g);
    check(
        "the QR link is for this server",
        device.accept_link(&qr).as_deref() == Ok(id.as_str()),
    );
    let (s, _) = redeem(&g, &id, &secret);
    check("nothing is signed in before the phone answers", s == 202);
    let view = view_of(&g, &id);
    let (_, raw) = g.call(
        "GET",
        &format!("/api/v1/auth/phone/challenges/{id}"),
        None,
        None,
    );
    let raw = json::to_string(&raw);
    check(
        "the phone is not told the number or the secret",
        !raw.contains("number") && !raw.contains(&secret) && !raw.contains("poll_secret"),
    );
    let _ = view;
    let view = view_of(&g, &id);
    let answer = device
        .answer(&seed, &id, &view, Decision::Approve, &number)
        .expect("signed");
    let (s, _) = g.call(
        "POST",
        "/api/v1/auth/phone/respond",
        None,
        Some(json::to_string(&answer)),
    );
    check("the right number from the right phone is taken", s == 204);
    let (s, _) = redeem(&g, &id, "not-the-secret-not-the-secret-not-the-secret-0000");
    check("the wrong poll secret gets nothing", s != 200);
    let (s, tokens) = redeem(&g, &id, &secret);
    check("the screen that asked is signed in", s == 200);
    check(
        "and is told who signed in",
        text(&tokens, "username") == user,
    );
    let phone_session = text(&tokens, "access_token");
    let (s, _) = g.call("GET", "/api/v1/me/devices", Some(&phone_session), None);
    check("the new session works", s == 200);
    let (s, _) = redeem(&g, &id, &secret);
    check("a sign-in can be collected once", s != 200);
    let (s, _) = g.call(
        "POST",
        "/api/v1/auth/phone/respond",
        None,
        Some(json::to_string(&answer)),
    );
    check("an answer cannot be replayed", s != 204);

    // A wrong number voids the challenge.
    let (id2, number2, secret2, _) = ask(&g);
    let view2 = view_of(&g, &id2);
    let wrong = if number2 == "00" { "11" } else { "00" };
    let bad = device
        .answer(&seed, &id2, &view2, Decision::Approve, wrong)
        .expect("signed");
    let (s, _) = g.call(
        "POST",
        "/api/v1/auth/phone/respond",
        None,
        Some(json::to_string(&bad)),
    );
    check(
        "a wrong number is refused",
        s == 409 || s == 403 || s == 400,
    );
    let right = device
        .answer(&seed, &id2, &view2, Decision::Approve, &number2)
        .expect("signed");
    let (s, _) = g.call(
        "POST",
        "/api/v1/auth/phone/respond",
        None,
        Some(json::to_string(&right)),
    );
    check("and the challenge is void afterwards", s != 204);
    let (s, _) = redeem(&g, &id2, &secret2);
    check("nobody is signed in by a voided challenge", s != 200);

    // A refusal.
    let (id3, _, secret3, _) = ask(&g);
    let view3 = view_of(&g, &id3);
    let deny = device
        .answer(&seed, &id3, &view3, Decision::Deny, "")
        .expect("signed");
    let (s, _) = g.call(
        "POST",
        "/api/v1/auth/phone/respond",
        None,
        Some(json::to_string(&deny)),
    );
    check("a refusal is taken", s == 204);
    let (s, _) = redeem(&g, &id3, &secret3);
    check("a refused sign-in is told so", s == 403);

    // A signature by another key.
    let (id4, number4, _, _) = ask(&g);
    let view4 = view_of(&g, &id4);
    let stranger = begin_enrolment(&link).expect("a link").seed;
    let forged = device.answer(&stranger, &id4, &view4, Decision::Approve, &number4);
    check(
        "a key that is not the phone's signs nothing",
        forged.is_err(),
    );

    // A browser is signed in the same way, with cookies instead of tokens.
    let (id6, number6, secret6, _) = ask(&g);
    let view6 = view_of(&g, &id6);
    let ok6 = device
        .answer(&seed, &id6, &view6, Decision::Approve, &number6)
        .expect("signed");
    let (s, _) = g.call(
        "POST",
        "/api/v1/auth/phone/respond",
        None,
        Some(json::to_string(&ok6)),
    );
    check("the phone answers a browser's sign-in", s == 204);
    let (s, cookies) = g.cookies(
        "/ui/login/phone/redeem",
        &format!(r#"{{"id":"{id6}","poll_secret":"{secret6}"}}"#),
    );
    check(
        "the browser is signed in with cookies",
        s == 200 && !cookies.is_empty(),
    );

    // The person removes the phone: its sessions end, and it can no longer answer.
    let (s, list) = g.call("GET", "/api/v1/me/devices", Some(&session), None);
    check(
        "the phone is listed",
        s == 200 && format!("{list:?}").contains(&device.device_id),
    );
    let (s, _) = g.call(
        "DELETE",
        &format!("/api/v1/me/devices/{}", device.device_id),
        Some(&session),
        None,
    );
    check("the phone can be removed", s == 200 || s == 204);
    let (id5, number5, _, _) = ask(&g);
    let view5 = view_of(&g, &id5);
    let late = device
        .answer(&seed, &id5, &view5, Decision::Approve, &number5)
        .expect("signed");
    let (s, _) = g.call(
        "POST",
        "/api/v1/auth/phone/respond",
        None,
        Some(json::to_string(&late)),
    );
    check("a removed phone cannot answer", s != 204);
    let (s, _) = g.call("GET", "/api/v1/me/devices", Some(&phone_session), None);
    check("and the session it started has ended", s == 401 || s == 403);
    // Only with `--limits`: it fills the server's allowance for this address, which takes ten minutes to clear.
    if args.get(4).is_some_and(|a| a == "--limits") {
        let refused = (0..40).any(|_| {
            g.call("POST", "/api/v1/auth/phone/start", None, Some("{}".into()))
                .0
                == 429
        });
        check(
            "too many sign-in requests from one address are refused",
            refused,
        );
    }
    println!("all checks passed");
}
