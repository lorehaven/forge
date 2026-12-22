use gatehouse_service::PhoneStore;
use gatehouse_service::PublicBase;
use gatehouse_service::api::phone::*;
use gatehouse_service::api::users::SubjectClaims;
use gatehouse_service::email::Sender;
use gatehouse_service::phone::{Decision, DeviceRow, Respond, enrol_message, signin_message};
use gatehouse_service::ratelimit::{ClientIp, RateLimiter};
use gatehouse_service::test_support::RecordingSender;
use quench_auth::domain::auth::{Permissions, Role, User};
use quench_auth::domain::jwt::{Claims, JwtConfig};
use quench_auth::domain::session::SessionDb;
use quench_cache::CacheStore;
use quench_core::base64::URL_SAFE_NO_PAD;
use quench_core::time::Time;
use quench_crypto::ed25519::SigningKey;
use quench_db::prelude::{Crud, Db};
use quench_http::http::StatusCode;
use quench_http::prelude::{Inject, Json};
use quench_http::response::Response;
use std::sync::Arc;

const BASE: &str = "https://ennor.ddns.net";

struct World {
    db: Arc<Db>,
    store: Arc<PhoneStore>,
    limiter: Arc<RateLimiter>,
    config: Arc<JwtConfig>,
    sessions: Arc<SessionDb>,
    base: Arc<PublicBase>,
    mail: Arc<RecordingSender>,
}

impl World {
    async fn new() -> Self {
        quench_core::env::set("GATEHOUSE_KEY_ENCRYPTION_KEY", "test-key-material");
        Self {
            db: Arc::new(Db::connect("").await.expect("db")),
            store: Arc::new(PhoneStore::in_memory()),
            limiter: Arc::new(RateLimiter::in_memory()),
            config: Arc::new(JwtConfig::for_tests_with_signing()),
            sessions: SessionDb::init(CacheStore::in_memory()),
            base: Arc::new(PublicBase::resolve(BASE, "")),
            mail: Arc::new(RecordingSender::default()),
        }
    }

    fn mailer(&self) -> Arc<Arc<dyn Sender>> {
        let sender: Arc<dyn Sender> = self.mail.clone();
        Arc::new(sender)
    }

    async fn user(&self, name: &str) {
        let user = User::new(
            name.to_string(),
            "password123".to_string(),
            vec![Role::User],
            Permissions::new(),
            None,
        )
        .unwrap();
        self.db.repository::<User>().create(&user).await.unwrap();
    }
}

fn ip(n: u8) -> ClientIp {
    ClientIp(format!("203.0.113.{n}"))
}

fn session_of(name: &str) -> SubjectClaims {
    SubjectClaims(Claims::for_audiences(
        name.to_string(),
        vec!["gatehouse".to_string()],
        "user".to_string(),
        Some("a-session".to_string()),
        900,
    ))
}

async fn json(response: Response) -> (StatusCode, quench_serde::Value) {
    let status = response.status();
    let bytes = response
        .into_inner()
        .body
        .collect_limited(usize::MAX)
        .await
        .expect("body");
    let value = quench_serde::json::from_slice(&bytes).unwrap_or(quench_serde::Value::Null);
    (status, value)
}

fn text(value: &quench_serde::Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_string()
}

async fn begin(
    w: &World,
    name: &str,
    label: &str,
    password: &str,
) -> (StatusCode, quench_serde::Value) {
    json(
        enrol_begin(
            session_of(name),
            ip(1),
            Json(EnrolBegin {
                name: label.to_string(),
                password: password.to_string(),
            }),
            Inject(w.db.clone()),
            Inject(w.store.clone()),
            Inject(w.limiter.clone()),
            Inject(w.base.clone()),
        )
        .await,
    )
    .await
}

struct Phone {
    key: SigningKey,
    device_id: String,
}

async fn enrol(w: &World, name: &str) -> Phone {
    let (status, started) = begin(w, name, "Pixel", "password123").await;
    assert_eq!(status, StatusCode::CREATED, "{started:?}");
    let code = text(&started, "code");
    let key = SigningKey::generate();
    let public_key = URL_SAFE_NO_PAD.encode(key.public_key());
    let signature = URL_SAFE_NO_PAD.encode(key.sign(&enrol_message(BASE, &code, &public_key)));
    let (status, enrolled) = json(
        enrol_finish(
            ip(2),
            Json(EnrolFinish {
                code,
                public_key,
                signature,
            }),
            Inject(w.db.clone()),
            Inject(w.store.clone()),
            Inject(w.limiter.clone()),
            Inject(w.base.clone()),
            Inject(w.mailer()),
        )
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{enrolled:?}");
    Phone {
        key,
        device_id: text(&enrolled, "device_id"),
    }
}

struct Screen {
    id: String,
    secret: String,
    number: String,
}

async fn start_screen(w: &World, from: ClientIp) -> (StatusCode, Screen) {
    let (status, v) = json(
        start(
            from,
            UserAgent("Firefox".to_string()),
            Inject(w.store.clone()),
            Inject(w.limiter.clone()),
            Inject(w.base.clone()),
        )
        .await,
    )
    .await;
    (
        status,
        Screen {
            id: text(&v, "id"),
            secret: text(&v, "poll_secret"),
            number: text(&v, "number"),
        },
    )
}

async fn nonce_of(w: &World, id: &str) -> String {
    let (status, v) = json(
        challenge(
            ip(3),
            quench_http::prelude::Path(id.to_string()),
            Inject(w.store.clone()),
            Inject(w.limiter.clone()),
        )
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    text(&v, "nonce")
}

fn answer(
    phone: &Phone,
    screen: &Screen,
    nonce: &str,
    decision: Decision,
    number: &str,
) -> Respond {
    let message = signin_message(BASE, &phone.device_id, &screen.id, nonce, decision, number);
    Respond {
        id: screen.id.clone(),
        device_id: phone.device_id.clone(),
        decision: decision.as_str().to_string(),
        number: number.to_string(),
        signature: URL_SAFE_NO_PAD.encode(phone.key.sign(&message)),
    }
}

async fn send(w: &World, from: ClientIp, a: Respond) -> StatusCode {
    respond(
        from,
        Json(a),
        Inject(w.db.clone()),
        Inject(w.store.clone()),
        Inject(w.limiter.clone()),
        Inject(w.base.clone()),
    )
    .await
    .status()
}

fn redeem_request(screen: &Screen) -> RedeemRequest {
    RedeemRequest {
        id: screen.id.clone(),
        poll_secret: screen.secret.clone(),
        client: None,
        redirect: None,
    }
}

async fn collect_json(w: &World, request: RedeemRequest) -> (StatusCode, quench_serde::Value) {
    json(
        redeem(
            ip(4),
            Json(request),
            Inject(w.config.clone()),
            Inject(w.db.clone()),
            Inject(w.sessions.clone()),
            Inject(w.store.clone()),
            Inject(w.limiter.clone()),
        )
        .await,
    )
    .await
}

async fn approve(w: &World, phone: &Phone) -> Screen {
    let (_, screen) = start_screen(w, ip(5)).await;
    let nonce = nonce_of(w, &screen.id).await;
    let status = send(
        w,
        ip(6),
        answer(phone, &screen, &nonce, Decision::Approve, &screen.number),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    screen
}

// -----------------------------------------------------------------
// the whole thing, end to end
// -----------------------------------------------------------------

#[quench_test::test]
async fn a_phone_signs_a_browser_in_and_revoking_it_ends_that_session() {
    let w = World::new().await;
    w.user("alice").await;
    let phone = enrol(&w, "alice").await;

    let screen = approve(&w, &phone).await;
    let (status, tokens) = collect_json(&w, redeem_request(&screen)).await;
    assert_eq!(status, StatusCode::OK, "{tokens:?}");
    // An app is told whose session it got: the person typed no name.
    assert_eq!(text(&tokens, "username"), "alice");
    let claims = w
        .config
        .decode_claims(&text(&tokens, "access_token"))
        .await
        .expect("a real token");
    assert_eq!(claims.sub, "alice");
    let sid = claims.sid.clone().expect("a session");
    assert!(w.sessions.is_active(&sid, "alice").await.unwrap());

    // The list shows the phone; removing it ends the session it started.
    let (status, listed) =
        json(list_devices(session_of("alice"), Inject(w.db.clone())).await).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed.as_array().map(Vec::len), Some(1));
    let removed = remove_device(
        session_of("alice"),
        quench_http::prelude::Path(phone.device_id.clone()),
        Inject(w.db.clone()),
        Inject(w.store.clone()),
        Inject(w.sessions.clone()),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    assert!(
        !w.sessions.is_active(&sid, "alice").await.unwrap(),
        "the session the phone started is over"
    );

    // And the revoked phone signs nobody in again.
    let again = start_screen(&w, ip(7)).await.1;
    let nonce = nonce_of(&w, &again.id).await;
    assert_eq!(
        send(
            &w,
            ip(7),
            answer(&phone, &again, &nonce, Decision::Approve, &again.number)
        )
        .await,
        StatusCode::FORBIDDEN
    );
}

#[quench_test::test]
async fn the_browser_collects_cookies_and_a_safe_redirect() {
    let w = World::new().await;
    w.user("alice").await;
    let phone = enrol(&w, "alice").await;
    let screen = approve(&w, &phone).await;
    let mut request = redeem_request(&screen);
    request.redirect = Some("https://evil.example/steal".to_string());
    let response = redeem_ui(
        ip(4),
        Json(request),
        Inject(w.config.clone()),
        Inject(w.db.clone()),
        Inject(w.sessions.clone()),
        Inject(w.store.clone()),
        Inject(w.limiter.clone()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let parts = response.into_inner();
    assert!(parts.headers.get_all("set-cookie").count() >= 2);
    let bytes = parts.body.collect_limited(usize::MAX).await.unwrap();
    let body = String::from_utf8_lossy(&bytes).to_string();
    assert!(body.contains("approved"));
    assert!(!body.contains("evil.example"), "an open redirect: {body}");
}

#[quench_test::test]
async fn a_screen_that_is_still_waiting_is_told_so_and_a_denial_is_reported() {
    let w = World::new().await;
    w.user("alice").await;
    let phone = enrol(&w, "alice").await;
    let (_, screen) = start_screen(&w, ip(5)).await;
    assert_eq!(
        collect_json(&w, redeem_request(&screen)).await.0,
        StatusCode::ACCEPTED
    );

    let nonce = nonce_of(&w, &screen.id).await;
    assert_eq!(
        send(
            &w,
            ip(6),
            answer(&phone, &screen, &nonce, Decision::Deny, "")
        )
        .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        collect_json(&w, redeem_request(&screen)).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        collect_json(&w, redeem_request(&screen)).await.0,
        StatusCode::NOT_FOUND
    );
}

#[quench_test::test]
async fn the_wrong_secret_gets_nothing_and_no_session_exists_afterwards() {
    let w = World::new().await;
    w.user("alice").await;
    let phone = enrol(&w, "alice").await;
    let screen = approve(&w, &phone).await;
    let mut thief = redeem_request(&screen);
    thief.poll_secret = "guess".to_string();
    let (status, body) = collect_json(&w, thief).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body["access_token"].is_null());
    assert_eq!(w.sessions.sessions_for("alice").await.unwrap().len(), 0);
}

// -----------------------------------------------------------------
// the account may change between the approval and the collect
// -----------------------------------------------------------------

#[quench_test::test]
async fn a_phone_revoked_after_approving_but_before_collecting_signs_nobody_in() {
    let w = World::new().await;
    w.user("alice").await;
    let phone = enrol(&w, "alice").await;
    let screen = approve(&w, &phone).await;

    let mut row =
        w.db.repository::<DeviceRow>()
            .read(&phone.device_id)
            .await
            .unwrap()
            .unwrap();
    row.revoked_at = Some(Time::now());
    w.db.repository::<DeviceRow>().update(&row).await.unwrap();

    let (status, body) = collect_json(&w, redeem_request(&screen)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body["access_token"].is_null());
    assert_eq!(w.sessions.sessions_for("alice").await.unwrap().len(), 0);
}

#[quench_test::test]
async fn an_account_disabled_after_approving_but_before_collecting_signs_nobody_in() {
    let w = World::new().await;
    w.user("alice").await;
    let phone = enrol(&w, "alice").await;
    let screen = approve(&w, &phone).await;

    let mut user =
        w.db.repository::<User>()
            .read("alice")
            .await
            .unwrap()
            .unwrap();
    user.disabled_at = Some(Time::now());
    w.db.repository::<User>().update(&user).await.unwrap();

    assert_eq!(
        collect_json(&w, redeem_request(&screen)).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(w.sessions.sessions_for("alice").await.unwrap().len(), 0);
}

// -----------------------------------------------------------------
// apps
// -----------------------------------------------------------------

#[quench_test::test]
async fn an_app_gets_its_one_long_lived_session_and_a_bad_client_name_is_refused() {
    let w = World::new().await;
    w.user("alice").await;
    let phone = enrol(&w, "alice").await;

    let screen = approve(&w, &phone).await;
    let mut bad = redeem_request(&screen);
    bad.client = Some("not a name!".to_string());
    assert_eq!(collect_json(&w, bad).await.0, StatusCode::BAD_REQUEST);
    // The refusal did not spend the approval.
    let mut app = redeem_request(&screen);
    app.client = Some("daybook-android".to_string());
    let (status, _) = collect_json(&w, app).await;
    assert_eq!(status, StatusCode::OK);

    let screen = approve(&w, &phone).await;
    let mut app = redeem_request(&screen);
    app.client = Some("daybook-android".to_string());
    assert_eq!(collect_json(&w, app).await.0, StatusCode::OK);
    assert_eq!(
        w.sessions.sessions_for("alice").await.unwrap().len(),
        1,
        "one session per app"
    );
}

// -----------------------------------------------------------------
// enrolling needs the password, and a session
// -----------------------------------------------------------------

#[quench_test::test]
async fn adding_a_phone_needs_the_password_again_a_real_session_and_a_sane_name() {
    let w = World::new().await;
    w.user("alice").await;

    assert_eq!(
        begin(&w, "alice", "Pixel", "wrong").await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        begin(&w, "alice", "<script>", "password123").await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        begin(&w, "alice", "Pixel", "password123").await.0,
        StatusCode::CREATED
    );

    // A token with no session behind it (an application token, say) cannot add a phone.
    let no_session = SubjectClaims(Claims::for_audiences(
        "alice".to_string(),
        vec!["gatehouse".to_string()],
        "user".to_string(),
        None,
        900,
    ));
    let response = enrol_begin(
        no_session,
        ip(1),
        Json(EnrolBegin {
            name: "Pixel".to_string(),
            password: "password123".to_string(),
        }),
        Inject(w.db.clone()),
        Inject(w.store.clone()),
        Inject(w.limiter.clone()),
        Inject(w.base.clone()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[quench_test::test]
async fn wrong_passwords_at_enrolment_count_toward_the_account_lockout() {
    let w = World::new().await;
    w.user("alice").await;
    for _ in 0..5 {
        assert_eq!(
            begin(&w, "alice", "Pixel", "nope").await.0,
            StatusCode::FORBIDDEN
        );
    }
    let user =
        w.db.repository::<User>()
            .read("alice")
            .await
            .unwrap()
            .unwrap();
    assert!(
        user.is_locked(),
        "a hijacked session must not be able to guess the password here for free"
    );
}

#[quench_test::test]
async fn somebody_elses_phone_cannot_be_removed() {
    let w = World::new().await;
    w.user("alice").await;
    w.user("mallory").await;
    let phone = enrol(&w, "alice").await;
    let response = remove_device(
        session_of("mallory"),
        quench_http::prelude::Path(phone.device_id.clone()),
        Inject(w.db.clone()),
        Inject(w.store.clone()),
        Inject(w.sessions.clone()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let row =
        w.db.repository::<DeviceRow>()
            .read(&phone.device_id)
            .await
            .unwrap()
            .unwrap();
    assert!(row.is_usable());
}

// -----------------------------------------------------------------
// what the open routes give away, and how often they can be called
// -----------------------------------------------------------------

#[quench_test::test]
async fn what_the_phone_may_see_does_not_include_the_number_or_the_secret() {
    let w = World::new().await;
    let (_, screen) = start_screen(&w, ip(5)).await;
    let (status, v) = json(
        challenge(
            ip(3),
            quench_http::prelude::Path(screen.id.clone()),
            Inject(w.store.clone()),
            Inject(w.limiter.clone()),
        )
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let shown = format!("{v:?}");
    assert!(!shown.contains(&screen.secret));
    assert!(v["number"].is_null() && v["poll_secret"].is_null());
    assert_eq!(text(&v, "ip"), "203.0.113.5");

    let (status, _) = json(
        challenge(
            ip(3),
            quench_http::prelude::Path("no-such-challenge".to_string()),
            Inject(w.store.clone()),
            Inject(w.limiter.clone()),
        )
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[quench_test::test]
async fn one_client_cannot_open_challenges_without_end() {
    let w = World::new().await;
    let mut last = StatusCode::CREATED;
    for _ in 0..25 {
        last = start_screen(&w, ip(9)).await.0;
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
    // Somebody else is not affected.
    assert_eq!(start_screen(&w, ip(10)).await.0, StatusCode::CREATED);
}

#[quench_test::test]
async fn forged_answers_run_into_a_limit_and_then_even_the_real_phone_waits() {
    let w = World::new().await;
    w.user("alice").await;
    let phone = enrol(&w, "alice").await;
    let (_, screen) = start_screen(&w, ip(5)).await;
    let nonce = nonce_of(&w, &screen.id).await;

    let impostor = Phone {
        key: SigningKey::generate(),
        device_id: phone.device_id.clone(),
    };
    let mut seen = Vec::new();
    for _ in 0..15 {
        seen.push(
            send(
                &w,
                ip(66),
                answer(
                    &impostor,
                    &screen,
                    &nonce,
                    Decision::Approve,
                    &screen.number,
                ),
            )
            .await,
        );
    }
    assert_eq!(seen[0], StatusCode::UNAUTHORIZED);
    assert_eq!(*seen.last().unwrap(), StatusCode::TOO_MANY_REQUESTS);

    // Failures of one device are counted against the device too: the same phone's real answer, from elsewhere, is held.
    assert_eq!(
        send(
            &w,
            ip(67),
            answer(&phone, &screen, &nonce, Decision::Approve, &screen.number)
        )
        .await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[quench_test::test]
async fn polling_is_bounded_per_challenge() {
    let w = World::new().await;
    let (_, screen) = start_screen(&w, ip(5)).await;
    let mut last = StatusCode::ACCEPTED;
    for _ in 0..120 {
        last = collect_json(&w, redeem_request(&screen)).await.0;
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
}

#[quench_test::test]
async fn an_enrolment_code_is_no_good_to_somebody_without_the_key_even_in_the_open_route() {
    let w = World::new().await;
    w.user("alice").await;
    // A confirmed address: that is where the notice goes.
    let mut alice =
        w.db.repository::<User>()
            .read("alice")
            .await
            .unwrap()
            .unwrap();
    alice.email = Some("alice@example.org".to_string());
    alice.email_verified_at = Some(Time::now());
    w.db.repository::<User>().update(&alice).await.unwrap();
    let (_, started) = begin(&w, "alice", "Pixel", "password123").await;
    let code = text(&started, "code");
    let key = SigningKey::generate();
    let public_key = URL_SAFE_NO_PAD.encode(key.public_key());
    // A sniffed code with a proof by the wrong key.
    let stranger = SigningKey::generate();
    let bad = URL_SAFE_NO_PAD.encode(stranger.sign(&enrol_message(BASE, &code, &public_key)));
    let response = enrol_finish(
        ip(2),
        Json(EnrolFinish {
            code: code.clone(),
            public_key: public_key.clone(),
            signature: bad,
        }),
        Inject(w.db.clone()),
        Inject(w.store.clone()),
        Inject(w.limiter.clone()),
        Inject(w.base.clone()),
        Inject(w.mailer()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    // The owner of the code can still finish.
    let good = URL_SAFE_NO_PAD.encode(key.sign(&enrol_message(BASE, &code, &public_key)));
    let response = enrol_finish(
        ip(2),
        Json(EnrolFinish {
            code,
            public_key,
            signature: good,
        }),
        Inject(w.db.clone()),
        Inject(w.store.clone()),
        Inject(w.limiter.clone()),
        Inject(w.base.clone()),
        Inject(w.mailer()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let sent = w.mail.sent_of("phone-added");
    assert_eq!(
        sent.len(),
        1,
        "the account holder is told a phone was added"
    );
}

#[quench_test::test]
async fn forged_answers_across_many_devices_still_add_up_for_the_client() {
    // Each device stays below its own limit (10); the client as a whole must still be stopped.
    let w = World::new().await;
    w.user("alice").await;
    let mut phones = Vec::new();
    for _ in 0..4 {
        phones.push(enrol(&w, "alice").await);
    }
    let (_, screen) = start_screen(&w, ip(5)).await;
    let nonce = nonce_of(&w, &screen.id).await;
    let mut last = StatusCode::OK;
    for round in 0..9 {
        for phone in &phones {
            let impostor = Phone {
                key: SigningKey::generate(),
                device_id: phone.device_id.clone(),
            };
            last = send(
                &w,
                ip(66),
                answer(
                    &impostor,
                    &screen,
                    &nonce,
                    Decision::Approve,
                    &screen.number,
                ),
            )
            .await;
            if last == StatusCode::TOO_MANY_REQUESTS {
                assert!(
                    round >= 7,
                    "stopped only after about 30 failures, not earlier (round {round})"
                );
                return;
            }
        }
    }
    panic!("36 forged answers from one client were all let through; last status {last:?}");
}

#[quench_test::test]
async fn a_browser_cannot_ask_for_an_app_session() {
    let w = World::new().await;
    w.user("alice").await;
    let phone = enrol(&w, "alice").await;
    for _ in 0..2 {
        let screen = approve(&w, &phone).await;
        let mut request = redeem_request(&screen);
        request.client = Some("daybook-android".to_string());
        let response = redeem_ui(
            ip(4),
            Json(request),
            Inject(w.config.clone()),
            Inject(w.db.clone()),
            Inject(w.sessions.clone()),
            Inject(w.store.clone()),
            Inject(w.limiter.clone()),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
    }
    // Two ordinary sessions, not one replaced app session.
    assert_eq!(w.sessions.sessions_for("alice").await.unwrap().len(), 2);
}

#[quench_test::test]
async fn the_qr_links_carry_the_origin_and_the_id_the_phone_app_reads() {
    let w = World::new().await;
    w.user("alice").await;
    let (_, screen) = {
        let (status, v) = json(
            start(
                ip(9),
                UserAgent("Firefox".to_string()),
                Inject(w.store.clone()),
                Inject(w.limiter.clone()),
                Inject(w.base.clone()),
            )
            .await,
        )
        .await;
        (status, v)
    };
    let link = phone_signin_wire::Link::parse(&text(&screen, "link")).expect("the app can read it");
    let phone_signin_wire::Link::SignIn {
        origin, challenge, ..
    } = link
    else {
        panic!("a sign-in link");
    };
    assert_eq!((origin.as_str(), challenge), (BASE, text(&screen, "id")));

    let (status, v) = begin(&w, "alice", "Pixel", "password123").await;
    assert_eq!(status, StatusCode::CREATED);
    let link = phone_signin_wire::Link::parse(&text(&v, "link")).expect("the app can read it");
    let phone_signin_wire::Link::Enrol { origin, code, .. } = link else {
        panic!("an enrolment link");
    };
    assert_eq!((origin.as_str(), code), (BASE, text(&v, "code")));
    // The code itself is the web address of this server's page for the link, not the link.
    assert!(text(&v, "qr").starts_with("data:image/svg+xml;base64,"));
    let wire = phone_signin_wire::Link::parse(&text(&v, "link")).unwrap();
    let image = gatehouse_service::mfa::provisioning_qr_data_uri(&wire.to_web_url()).unwrap();
    assert_eq!(text(&v, "qr"), image);
    assert_ne!(
        image,
        gatehouse_service::mfa::provisioning_qr_data_uri(&text(&v, "link")).unwrap()
    );
}

#[quench_test::test]
async fn the_phone_app_enrols_and_signs_a_browser_in_through_the_real_handlers() {
    let w = World::new().await;
    w.user("alice").await;

    // Enrolling: the app reads the QR link, makes its key, and sends what the server asked for.
    let (status, v) = begin(&w, "alice", "Pixel", "password123").await;
    assert_eq!(status, StatusCode::CREATED);
    let enrolment =
        signet_core::begin_enrolment(&text(&v, "link")).expect("the app reads the link");
    let (status, enrolled) = json(
        enrol_finish(
            ip(2),
            Json(enrolment.request.clone()),
            Inject(w.db.clone()),
            Inject(w.store.clone()),
            Inject(w.limiter.clone()),
            Inject(w.base.clone()),
            Inject(w.mailer()),
        )
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{enrolled:?}");
    let seed = enrolment.seed.clone();
    let device = enrolment
        .finish(
            &text(&enrolled, "device_id"),
            &text(&enrolled, "name"),
            &text(&enrolled, "username"),
            "sealed",
        )
        .expect("what the server sent is plain");
    assert_eq!(device.username, "alice");

    // Signing in: a screen starts, the app opens its link, looks, and answers with the number typed.
    let (status, started) = json(
        start(
            ip(5),
            UserAgent("Firefox".to_string()),
            Inject(w.store.clone()),
            Inject(w.limiter.clone()),
            Inject(w.base.clone()),
        )
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = device
        .accept_link(&text(&started, "link"))
        .expect("this server's link");
    let (status, view) = json(
        challenge(
            ip(3),
            quench_http::prelude::Path(id.clone()),
            Inject(w.store.clone()),
            Inject(w.limiter.clone()),
        )
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let shown = phone_signin_wire::ChallengeView {
        id: text(&view, "id"),
        nonce: text(&view, "nonce"),
        ip: text(&view, "ip"),
        user_agent: text(&view, "user_agent"),
        expires_in: 100,
    };
    assert_eq!(shown.user_agent, "Firefox");
    let number = text(&started, "number");
    let answer = device
        .answer(&seed, &id, &shown, Decision::Approve, &number)
        .expect("two digits");
    assert_eq!(send(&w, ip(6), answer).await, StatusCode::NO_CONTENT);

    let redeem = RedeemRequest {
        id,
        poll_secret: text(&started, "poll_secret"),
        client: None,
        redirect: None,
    };
    let (status, tokens) = collect_json(&w, redeem).await;
    assert_eq!(status, StatusCode::OK, "{tokens:?}");
    assert_ne!(text(&tokens, "access_token"), "");
}
