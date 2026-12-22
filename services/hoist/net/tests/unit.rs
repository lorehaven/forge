// The custom harness does not set `cfg(test)`, so clippy no longer treats these files as test code.
#![allow(clippy::unwrap_used, clippy::too_many_lines)]

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use hoist_core::Artifact;
use hoist_net::{NetError, Session, login};

/// What the stand-in services remember.
#[derive(Default)]
struct State {
    access: String,
    refresh: String,
    issued: u32,
    catalog_status: u16,
    /// What the stand-in answers a phone sign-in's poll (0 approves it).
    phone_status: u16,
    /// What the stand-in answers on Entmoot (0 is `200`).
    public_status: u16,
    /// Whether the last file from the store came with an `Authorization` header.
    store_auth: Option<bool>,
    file: Vec<u8>,
    requests: Vec<String>,
}

fn respond(stream: &mut TcpStream, status: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

#[allow(
    clippy::significant_drop_tightening,
    reason = "the fake server answers each request from one consistent state, so it holds the lock to the end"
)]
fn serve(state: &Arc<Mutex<State>>, mut stream: TcpStream) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let (method, path) = {
        let mut parts = line.split_whitespace();
        (
            parts.next().unwrap_or("").to_string(),
            parts.next().unwrap_or("").to_string(),
        )
    };
    let (mut length, mut auth) = (0usize, String::new());
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).unwrap();
        if header.trim().is_empty() {
            break;
        }
        let lower = header.to_ascii_lowercase();
        if let Some(v) = lower.strip_prefix("content-length:") {
            length = v.trim().parse().unwrap();
        }
        if lower.starts_with("authorization:") {
            auth = header.split_once(':').unwrap().1.trim().to_string();
        }
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).unwrap();
    let body = String::from_utf8_lossy(&body).to_string();
    let mut s = state.lock().unwrap();
    s.requests.push(format!("{method} {path}"));
    let tokens = |s: &mut State| {
        s.issued += 1;
        s.access = format!("access-{}", s.issued);
        s.refresh = format!("refresh-{}", s.issued);
        format!(
            "{{\"access_token\":\"{}\",\"refresh_token\":\"{}\",\"token_type\":\"Bearer\",\"expires_in\":900}}",
            s.access, s.refresh
        )
    };
    match (method.as_str(), path.as_str()) {
        ("POST", "/gatehouse/api/v1/auth/login") if body.contains("\"mfa\"") => respond(
            &mut stream,
            "401 Unauthorized",
            b"{\"error\":\"mfa_required\"}",
        ),
        ("POST", "/gatehouse/api/v1/auth/login") if body.contains("\"locked\"") => respond(
            &mut stream,
            "401 Unauthorized",
            b"{\"error\":\"account_locked\"}",
        ),
        ("POST", "/gatehouse/api/v1/auth/login") if body.contains("\"disabled\"") => respond(
            &mut stream,
            "401 Unauthorized",
            b"{\"error\":\"account_disabled\"}",
        ),
        ("POST", "/gatehouse/api/v1/auth/login") if body.contains("\"unconfirmed\"") => respond(
            &mut stream,
            "401 Unauthorized",
            b"{\"error\":\"email_unverified\"}",
        ),
        ("POST", "/gatehouse/api/v1/auth/login") if body.contains("\"hunter2\"") => {
            let t = tokens(&mut s);
            respond(&mut stream, "200 OK", t.as_bytes());
        }
        ("POST", "/gatehouse/api/v1/auth/login") => respond(
            &mut stream,
            "401 Unauthorized",
            b"{\"error\":\"invalid_credentials\"}",
        ),
        ("POST", "/gatehouse/api/v1/auth/phone/start") => respond(
            &mut stream,
            "201 Created",
            br#"{"id":"c1","poll_secret":"s3cret","number":"42","expires_in":120,"link":"forge-phone://signin?c=c1","qr":""}"#,
        ),
        ("POST", "/gatehouse/api/v1/auth/phone/redeem") => match s.phone_status {
            0 => {
                // a phone sign-in's answer also says who signed in
                let t = tokens(&mut s).replace('}', ",\"username\":\"alice\"}");
                respond(&mut stream, "200 OK", t.as_bytes());
            }
            202 => respond(&mut stream, "202 Accepted", b"{\"state\":\"pending\"}"),
            _ => respond(&mut stream, "403 Forbidden", b"{\"state\":\"denied\"}"),
        },
        ("POST", "/gatehouse/api/v1/auth/refresh") => {
            // The refresh token rotates: only the latest is good.
            if body.contains(&format!("\"{}\"", s.refresh)) && !s.refresh.is_empty() {
                let t = tokens(&mut s);
                respond(&mut stream, "200 OK", t.as_bytes());
            } else {
                respond(&mut stream, "401 Unauthorized", b"{}");
            }
        }
        ("GET", p) if p.starts_with("/warehouse/api/v1/artifacts?") || p.contains("/download") => {
            if auth != format!("Bearer {}", s.access) {
                respond(&mut stream, "401 Unauthorized", b"{}");
            } else if p.contains("/download") {
                let file = s.file.clone();
                respond(&mut stream, "200 OK", &file);
            } else if s.catalog_status == 404 {
                respond(&mut stream, "404 Not Found", b"{}");
            } else {
                respond(&mut stream, "200 OK", ROWS.as_bytes());
            }
        }
        ("GET", p) if p.starts_with("/hoist/v1/") => {
            if auth != format!("Bearer {}", s.access) || s.public_status == 401 {
                respond(&mut stream, "401 Unauthorized", b"{}");
            } else if s.public_status == 500 {
                respond(&mut stream, "500 Internal Server Error", b"{}");
            } else if s.public_status == 404 {
                respond(&mut stream, "404 Not Found", b"{}");
            } else if p.starts_with("/hoist/v1/categories") {
                respond(&mut stream, "200 OK", CATEGORIES.as_bytes());
            } else {
                respond(&mut stream, "200 OK", PAGE.as_bytes());
            }
        }
        // The store the public catalogue points at: no sign-in.
        ("GET", p) if p.starts_with("/store/") => {
            s.store_auth = Some(!auth.is_empty());
            let file = s.file.clone();
            respond(&mut stream, "200 OK", &file);
        }
        _ => respond(&mut stream, "500 Internal Server Error", b"{}"),
    }
}

const CATEGORIES: &str =
    r#"{"items":[{"name":"Games","count":40},{"name":"Internet","count":12}]}"#;
const PAGE: &str = r#"{"total":3,"offset":0,"limit":2,"items":[{"package_name":"org.example.maps","label":"Maps","category":"Navigation","version_code":7,"version_name":"1.7","size_bytes":5,"download_url":"STORE/store/maps.apk","sha256":"HASH","install_source":"fdroid","rating_avg":4.5,"rating_count":120,"downloads":9000},{"package_name":"org.example.radio","label":"","version_code":1,"download_url":"STORE/store/radio.apk"}]}"#;

const ROWS: &str = r#"[{"program":"mathom","platform":"linux","arch":"x86_64","format":"deb","version_code":12,"version_name":"1.2.0","filename":"mathom_1.2.0.deb","size_bytes":5,"sha256":"HASH","label":"Mathom","uploaded_by":"ci","yanked":false,"created_at":"2026-10-28T12:00:00Z"}]"#;

fn start() -> (String, Arc<Mutex<State>>) {
    // Short, so a server that never answers (below) is given up on quickly; the stand-ins answer at once.
    hoist_net::set_timeouts(
        std::time::Duration::from_millis(600),
        std::time::Duration::from_secs(10),
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let state = Arc::new(Mutex::new(State {
        file: b"hello".to_vec(),
        ..State::default()
    }));
    let shared = Arc::clone(&state);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let state = Arc::clone(&shared);
            std::thread::spawn(move || serve(&state, stream));
        }
    });
    (format!("http://{addr}/"), state)
}

fn sha(bytes: &[u8]) -> String {
    quench_crypto::hash::sha256(bytes)
        .iter()
        .fold(String::new(), |mut hex, b| {
            let _ = write!(hex, "{b:02x}");
            hex
        })
}

#[quench_test::test]
fn signing_in_gives_a_session_and_bad_logins_say_why() {
    let (base, _) = start();
    let session = login(&base, "ann", "hunter2").unwrap();
    assert_eq!(session.refresh_token(), "refresh-1");
    assert_eq!(session.expires_in(), 900);
    assert_eq!(
        login(&base, "ann", "wrong").unwrap_err(),
        NetError::Unauthorized
    );
    assert_eq!(
        login(&base, "mfa", "hunter2").unwrap_err(),
        NetError::MfaRequired
    );
    assert!(
        login("http://127.0.0.1:1", "a", "b")
            .unwrap_err()
            .to_string()
            .contains("cannot reach")
    );
    for e in [
        NetError::Unauthorized,
        NetError::MfaRequired,
        NetError::RegistryDisabled,
        NetError::HashMismatch,
        NetError::Status(500),
        NetError::Network("x".into()),
    ] {
        assert_ne!(e.to_string(), "");
    }
}

#[quench_test::test]
fn the_catalog_is_read_and_an_expired_token_is_refreshed_once() {
    let (base, state) = start();
    let mut session = login(&base, "ann", "hunter2").unwrap();
    let rows = session.catalog("linux").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (
            rows[0].program.as_str(),
            rows[0].version_code,
            rows[0].title()
        ),
        ("mathom", 12, "Mathom")
    );
    // The server forgets the access token: a 401, then a refresh, then the request again.
    state.lock().unwrap().access = "something-else".into();
    let again = session.catalog("linux").unwrap();
    assert_eq!(again.len(), 1);
    assert_eq!(
        session.refresh_token(),
        "refresh-2",
        "the rotated token is what to keep"
    );
    let log = state.lock().unwrap().requests.clone();
    assert_eq!(log.iter().filter(|r| r.contains("auth/refresh")).count(), 1);
    // A session resumed from a stored refresh token starts by refreshing.
    let mut resumed = Session::resume(&format!("{base}/"), "refresh-2");
    assert_eq!(resumed.catalog("linux").unwrap().len(), 1);
    assert_eq!(resumed.refresh_token(), "refresh-3");
    // A refresh token that was already used is no good.
    let mut spent = Session::resume(&base, "refresh-2");
    assert_eq!(spent.catalog("linux").unwrap_err(), NetError::Unauthorized);
    // A server with no registry.
    state.lock().unwrap().catalog_status = 404;
    assert_eq!(
        resumed.catalog("linux").unwrap_err(),
        NetError::RegistryDisabled
    );
}

fn artifact(hash: &str, filename: &str) -> Artifact {
    let text = ROWS
        .replace("HASH", hash)
        .replace("mathom_1.2.0.deb", filename);
    quench_serde::json::from_str::<Vec<Artifact>>(&text)
        .unwrap()
        .remove(0)
}

#[quench_test::test]
fn a_download_is_checked_against_its_hash_before_it_is_kept() {
    let (base, _) = start();
    let mut session = login(&base, "ann", "hunter2").unwrap();
    let dir = std::env::temp_dir().join(format!("hoist-net-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut seen = Vec::new();
    let path = session
        .download(
            &artifact(&sha(b"hello"), "mathom_1.2.0.deb"),
            &dir,
            |done, total| seen.push((done, total)),
        )
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"hello");
    assert_eq!(path, dir.join("mathom_1.2.0.deb"));
    assert_eq!(seen, [(5, 5)]);
    // A different file than the registry described: refused, and nothing is left behind.
    let bad = session.download(&artifact(&sha(b"other"), "evil.deb"), &dir, |_, _| {});
    assert_eq!(bad.unwrap_err(), NetError::HashMismatch);
    assert!(!dir.join("evil.deb").exists());
    // A name that tries to leave the directory is cut to its last part.
    let path = session
        .download(
            &artifact(&sha(b"hello"), "../../escape.deb"),
            &dir,
            |_, _| {},
        )
        .unwrap();
    assert_eq!(path, dir.join("escape.deb"));
    assert!(
        session
            .download(&artifact(&sha(b"hello"), ".."), &dir, |_, _| {})
            .is_err()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn public_app(base: &str, hash: &str, name: &str) -> hoist_core::PublicApp {
    let text = PAGE
        .replace("STORE", base.trim_end_matches('/'))
        .replace("HASH", hash);
    let mut app = quench_serde::json::from_str::<hoist_core::PublicPage>(&text)
        .unwrap()
        .items
        .remove(0);
    app.package_name = name.to_string();
    app
}

#[quench_test::test]
fn the_public_catalogue_is_browsed_searched_and_its_categories_listed() {
    let (base, state) = start();
    let mut session = login(&base, "ann", "hunter2").unwrap();
    let page = session
        .public_apps(&hoist_core::PublicQuery {
            query: Some(" map & co ".into()),
            category: Some("Navigation".into()),
            sort: "rating".into(),
            min_votes: Some(20),
            offset: 0,
            limit: 2,
        })
        .unwrap();
    assert_eq!(
        (page.total, page.items.len(), page.has_more()),
        (3, 2, true)
    );
    let maps = &page.items[0];
    assert_eq!(
        (maps.title(), maps.rating_text(), maps.is_verifiable()),
        ("Maps", "\u{2605} 4.5 (120)".to_string(), true)
    );
    assert_eq!(
        page.items[1].title(),
        "org.example.radio",
        "no label: the package"
    );
    assert_eq!(page.items[1].rating_text(), "");
    let asked = state.lock().unwrap().requests.last().cloned().unwrap();
    for part in [
        "sort=rating",
        "category=Navigation",
        "min_votes=20",
        "limit=2",
        "query=map%20%26%20co",
    ] {
        assert!(asked.contains(part), "{part} in {asked}");
    }
    let names: Vec<String> = session
        .public_categories()
        .unwrap()
        .into_iter()
        .map(|c| format!("{}:{}", c.name, c.count))
        .collect();
    assert_eq!(names, ["Games:40", "Internet:12"]);
    // Not served by this server.
    state.lock().unwrap().public_status = 404;
    assert_eq!(
        session
            .public_apps(&hoist_core::PublicQuery::default())
            .unwrap_err(),
        NetError::PublicDisabled
    );
    assert_eq!(
        session.public_categories().unwrap_err(),
        NetError::PublicDisabled
    );
}

#[quench_test::test]
fn a_public_download_carries_no_token_and_is_checked_when_it_can_be() {
    let (base, state) = start();
    let dir = std::env::temp_dir().join(format!("hoist-public-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let app = public_app(&base, &sha(b"hello"), "org.example.maps");
    let path = Session::download_public(&app, &dir, |_, _| {}).unwrap();
    assert_eq!(path, dir.join("org.example.maps-7.apk"));
    assert_eq!(std::fs::read(&path).unwrap(), b"hello");
    assert_eq!(
        state.lock().unwrap().store_auth,
        Some(false),
        "the store never sees the session"
    );
    // The wrong file is refused and not kept.
    let bad = public_app(&base, &sha(b"other"), "org.example.bad");
    assert_eq!(
        Session::download_public(&bad, &dir, |_, _| {}).unwrap_err(),
        NetError::HashMismatch
    );
    assert!(!dir.join("org.example.bad-7.apk").exists());
    // No checksum offered: kept, unverified.
    let mut open = public_app(&base, "", "org.example.open");
    open.sha256 = None;
    assert!(!open.is_verifiable());
    assert!(Session::download_public(&open, &dir, |_, _| {}).is_ok());
    // Plain http to somewhere else is not fetched; neither is a package name that is a path.
    let mut remote = public_app(&base, "", "org.example.remote");
    remote.download_url = "http://example.org/a.apk".into();
    assert!(Session::download_public(&remote, &dir, |_, _| {}).is_err());
    let mut sneaky = public_app(&base, "", "../escape");
    sneaky.sha256 = None;
    assert!(Session::download_public(&sneaky, &dir, |_, _| {}).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

quench_test::main!();

#[quench_test::test]
fn the_public_service_turning_a_good_session_away_is_not_a_sign_out() {
    let (base, state) = start();
    let mut session = login(&base, "ann", "hunter2").unwrap();
    state.lock().unwrap().public_status = 401;
    assert_eq!(
        session.public_categories().unwrap_err(),
        NetError::PublicRefused(401),
        "the registry's login is not what the other service rejected"
    );
    // The same session still reads the registry.
    assert_eq!(session.catalog("linux").unwrap().len(), 1);
}

#[quench_test::test]
fn a_new_refresh_token_is_kept_even_when_the_request_that_needed_it_fails() {
    let (base, state) = start();
    login(&base, "ann", "hunter2").unwrap();
    let kept: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = Arc::clone(&kept);
    let mut resumed = Session::resume(&base, "refresh-1")
        .keeping_tokens(move |token| sink.lock().unwrap().push(token.to_string()));
    state.lock().unwrap().public_status = 500;
    // The refresh happens (the old token is spent), then the request fails.
    assert_eq!(
        resumed.public_categories().unwrap_err(),
        NetError::Status(500)
    );
    assert_eq!(
        *kept.lock().unwrap(),
        ["refresh-2"],
        "handed over before the failure, so the next start can use it"
    );
}

#[quench_test::test]
fn a_login_refused_for_a_reason_other_than_the_password_says_so() {
    let (base, _state) = start();
    // The user names stand for the accounts the stand-in refuses.
    assert_eq!(
        login(&base, "locked", "hunter2").unwrap_err(),
        NetError::AccountLocked
    );
    assert_eq!(
        login(&base, "disabled", "hunter2").unwrap_err(),
        NetError::AccountDisabled
    );
    assert_eq!(
        login(&base, "unconfirmed", "hunter2").unwrap_err(),
        NetError::EmailUnverified
    );
    // A wrong password is still just that.
    assert_eq!(
        login(&base, "ann", "wrong").unwrap_err(),
        NetError::Unauthorized
    );
    assert!(NetError::AccountLocked.to_string().contains("locked"));
}

#[quench_test::test]
fn a_server_that_never_answers_is_given_up_on_so_the_worker_is_not_held_for_ever() {
    let (_base, _state) = start(); // fixes the short timeouts
    // Accepts the connection, reads nothing, says nothing.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        #[allow(
            clippy::collection_is_never_read,
            reason = "the connections are kept open, never answered, so the client times out"
        )]
        let mut held = Vec::new();
        for stream in listener.incoming().flatten() {
            held.push(stream);
        }
    });
    let started = std::time::Instant::now();
    let mut session = Session::resume(&format!("http://{addr}"), "refresh-1");
    let err = session.catalog("linux").unwrap_err();
    assert!(
        matches!(err, NetError::Network(_)),
        "a network error, not a hang: {err:?}"
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "gave up after {:?}",
        started.elapsed()
    );
}

#[quench_test::test]
fn two_programs_of_one_user_share_the_session_without_signing_each_other_out() {
    let (base, _state) = start();
    login(&base, "ann", "hunter2").unwrap(); // the server now holds refresh-1
    // What each program keeps in the shared store.
    let store: Arc<Mutex<String>> = Arc::new(Mutex::new("refresh-1".into()));
    let (writer, reader) = (Arc::clone(&store), Arc::clone(&store));
    let mut app = Session::resume(&base, "refresh-1")
        .keeping_tokens(move |t| *writer.lock().unwrap() = t.to_string());
    let (writer, reader_b) = (Arc::clone(&store), Arc::clone(&store));
    let mut check = Session::resume(&base, "refresh-1")
        .keeping_tokens(move |t| *writer.lock().unwrap() = t.to_string())
        .following(move || Some(reader_b.lock().unwrap().clone()));
    // The app refreshes: refresh-1 is spent, refresh-2 is kept.
    assert_eq!(app.catalog("linux").unwrap().len(), 1);
    assert_eq!(*reader.lock().unwrap(), "refresh-2");
    // The check still holds refresh-1; it finds the newer token in the store and uses it.
    assert_eq!(check.catalog("linux").unwrap().len(), 1);
    assert_eq!(
        *reader.lock().unwrap(),
        "refresh-3",
        "and keeps the one it was given"
    );
}

#[quench_test::test]
fn a_token_spent_a_moment_ago_by_the_other_program_is_replaced_by_the_one_it_kept() {
    let (base, state) = start();
    login(&base, "ann", "hunter2").unwrap(); // refresh-1
    // The other program refreshes between this one looking at the store and asking the server.
    let calls = Arc::new(Mutex::new(0_u32));
    let seen = Arc::clone(&calls);
    let server = Arc::clone(&state);
    let mut session = Session::resume(&base, "refresh-1").following(move || {
        let mut n = seen.lock().unwrap();
        *n += 1;
        if *n == 1 {
            // Before the refresh: nothing newer yet. The other program then spends refresh-1 ...
            let mut s = server.lock().unwrap();
            s.issued += 1;
            s.access = format!("access-{}", s.issued);
            s.refresh = format!("refresh-{}", s.issued);
            None
        } else {
            // ... and when this one's is refused, what it kept is there.
            Some(server.lock().unwrap().refresh.clone())
        }
    });
    assert_eq!(session.catalog("linux").unwrap().len(), 1, "it recovered");
    assert_eq!(*calls.lock().unwrap(), 2);
}

#[quench_test::test]
fn a_refused_refresh_leaves_the_session_keeping_its_tokens() {
    let (base, _state) = start();
    login(&base, "ann", "hunter2").unwrap(); // the server holds refresh-1
    let kept: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = Arc::clone(&kept);
    let calls = Arc::new(Mutex::new(0_u32));
    let counted = Arc::clone(&calls);
    let mut session = Session::resume(&base, "refresh-wrong")
        .keeping_tokens(move |t| sink.lock().unwrap().push(t.to_string()))
        .following(move || {
            let mut n = counted.lock().unwrap();
            *n += 1;
            // Nothing newer for the first refresh (its check and its retry); the good token afterwards.
            (*n > 2).then(|| "refresh-1".to_string())
        });
    assert_eq!(session.refresh().unwrap_err(), NetError::Unauthorized);
    assert!(kept.lock().unwrap().is_empty());
    // Both hooks survived the refusal: the session follows the store again and keeps what it is given.
    session.refresh().unwrap();
    assert_eq!(*kept.lock().unwrap(), ["refresh-2"]);
}

#[quench_test::test]
fn only_a_registry_that_did_not_answer_counts_as_unreachable() {
    use hoist_net::NetError;
    for away in [
        NetError::Network("refused".into()),
        NetError::Status(502),
        NetError::Status(503),
        NetError::Status(504),
    ] {
        assert!(away.is_unreachable(), "{away}");
    }
    for answered in [
        NetError::Status(500),
        NetError::Status(403),
        NetError::Unauthorized,
        NetError::RegistryDisabled,
    ] {
        assert!(!answered.is_unreachable(), "{answered}");
    }
}

#[quench_test::test]
fn a_phone_sign_in_shows_its_number_and_ends_with_a_session_or_says_why_not() {
    let (base, state) = start();
    let every = std::time::Duration::from_millis(5);
    let number = Mutex::new(String::new());
    let link = Mutex::new(String::new());
    let session = hoist_net::phone_sign_in(
        &base,
        |n, l| {
            *number.lock().unwrap() = n.to_string();
            *link.lock().unwrap() = l.to_string();
        },
        || false,
        every,
    )
    .unwrap();
    assert_eq!(*number.lock().unwrap(), "42");
    assert_eq!(*link.lock().unwrap(), "forge-phone://signin?c=c1");
    // the server says who signed in
    assert_eq!(session.username(), Some("alice"));
    assert_eq!(session.refresh_token(), "refresh-1");
    // the phone said no
    state.lock().unwrap().phone_status = 403;
    assert_eq!(
        hoist_net::phone_sign_in(&base, |_, _| {}, || false, every).unwrap_err(),
        NetError::PhoneDenied
    );
    // given up while waiting
    state.lock().unwrap().phone_status = 202;
    assert_eq!(
        hoist_net::phone_sign_in(&base, |_, _| {}, || true, every).unwrap_err(),
        NetError::PhoneExpired
    );
    // a server that is not there
    assert!(matches!(
        hoist_net::phone_sign_in("http://127.0.0.1:1", |_, _| {}, || false, every).unwrap_err(),
        NetError::Network(_)
    ));
}
