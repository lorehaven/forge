use gatehouse_service::PhoneStore;
use gatehouse_service::phone::{
    ChallengeView, Decision, DeviceRow, EnrolError, MAX_DEVICES, Redeemed, Respond, RespondError,
    enrol_message, is_token, random_number, signin_message, valid_name,
};
use quench_auth::domain::auth::{Permissions, Role, User};
use quench_core::base64::URL_SAFE_NO_PAD;
use quench_core::time::Time;
use quench_crypto::ed25519::SigningKey;
use quench_db::prelude::{Crud, Db};

const ORIGIN: &str = "https://ennor.ddns.net";

async fn db() -> Db {
    Db::connect("").await.expect("in-memory db")
}

async fn seed(db: &Db, username: &str) -> User {
    let user = User::new(
        username.to_string(),
        "password123".to_string(),
        vec![Role::User],
        Permissions::new(),
        None,
    )
    .expect("build user");
    db.repository::<User>().create(&user).await.expect("seed");
    user
}

/// A phone: its key and the device row Gatehouse holds for it.
struct Phone {
    key: SigningKey,
    device: DeviceRow,
}

async fn enrolled(store: &PhoneStore, db: &Db, username: &str) -> Phone {
    let key = SigningKey::generate();
    let code = store.begin_enrol(username, "Pixel").await.expect("code");
    let public_key = URL_SAFE_NO_PAD.encode(key.public_key());
    let proof = URL_SAFE_NO_PAD.encode(key.sign(&enrol_message(ORIGIN, &code, &public_key)));
    let device = store
        .enrol(db, ORIGIN, &code, &public_key, &proof)
        .await
        .expect("enrol");
    Phone { key, device }
}

impl Phone {
    fn answer(&self, id: &str, nonce: &str, decision: Decision, number: &str) -> Respond {
        self.answer_for(ORIGIN, id, nonce, decision, number)
    }

    fn answer_for(
        &self,
        origin: &str,
        id: &str,
        nonce: &str,
        decision: Decision,
        number: &str,
    ) -> Respond {
        let message = signin_message(origin, &self.device.id, id, nonce, decision, number);
        Respond {
            id: id.to_string(),
            device_id: self.device.id.clone(),
            decision: decision.as_str().to_string(),
            number: number.to_string(),
            signature: URL_SAFE_NO_PAD.encode(self.key.sign(&message)),
        }
    }
}

async fn view(store: &PhoneStore, id: &str) -> ChallengeView {
    store.view(id).await.expect("a live challenge")
}

// -----------------------------------------------------------------
// the happy path and what it hands out
// -----------------------------------------------------------------

#[quench_test::test]
async fn an_approved_challenge_is_collected_once_by_whoever_started_it() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let phone = enrolled(&store, &db, "alice").await;

    let started = store.start("203.0.113.9", "Firefox").await.unwrap();
    assert_eq!(
        store
            .redeem(&started.id, &started.poll_secret)
            .await
            .unwrap(),
        Redeemed::Pending
    );
    let seen = view(&store, &started.id).await;
    let answer = phone.answer(&started.id, &seen.nonce, Decision::Approve, &started.number);
    store.respond(&db, ORIGIN, &answer).await.expect("approved");

    assert_eq!(
        store
            .redeem(&started.id, &started.poll_secret)
            .await
            .unwrap(),
        Redeemed::Approved {
            username: "alice".to_string(),
            device_id: phone.device.id.clone()
        }
    );
    assert_eq!(
        store
            .redeem(&started.id, &started.poll_secret)
            .await
            .unwrap(),
        Redeemed::Unknown,
        "an approval can be collected only once"
    );
}

#[quench_test::test]
async fn the_phone_is_told_who_asks_but_not_the_number_or_the_secret() {
    let store = PhoneStore::in_memory();
    let started = store
        .start("203.0.113.9", "Firefox\u{0}\n<script>")
        .await
        .unwrap();
    let seen = view(&store, &started.id).await;
    let shown = format!("{seen:?}");
    // The view has no field for either (a two-digit number could appear in a random nonce by chance, so look for the name).
    assert!(!shown.contains("number") && !shown.contains("secret"));
    assert!(!shown.contains(&started.poll_secret));
    assert_eq!(seen.ip, "203.0.113.9");
    assert!(!seen.user_agent.contains('\n') && !seen.user_agent.contains('\u{0}'));
    assert!(seen.expires_in <= 120);
}

#[quench_test::test]
async fn every_challenge_is_different() {
    let store = PhoneStore::in_memory();
    let a = store.start("1.1.1.1", "x").await.unwrap();
    let b = store.start("1.1.1.1", "x").await.unwrap();
    assert_ne!(a.id, b.id);
    assert_ne!(a.poll_secret, b.poll_secret);
    assert_ne!(
        view(&store, &a.id).await.nonce,
        view(&store, &b.id).await.nonce
    );
    assert!(is_token(&a.id) && is_token(&a.poll_secret));
    assert!(a.poll_secret.len() >= 43, "256 bits");
}

#[quench_test::test]
fn the_number_is_two_digits_and_not_always_the_same() {
    let numbers: std::collections::HashSet<String> = (0..400).map(|_| random_number()).collect();
    assert!(
        numbers
            .iter()
            .all(|n| n.len() == 2 && n.bytes().all(|b| b.is_ascii_digit()))
    );
    assert!(
        numbers.len() > 50,
        "got only {} distinct numbers",
        numbers.len()
    );
}

// -----------------------------------------------------------------
// the one who started is the one who collects
// -----------------------------------------------------------------

#[quench_test::test]
async fn the_id_alone_collects_nothing_and_a_wrong_secret_does_not_spend_the_approval() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let phone = enrolled(&store, &db, "alice").await;
    let started = store.start("1.1.1.1", "x").await.unwrap();
    let nonce = view(&store, &started.id).await.nonce;
    store
        .respond(
            &db,
            ORIGIN,
            &phone.answer(&started.id, &nonce, Decision::Approve, &started.number),
        )
        .await
        .unwrap();

    for guess in ["", "nope", &started.id, &"A".repeat(500)] {
        assert_eq!(
            store.redeem(&started.id, guess).await.unwrap(),
            Redeemed::Unknown,
            "guess {guess:?}"
        );
    }
    assert!(matches!(
        store
            .redeem(&started.id, &started.poll_secret)
            .await
            .unwrap(),
        Redeemed::Approved { .. }
    ));
}

#[quench_test::test]
async fn a_secret_from_another_challenge_does_not_collect() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let phone = enrolled(&store, &db, "alice").await;
    let mine = store.start("1.1.1.1", "x").await.unwrap();
    let theirs = store.start("2.2.2.2", "y").await.unwrap();
    let nonce = view(&store, &mine.id).await.nonce;
    store
        .respond(
            &db,
            ORIGIN,
            &phone.answer(&mine.id, &nonce, Decision::Approve, &mine.number),
        )
        .await
        .unwrap();
    assert_eq!(
        store.redeem(&mine.id, &theirs.poll_secret).await.unwrap(),
        Redeemed::Unknown
    );
}

#[quench_test::test]
async fn two_screens_racing_for_one_approval_cannot_both_have_it() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let phone = enrolled(&store, &db, "alice").await;
    let started = store.start("1.1.1.1", "x").await.unwrap();
    let nonce = view(&store, &started.id).await.nonce;
    store
        .respond(
            &db,
            ORIGIN,
            &phone.answer(&started.id, &nonce, Decision::Approve, &started.number),
        )
        .await
        .unwrap();
    let (a, b) = tokio::join!(
        store.redeem(&started.id, &started.poll_secret),
        store.redeem(&started.id, &started.poll_secret)
    );
    let won = [a.unwrap(), b.unwrap()]
        .into_iter()
        .filter(|r| matches!(r, Redeemed::Approved { .. }))
        .count();
    assert_eq!(won, 1);
}

#[quench_test::test]
async fn two_answers_to_one_challenge_cannot_both_win() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let one = enrolled(&store, &db, "alice").await;
    let two = enrolled(&store, &db, "alice").await;
    let started = store.start("1.1.1.1", "x").await.unwrap();
    let nonce = view(&store, &started.id).await.nonce;
    let a = one.answer(&started.id, &nonce, Decision::Approve, &started.number);
    let b = two.answer(&started.id, &nonce, Decision::Approve, &started.number);
    let (ra, rb) = tokio::join!(
        store.respond(&db, ORIGIN, &a),
        store.respond(&db, ORIGIN, &b)
    );
    assert_eq!([ra.is_ok(), rb.is_ok()].iter().filter(|ok| **ok).count(), 1);
}

// -----------------------------------------------------------------
// no blind approval
// -----------------------------------------------------------------

#[quench_test::test]
async fn a_wrong_number_voids_the_challenge() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let phone = enrolled(&store, &db, "alice").await;
    let started = store.start("1.1.1.1", "x").await.unwrap();
    let nonce = view(&store, &started.id).await.nonce;
    let wrong = if started.number == "00" { "01" } else { "00" };

    let result = store
        .respond(
            &db,
            ORIGIN,
            &phone.answer(&started.id, &nonce, Decision::Approve, wrong),
        )
        .await;
    assert_eq!(result, Err(RespondError::WrongNumber));

    // The right number now is too late: one guess per challenge.
    let retry = store
        .respond(
            &db,
            ORIGIN,
            &phone.answer(&started.id, &nonce, Decision::Approve, &started.number),
        )
        .await;
    assert_eq!(retry, Err(RespondError::Expired));
    assert_eq!(
        store
            .redeem(&started.id, &started.poll_secret)
            .await
            .unwrap(),
        Redeemed::Denied
    );
}

#[quench_test::test]
async fn a_denial_is_reported_to_the_asker_and_signs_nobody_in() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let phone = enrolled(&store, &db, "alice").await;
    let started = store.start("1.1.1.1", "x").await.unwrap();
    let nonce = view(&store, &started.id).await.nonce;
    store
        .respond(
            &db,
            ORIGIN,
            &phone.answer(&started.id, &nonce, Decision::Deny, ""),
        )
        .await
        .unwrap();
    assert_eq!(
        store
            .redeem(&started.id, &started.poll_secret)
            .await
            .unwrap(),
        Redeemed::Denied
    );
    assert_eq!(
        store
            .redeem(&started.id, &started.poll_secret)
            .await
            .unwrap(),
        Redeemed::Unknown
    );
}

// -----------------------------------------------------------------
// forged, replayed and re-aimed signatures
// -----------------------------------------------------------------

#[quench_test::test]
async fn a_signature_by_some_other_key_is_refused_and_does_not_burn_the_challenge() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let phone = enrolled(&store, &db, "alice").await;
    let started = store.start("1.1.1.1", "x").await.unwrap();
    let nonce = view(&store, &started.id).await.nonce;

    let mut forged = phone.answer(&started.id, &nonce, Decision::Approve, &started.number);
    let attacker = SigningKey::generate();
    let message = signin_message(
        ORIGIN,
        &phone.device.id,
        &started.id,
        &nonce,
        Decision::Approve,
        &started.number,
    );
    forged.signature = URL_SAFE_NO_PAD.encode(attacker.sign(&message));
    assert_eq!(
        store.respond(&db, ORIGIN, &forged).await,
        Err(RespondError::BadSignature)
    );

    // Whoever knows the id (it is in the QR code) cannot destroy the real answer by sending junk.
    store
        .respond(
            &db,
            ORIGIN,
            &phone.answer(&started.id, &nonce, Decision::Approve, &started.number),
        )
        .await
        .expect("the real phone still can answer");
}

#[quench_test::test]
async fn a_signature_cannot_be_reused_on_another_challenge() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let phone = enrolled(&store, &db, "alice").await;
    let first = store.start("1.1.1.1", "x").await.unwrap();
    let second = store.start("1.1.1.1", "x").await.unwrap();
    let first_nonce = view(&store, &first.id).await.nonce;

    let good = phone.answer(&first.id, &first_nonce, Decision::Approve, &first.number);
    // The captured signature, aimed at the second challenge (same number even, to make it hard).
    let replay = Respond {
        id: second.id.clone(),
        device_id: good.device_id.clone(),
        decision: good.decision.clone(),
        number: second.number.clone(),
        signature: good.signature.clone(),
    };
    assert_eq!(
        store.respond(&db, ORIGIN, &replay).await,
        Err(RespondError::BadSignature)
    );
    store.respond(&db, ORIGIN, &good).await.unwrap();
    // Replayed after use: the challenge is gone.
    assert_eq!(
        store.respond(&db, ORIGIN, &good).await,
        Err(RespondError::Expired)
    );
}

#[quench_test::test]
async fn a_signature_made_for_another_server_is_refused() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let phone = enrolled(&store, &db, "alice").await;
    let started = store.start("1.1.1.1", "x").await.unwrap();
    let nonce = view(&store, &started.id).await.nonce;
    let elsewhere = phone.answer_for(
        "https://evil.example",
        &started.id,
        &nonce,
        Decision::Approve,
        &started.number,
    );
    assert_eq!(
        store.respond(&db, ORIGIN, &elsewhere).await,
        Err(RespondError::BadSignature)
    );
}

#[quench_test::test]
async fn the_decision_and_the_number_are_covered_by_the_signature() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let phone = enrolled(&store, &db, "alice").await;
    let started = store.start("1.1.1.1", "x").await.unwrap();
    let nonce = view(&store, &started.id).await.nonce;

    // A signed denial turned into an approval.
    let mut turned = phone.answer(&started.id, &nonce, Decision::Deny, "");
    turned.decision = "approve".to_string();
    turned.number = started.number.clone();
    assert_eq!(
        store.respond(&db, ORIGIN, &turned).await,
        Err(RespondError::BadSignature)
    );

    // A signed approval with the number swapped for the right one.
    let wrong = if started.number == "00" { "01" } else { "00" };
    let mut swapped = phone.answer(&started.id, &nonce, Decision::Approve, wrong);
    swapped.number = started.number.clone();
    assert_eq!(
        store.respond(&db, ORIGIN, &swapped).await,
        Err(RespondError::BadSignature)
    );
}

#[quench_test::test]
async fn a_device_id_that_is_not_the_signers_is_refused() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    seed(&db, "bob").await;
    let alice = enrolled(&store, &db, "alice").await;
    let bob = enrolled(&store, &db, "bob").await;
    let started = store.start("1.1.1.1", "x").await.unwrap();
    let nonce = view(&store, &started.id).await.nonce;

    // Alice's key, claiming to be Bob's device.
    let mut claim = alice.answer(&started.id, &nonce, Decision::Approve, &started.number);
    claim.device_id = bob.device.id.clone();
    assert_eq!(
        store.respond(&db, ORIGIN, &claim).await,
        Err(RespondError::BadSignature)
    );
}

#[quench_test::test]
async fn malformed_answers_are_invalid_not_a_panic() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let phone = enrolled(&store, &db, "alice").await;
    let started = store.start("1.1.1.1", "x").await.unwrap();
    let nonce = view(&store, &started.id).await.nonce;
    let good = phone.answer(&started.id, &nonce, Decision::Approve, &started.number);
    let with = |edit: &dyn Fn(&mut Respond)| {
        let mut r = Respond {
            id: good.id.clone(),
            device_id: good.device_id.clone(),
            decision: good.decision.clone(),
            number: good.number.clone(),
            signature: good.signature.clone(),
        };
        edit(&mut r);
        r
    };
    for bad in [
        with(&|r| r.decision = "maybe".into()),
        with(&|r| r.id = "a\nb".into()),
        with(&|r| r.id = "a:b".into()),
        with(&|r| r.device_id = String::new()),
        with(&|r| r.number = "1".into()),
        with(&|r| r.number = "123".into()),
        with(&|r| r.number = "1x".into()),
        with(&|r| r.signature = "short".into()),
        with(&|r| r.signature = "!!!".into()),
        with(&|r| r.signature = "A".repeat(400)),
    ] {
        assert_eq!(
            store.respond(&db, ORIGIN, &bad).await,
            Err(RespondError::Invalid),
            "{bad:?}"
        );
    }
    store
        .respond(&db, ORIGIN, &good)
        .await
        .expect("the genuine one still works");
}

// -----------------------------------------------------------------
// who may sign in
// -----------------------------------------------------------------

#[quench_test::test]
async fn a_revoked_device_is_refused() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let mut phone = enrolled(&store, &db, "alice").await;
    phone.device.revoked_at = Some(Time::now());
    db.repository::<DeviceRow>()
        .update(&phone.device)
        .await
        .unwrap();
    let started = store.start("1.1.1.1", "x").await.unwrap();
    let nonce = view(&store, &started.id).await.nonce;
    assert_eq!(
        store
            .respond(
                &db,
                ORIGIN,
                &phone.answer(&started.id, &nonce, Decision::Approve, &started.number)
            )
            .await,
        Err(RespondError::Refused)
    );
}

#[quench_test::test]
async fn a_disabled_account_is_refused() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    let mut user = seed(&db, "alice").await;
    let phone = enrolled(&store, &db, "alice").await;
    user.disabled_at = Some(Time::now());
    db.repository::<User>().update(&user).await.unwrap();
    let started = store.start("1.1.1.1", "x").await.unwrap();
    let nonce = view(&store, &started.id).await.nonce;
    assert_eq!(
        store
            .respond(
                &db,
                ORIGIN,
                &phone.answer(&started.id, &nonce, Decision::Approve, &started.number)
            )
            .await,
        Err(RespondError::Refused)
    );
}

#[quench_test::test]
async fn an_unconfirmed_address_is_refused_like_at_the_password_login() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    let mut user = seed(&db, "alice").await;
    let phone = enrolled(&store, &db, "alice").await;
    user.email = Some("alice@example.org".to_string());
    user.email_verified_at = None;
    db.repository::<User>().update(&user).await.unwrap();
    let started = store.start("1.1.1.1", "x").await.unwrap();
    let nonce = view(&store, &started.id).await.nonce;
    assert_eq!(
        store
            .respond(
                &db,
                ORIGIN,
                &phone.answer(&started.id, &nonce, Decision::Approve, &started.number)
            )
            .await,
        Err(RespondError::Refused)
    );
}

#[quench_test::test]
async fn a_password_lockout_does_not_stop_the_phone_nor_does_the_phone_clear_it() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    let mut user = seed(&db, "alice").await;
    let phone = enrolled(&store, &db, "alice").await;
    user.failed_login_attempts = 5;
    user.locked_until = Some(Time::now() + quench_core::time::Duration::seconds(600));
    db.repository::<User>().update(&user).await.unwrap();
    let started = store.start("1.1.1.1", "x").await.unwrap();
    let nonce = view(&store, &started.id).await.nonce;
    store
        .respond(
            &db,
            ORIGIN,
            &phone.answer(&started.id, &nonce, Decision::Approve, &started.number),
        )
        .await
        .expect("a locked password does not lock the phone");
    let after = db
        .repository::<User>()
        .read("alice")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        after.failed_login_attempts, 5,
        "the password counter is left alone"
    );
    assert!(after.locked_until.is_some());
}

// -----------------------------------------------------------------
// expiry
// -----------------------------------------------------------------

#[quench_test::test]
async fn an_old_challenge_cannot_be_answered_or_collected() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let phone = enrolled(&store, &db, "alice").await;
    let started = store
        .start_at("1.1.1.1", "x", Time::now().timestamp() - 500)
        .await
        .unwrap();
    assert!(store.view(&started.id).await.is_none());
    assert_eq!(
        store
            .respond(
                &db,
                ORIGIN,
                &phone.answer(&started.id, "whatever", Decision::Approve, &started.number)
            )
            .await,
        Err(RespondError::Expired)
    );
    assert_eq!(
        store
            .redeem(&started.id, &started.poll_secret)
            .await
            .unwrap(),
        Redeemed::Unknown
    );
}

// -----------------------------------------------------------------
// enrolment
// -----------------------------------------------------------------

#[quench_test::test]
async fn an_enrolment_needs_proof_that_the_phone_holds_the_key_and_a_bad_proof_keeps_the_code() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let code = store.begin_enrol("alice", "Pixel").await.unwrap();
    let key = SigningKey::generate();
    let public_key = URL_SAFE_NO_PAD.encode(key.public_key());

    // Somebody presents a key they do not hold (someone else's public key, a signature by another key).
    let impostor = SigningKey::generate();
    let bad = URL_SAFE_NO_PAD.encode(impostor.sign(&enrol_message(ORIGIN, &code, &public_key)));
    assert_eq!(
        store
            .enrol(&db, ORIGIN, &code, &public_key, &bad)
            .await
            .unwrap_err(),
        EnrolError::BadProof
    );

    let good = URL_SAFE_NO_PAD.encode(key.sign(&enrol_message(ORIGIN, &code, &public_key)));
    let device = store
        .enrol(&db, ORIGIN, &code, &public_key, &good)
        .await
        .expect("the code was not spent");
    assert_eq!(device.username, "alice");
    assert_eq!(device.name, "Pixel");
    assert_eq!(
        store
            .enrol(&db, ORIGIN, &code, &public_key, &good)
            .await
            .unwrap_err(),
        EnrolError::BadCode,
        "one code, one phone"
    );
}

#[quench_test::test]
async fn a_sign_in_signature_is_no_enrolment_proof() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let code = store.begin_enrol("alice", "Pixel").await.unwrap();
    let key = SigningKey::generate();
    let public_key = URL_SAFE_NO_PAD.encode(key.public_key());
    // The sign-in message built to look as close as it can.
    let wrong_context = signin_message(ORIGIN, &code, &public_key, "x", Decision::Approve, "12");
    let signature = URL_SAFE_NO_PAD.encode(key.sign(&wrong_context));
    assert_eq!(
        store
            .enrol(&db, ORIGIN, &code, &public_key, &signature)
            .await
            .unwrap_err(),
        EnrolError::BadProof
    );
}

#[quench_test::test]
async fn an_enrolment_is_bound_to_this_server() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let code = store.begin_enrol("alice", "Pixel").await.unwrap();
    let key = SigningKey::generate();
    let public_key = URL_SAFE_NO_PAD.encode(key.public_key());
    let signature = URL_SAFE_NO_PAD.encode(key.sign(&enrol_message(
        "https://evil.example",
        &code,
        &public_key,
    )));
    assert_eq!(
        store
            .enrol(&db, ORIGIN, &code, &public_key, &signature)
            .await
            .unwrap_err(),
        EnrolError::BadProof
    );
}

#[quench_test::test]
async fn a_key_cannot_be_enrolled_twice_not_even_on_another_account() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    seed(&db, "bob").await;
    let first = enrolled(&store, &db, "alice").await;
    let code = store.begin_enrol("bob", "Pixel").await.unwrap();
    let public_key = URL_SAFE_NO_PAD.encode(first.key.public_key());
    let proof = URL_SAFE_NO_PAD.encode(first.key.sign(&enrol_message(ORIGIN, &code, &public_key)));
    assert_eq!(
        store
            .enrol(&db, ORIGIN, &code, &public_key, &proof)
            .await
            .unwrap_err(),
        EnrolError::Duplicate
    );
}

#[quench_test::test]
async fn an_account_holds_a_bounded_number_of_phones() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    for _ in 0..MAX_DEVICES {
        enrolled(&store, &db, "alice").await;
    }
    let code = store.begin_enrol("alice", "One too many").await.unwrap();
    let key = SigningKey::generate();
    let public_key = URL_SAFE_NO_PAD.encode(key.public_key());
    let proof = URL_SAFE_NO_PAD.encode(key.sign(&enrol_message(ORIGIN, &code, &public_key)));
    assert_eq!(
        store
            .enrol(&db, ORIGIN, &code, &public_key, &proof)
            .await
            .unwrap_err(),
        EnrolError::TooMany
    );
}

#[quench_test::test]
async fn an_enrolment_code_for_an_account_disabled_since_is_refused() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    let mut user = seed(&db, "alice").await;
    let code = store.begin_enrol("alice", "Pixel").await.unwrap();
    user.disabled_at = Some(Time::now());
    db.repository::<User>().update(&user).await.unwrap();
    let key = SigningKey::generate();
    let public_key = URL_SAFE_NO_PAD.encode(key.public_key());
    let proof = URL_SAFE_NO_PAD.encode(key.sign(&enrol_message(ORIGIN, &code, &public_key)));
    assert_eq!(
        store
            .enrol(&db, ORIGIN, &code, &public_key, &proof)
            .await
            .unwrap_err(),
        EnrolError::BadCode
    );
}

#[quench_test::test]
async fn a_guessed_code_enrols_nothing() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let key = SigningKey::generate();
    let public_key = URL_SAFE_NO_PAD.encode(key.public_key());
    for code in ["", "x", "a\nb", &"y".repeat(300)] {
        let proof = URL_SAFE_NO_PAD.encode(key.sign(&enrol_message(ORIGIN, code, &public_key)));
        assert!(
            store
                .enrol(&db, ORIGIN, code, &public_key, &proof)
                .await
                .is_err()
        );
    }
    let code = "A".repeat(43);
    let proof = URL_SAFE_NO_PAD.encode(key.sign(&enrol_message(ORIGIN, &code, &public_key)));
    assert_eq!(
        store
            .enrol(&db, ORIGIN, &code, &public_key, &proof)
            .await
            .unwrap_err(),
        EnrolError::BadCode
    );
}

// -----------------------------------------------------------------
// small things
// -----------------------------------------------------------------

#[quench_test::test]
fn identifiers_cannot_carry_separators() {
    assert!(is_token("abc-DEF_123"));
    for bad in ["", "a b", "a\nb", "a:b", "a/b", "é", &"x".repeat(129)] {
        assert!(!is_token(bad), "{bad:?}");
    }
}

#[quench_test::test]
fn device_names_are_short_plain_text() {
    assert!(valid_name("Pawel's Pixel".replace('\'', "").as_str()));
    for bad in ["", "   ", "<b>", "a\nb", &"n".repeat(41)] {
        assert!(!valid_name(bad), "{bad:?}");
    }
}

#[quench_test::test]
fn the_signed_message_names_every_part_in_order() {
    let m = String::from_utf8(signin_message(
        "https://h",
        "dev",
        "chal",
        "non",
        Decision::Approve,
        "42",
    ))
    .unwrap();
    assert_eq!(
        m,
        "forge-phone-signin/v1\nhttps://h\ndev\nchal\nnon\napprove\n42"
    );
    let e = String::from_utf8(enrol_message("https://h", "code", "key")).unwrap();
    assert_eq!(e, "forge-phone-enrol/v1\nhttps://h\ncode\nkey");
}

#[quench_test::test]
async fn sessions_a_device_approved_can_be_listed_and_forgotten() {
    let store = PhoneStore::in_memory();
    store.link_session("dev1", "sid-a", 60).await.unwrap();
    store.link_session("dev1", "sid-b", 60).await.unwrap();
    store.link_session("dev2", "sid-c", 60).await.unwrap();
    let mut mine = store.linked_sessions("dev1").await.unwrap();
    mine.sort();
    assert_eq!(mine, vec!["sid-a".to_string(), "sid-b".to_string()]);
    store.forget_sessions("dev1").await.unwrap();
    assert_eq!(
        store.linked_sessions("dev1").await.unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(store.linked_sessions("dev2").await.unwrap().len(), 1);
}

#[quench_test::test]
async fn somebody_with_only_the_id_learns_nothing_about_a_waiting_or_denied_challenge() {
    let (db, store) = (db().await, PhoneStore::in_memory());
    seed(&db, "alice").await;
    let phone = enrolled(&store, &db, "alice").await;
    let started = store.start("1.1.1.1", "x").await.unwrap();

    // Waiting: the id and a wrong secret cannot even tell that it is still open.
    assert_eq!(
        store.redeem(&started.id, "not-the-secret").await.unwrap(),
        Redeemed::Unknown
    );
    assert_eq!(
        store
            .redeem(&started.id, &started.poll_secret)
            .await
            .unwrap(),
        Redeemed::Pending
    );

    // Denied: a wrong secret neither sees the denial nor uses it up for the real asker.
    let nonce = view(&store, &started.id).await.nonce;
    store
        .respond(
            &db,
            ORIGIN,
            &phone.answer(&started.id, &nonce, Decision::Deny, ""),
        )
        .await
        .unwrap();
    assert_eq!(
        store.redeem(&started.id, "not-the-secret").await.unwrap(),
        Redeemed::Unknown
    );
    assert_eq!(
        store
            .redeem(&started.id, &started.poll_secret)
            .await
            .unwrap(),
        Redeemed::Denied
    );
}
