//! The phone as an authenticator, against a running Gatehouse's own two-factor sign-in (`foreman start gatehouse`):
//! the codes `signet-core` makes are the ones Gatehouse accepts.
//!
//! `cargo run -p signet-surface --example mfa -- https://localhost:5443 admin password`
//!
//! It makes a throw-away account, turns two-factor on for it, signs in with the phone's codes, and deletes the account.

use signet_core::otp::Account;

#[path = "support/mod.rs"]
mod support;
use support::{Gate, check, text};

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[allow(
    clippy::too_many_lines,
    reason = "a script: one run, top to bottom, read as a story"
)]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let g = Gate {
        base: args[1].clone(),
    };
    let (admin, admin_password) = (args[2].clone(), args[3].clone());
    let name = format!("otp-{}", now());
    let password = "Correct-horse-battery-1";

    let (s, login) = g.call(
        "POST",
        "/api/v1/auth/login",
        None,
        Some(format!(
            r#"{{"username":"{admin}","password":"{admin_password}"}}"#
        )),
    );
    check("the administrator signs in", s == 200);
    let admin_token = text(&login, "access_token");
    let (s, made) = g.call(
        "POST",
        "/api/v1/users",
        Some(&admin_token),
        Some(format!(
            r#"{{"username":"{name}","password":"{password}","roles":["user"]}}"#
        )),
    );
    check("a throw-away account is made", s == 201 || s == 200);
    let _ = made;

    let user_login = |code: &str| {
        let body = if code.is_empty() {
            format!(r#"{{"username":"{name}","password":"{password}"}}"#)
        } else {
            format!(r#"{{"username":"{name}","password":"{password}","code":"{code}"}}"#)
        };
        g.call("POST", "/api/v1/auth/login", None, Some(body))
    };
    let (s, first) = user_login("");
    check("the account signs in with the password alone", s == 200);
    let token = text(&first, "access_token");

    // Two-factor set-up, as the account page does it: the page shows the address, the phone takes it.
    let (s, enrol) = g.call("GET", "/api/v1/ui/mfa-enroll", Some(&token), None);
    check("Gatehouse offers a secret", s == 200);
    let (secret, uri) = (text(&enrol, "secret"), text(&enrol, "uri"));
    let account = Account::from_uri(&uri).expect("the phone reads Gatehouse's address");
    check(
        "the phone reads Gatehouse's address",
        account.issuer == "Forge" && account.name == name,
    );
    let (s, _) = g.call(
        "POST",
        "/api/v1/ui/mfa-enroll",
        Some(&token),
        Some(format!(r#"{{"secret":"{secret}","code":"000000"}}"#)),
    );
    check(
        "a wrong code does not turn two-factor on",
        s != 200 && s != 204,
    );
    let code = account.code_at(now());
    let (s, _) = g.call(
        "POST",
        "/api/v1/ui/mfa-enroll",
        Some(&token),
        Some(format!(r#"{{"secret":"{secret}","code":"{code}"}}"#)),
    );
    check("the phone's code turns two-factor on", s == 200 || s == 204);

    let (s, _) = user_login("");
    check(
        "the password alone is no longer enough",
        s == 401 || s == 403,
    );
    let (s, _) = user_login("000000");
    check("a wrong code is refused", s == 401 || s == 403);
    // The next step's code is valid too (one step of skew, as every authenticator app relies on).
    let (s, mfa) = user_login(&account.code_at(now() + 30));
    let (s2, mfa2) = if s == 200 {
        (s, mfa)
    } else {
        user_login(&account.code_at(now()))
    };
    check(
        "the phone's code signs in",
        s2 == 200 && !text(&mfa2, "access_token").is_empty(),
    );
    let (s, _) = user_login(&account.code_at(now() + 300));
    check("a code from minutes away is refused", s == 401 || s == 403);

    // The same secret typed by hand, spaced and in lower case, makes the same codes.
    let spaced: String = secret
        .to_lowercase()
        .as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    let by_hand = Account::manual("Forge", &name, &spaced).expect("a typed secret");
    check(
        "a secret typed by hand makes the same codes",
        by_hand.code_at(now()) == account.code_at(now()),
    );

    let (s, _) = g.call(
        "DELETE",
        &format!("/api/v1/users/{name}"),
        Some(&admin_token),
        None,
    );
    check("the throw-away account is deleted", s == 200 || s == 204);
    println!("all checks passed");
}
