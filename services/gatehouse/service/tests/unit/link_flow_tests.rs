//! Verification and reset links through the real sender: the page asks, `SmtpSender` delivers to a local SMTP server, the
//! link is read out of the message that arrived, and following it goes through the routes.

use super::email_tests::{fake_server, sender_for};
use gatehouse_service::email::Sender;
use gatehouse_service::realm;
use gatehouse_service::tokens::{PURPOSE_RESET_PASSWORD, PURPOSE_VERIFY_EMAIL, VerificationTokens};
use gatehouse_service::ui::pages::reset::reset_subject;
use gatehouse_service::{PublicBase, RateLimiter};
use quench_auth::domain::session::SessionDb;
use quench_cache::CacheStore;
use quench_core::bytes::Bytes;
use quench_db::prelude::Db;
use quench_http::di::{Container, ContainerBuilder};
use quench_http::endpoint::Endpoint;
use quench_http::http::{HeaderMap, Method, StatusCode, Uri};
use quench_http::prelude::Request;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const BASE: &str = "https://mail.example.test";

struct Estate {
    app: Arc<dyn Endpoint>,
    container: Arc<Container>,
    db: Db,
    tokens: Arc<VerificationTokens>,
    mails: Arc<Mutex<Vec<String>>>,
}

async fn estate() -> Estate {
    gatehouse_service::ui::pages::register::register_routes();
    gatehouse_service::ui::pages::reset::register_routes();
    let (port, mails) = fake_server().await;
    let mailer: Arc<dyn Sender> = Arc::new(sender_for(port));
    let db = Db::connect("").await.expect("in-memory db");
    let tokens = Arc::new(VerificationTokens::in_memory());
    let container = ContainerBuilder::new()
        .provide(db.clone())
        .provide(mailer)
        .provide(super::email_tests::empty_catalog())
        .provide(PublicBase::resolve(BASE, ""))
        .provide(RateLimiter::in_memory())
        .provide_arc(tokens.clone())
        .provide_arc(SessionDb::init(CacheStore::in_memory()))
        .build()
        .await
        .unwrap();
    Estate {
        app: quench_starter::http::discover_and_mount("/"),
        container: Arc::new(container),
        db,
        tokens,
        mails,
    }
}

impl Estate {
    /// Sends one request and returns where it redirects to.
    async fn go(&self, method: Method, path: &str, form: &[(&str, &str)]) -> String {
        let body = quench_serde::urlencoded::to_string(form).unwrap();
        let request = Request::new(
            method,
            path.parse::<Uri>().unwrap(),
            HeaderMap::new(),
            quench_http::body::InboundBody::from_bytes(Bytes::from(body)),
            self.container.clone(),
        );
        let response = self.app.call(request).await;
        assert_eq!(response.status(), StatusCode::FOUND, "{path}");
        let headers = response.into_inner().headers;
        headers
            .get("location")
            .expect("location header")
            .to_str()
            .unwrap()
            .to_string()
    }

    async fn register(&self) {
        let target = self
            .go(
                Method::POST,
                "/ui/register",
                &[
                    ("username", "alice"),
                    ("password", "correct-horse"),
                    ("email", "alice@example.test"),
                ],
            )
            .await;
        assert!(target.contains("registered=1"), "{target}");
    }

    /// The path and query of the link holding `page` in the last message that arrived, as its reader would follow it.
    fn mailed_link(&self, page: &str) -> String {
        let mail = self.mails.lock().unwrap().last().expect("a mail").clone();
        // Quoted-printable folds long lines and writes `=` as `=3D`; a plain body has neither.
        let text = mail.replace("=\r\n", "").replace("=3D", "=");
        let start = text
            .find(&format!("{BASE}/ui/{page}?token="))
            .unwrap_or_else(|| panic!("no {page} link in {text}"));
        text[start + BASE.len()..]
            .chars()
            .take_while(|c| !c.is_whitespace() && !matches!(c, '"' | '<' | '>'))
            .collect()
    }

    async fn verified(&self) -> bool {
        realm::get(&self.db, "alice")
            .await
            .unwrap()
            .email_verified_at
            .is_some()
    }

    async fn password_is(&self, password: &str) -> bool {
        realm::get(&self.db, "alice")
            .await
            .unwrap()
            .verify_password(password)
    }

    async fn reset_to(&self, link: &str, password: &str) -> String {
        let token = link.split_once("token=").expect("a token").1;
        self.go(
            Method::POST,
            "/ui/reset-password",
            &[("token", token), ("password", password)],
        )
        .await
    }
}

#[quench_test::test]
async fn a_mailed_verification_link_works_once() {
    let estate = estate().await;
    estate.register().await;
    assert!(!estate.verified().await);
    let link = estate.mailed_link("verify");

    let first = estate.go(Method::GET, &link, &[]).await;
    assert!(first.contains("verified=1"), "{first}");
    assert!(estate.verified().await);

    let again = estate.go(Method::GET, &link, &[]).await;
    assert!(again.contains("ui_login_verify_invalid"), "{again}");
}

#[quench_test::test]
async fn a_mailed_reset_link_works_once() {
    let estate = estate().await;
    estate.register().await;
    estate
        .go(
            Method::POST,
            "/ui/forgot-password",
            &[("username", "alice")],
        )
        .await;
    let link = estate.mailed_link("reset-password");

    let first = estate.reset_to(&link, "battery-staple").await;
    assert!(first.contains("reset=1"), "{first}");

    let again = estate.reset_to(&link, "someone-elses").await;
    assert!(again.contains("ui_login_reset_invalid"), "{again}");
    assert!(estate.password_is("battery-staple").await);
}

#[quench_test::test]
async fn an_expired_link_does_nothing() {
    let estate = estate().await;
    estate.register().await;
    // The pages give links a day and an hour; these last a second, and are otherwise what the mails carry.
    let verify = estate
        .tokens
        .issue(PURPOSE_VERIFY_EMAIL, "alice", 1)
        .await
        .unwrap();
    let subject = reset_subject(&realm::get(&estate.db, "alice").await.unwrap());
    let reset = estate
        .tokens
        .issue(PURPOSE_RESET_PASSWORD, &subject, 1)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(2100)).await;

    let target = estate
        .go(Method::GET, &format!("/ui/verify?token={verify}"), &[])
        .await;
    assert!(target.contains("ui_login_verify_invalid"), "{target}");
    assert!(!estate.verified().await);

    let target = estate
        .reset_to(&format!("token={reset}"), "battery-staple")
        .await;
    assert!(target.contains("ui_login_reset_invalid"), "{target}");
    assert!(estate.password_is("correct-horse").await);
}

#[quench_test::test]
async fn using_one_reset_link_ends_the_others() {
    let estate = estate().await;
    estate.register().await;
    let ask = || {
        estate.go(
            Method::POST,
            "/ui/forgot-password",
            &[("username", "alice")],
        )
    };
    ask().await;
    let older = estate.mailed_link("reset-password");
    ask().await;
    let newer = estate.mailed_link("reset-password");
    assert_ne!(older, newer);

    let used = estate.reset_to(&newer, "battery-staple").await;
    assert!(used.contains("reset=1"), "{used}");

    let left = estate.reset_to(&older, "someone-elses").await;
    assert!(left.contains("ui_login_reset_invalid"), "{left}");
    assert!(estate.password_is("battery-staple").await);

    // A link asked for afterwards is a good one.
    ask().await;
    let link = estate.mailed_link("reset-password");
    let again = estate.reset_to(&link, "tractor-orbit").await;
    assert!(again.contains("reset=1"), "{again}");
}

/// Not only a reset: a password changed on the account page leaves no old link to change it back with.
#[quench_test::test]
async fn a_password_changed_otherwise_ends_the_reset_links() {
    let estate = estate().await;
    estate.register().await;
    estate
        .go(
            Method::POST,
            "/ui/forgot-password",
            &[("username", "alice")],
        )
        .await;
    let link = estate.mailed_link("reset-password");
    let sessions = SessionDb::init(CacheStore::in_memory());
    realm::change_password(
        &estate.db,
        &super::email_tests::empty_catalog(),
        &sessions,
        "alice",
        "correct-horse",
        "changed-by-hand",
    )
    .await
    .unwrap();

    let target = estate.reset_to(&link, "someone-elses").await;
    assert!(target.contains("ui_login_reset_invalid"), "{target}");
    assert!(estate.password_is("changed-by-hand").await);
}
