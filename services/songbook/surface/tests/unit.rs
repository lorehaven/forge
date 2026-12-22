#![allow(
    clippy::unwrap_used,
    clippy::too_many_lines,
    clippy::cast_precision_loss
)]

use std::cell::RefCell;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use quench_android_surface::Bridge;
use quench_ui::prelude::*;
use quench_ui_native::NativeRenderer;
use songbook_native::Auth;
use songbook_native::store::Store;
use songbook_surface::{app, pictures, pool::Pool, signin};

fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("songbook-surface-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[quench_test::test]
fn a_picture_is_kept_under_a_name_made_from_its_address_and_the_oldest_go_first() {
    let dir = scratch("pictures");
    let a = pictures::file_for(&dir, "/songbook/api/v1/art/song/1?w=320");
    assert_eq!(
        a,
        pictures::file_for(&dir, "/songbook/api/v1/art/song/1?w=320")
    );
    assert_ne!(
        a,
        pictures::file_for(&dir, "/songbook/api/v1/art/song/2?w=320")
    );
    for (n, src) in ["a", "b", "c"].iter().enumerate() {
        pictures::keep(&dir, src, &[0u8; 100]);
        // Modification times differ by the second on some systems: set them apart.
        let file = pictures::file_for(&dir, src);
        let when = std::time::SystemTime::now() - Duration::from_secs(100 - n as u64 * 10);
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(when)
            .unwrap();
    }
    pictures::trim(&dir, 250);
    assert!(!pictures::file_for(&dir, "a").exists(), "the oldest went");
    assert!(pictures::file_for(&dir, "b").exists());
    assert!(pictures::file_for(&dir, "c").exists());
    let mut wanted = pictures::Wanted::default();
    assert!(wanted.first("x"));
    assert!(!wanted.first("x"), "already asked for");
    wanted.done("x");
    assert!(wanted.first("x"));
}

#[quench_test::test]
fn the_pool_runs_every_job() {
    let pool = Pool::new(3);
    let count = Arc::new(AtomicUsize::new(0));
    for _ in 0..40 {
        let count = Arc::clone(&count);
        pool.run(move || {
            std::thread::sleep(Duration::from_millis(1));
            count.fetch_add(1, Ordering::SeqCst);
        });
    }
    for _ in 0..200 {
        if count.load(Ordering::SeqCst) == 40 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(count.load(Ordering::SeqCst), 40);
}

fn find(r: &TestRenderer, id: &str) -> NodeId {
    r.document_order()
        .into_iter()
        .find(|n| r.attr(*n, "id").as_deref() == Some(id))
        .unwrap_or_else(|| panic!("no #{id}: {}", r.html()))
}

use quench_ui::test_renderer::NodeId;

#[quench_test::test]
fn the_sign_in_hands_over_what_was_typed_and_not_twice_while_it_works() {
    let (view, _scope) = create_root(|| {
        let tried: Rc<RefCell<Vec<[String; 4]>>> = Rc::default();
        let log = Rc::clone(&tried);
        let error = create_signal("wrong".to_string());
        let busy = create_signal(false);
        let busy_for_form = busy.clone();
        let form = signin::form(
            "https://h",
            error,
            &busy_for_form,
            Rc::new(move |s, u, p, c| {
                log.borrow_mut().push([s, u, p, c]);
                busy.set(true);
            }),
        );
        (form, tried)
    });
    let (view, tried) = view;
    let r = Rc::new(TestRenderer::new());
    let _m = mount(&r, &r.root(), view);
    assert_eq!(r.text_of(find(&r, "login-error")), "wrong");
    r.fire(find(&r, "username"), &Event::Input(" ann ".into()));
    r.fire(find(&r, "password"), &Event::Input("secret".into()));
    r.fire(find(&r, "login-form"), &Event::Submit);
    r.fire(find(&r, "login-form"), &Event::Submit);
    assert_eq!(
        *tried.borrow(),
        [["https://h", "ann", "secret", ""].map(String::from)]
    );
}

#[quench_test::test]
fn the_phone_button_asks_for_the_phone_sign_in_shows_its_number_and_gives_up_when_told() {
    #[derive(Default)]
    struct Seen {
        started: Vec<String>,
        cancelled: u32,
    }
    let ((view, seen, number, busy), _scope) = create_root(|| {
        let seen: Rc<RefCell<Seen>> = Rc::default();
        let (start_seen, cancel_seen) = (Rc::clone(&seen), Rc::clone(&seen));
        let number = create_signal(String::new());
        let busy = create_signal(false);
        let view = signin::form_with_phone(
            "https://h",
            create_signal(String::new()),
            &busy,
            Rc::new(|_, _, _, _| {}),
            Some(forge_signin::Phone {
                text: forge_signin::PhoneText::for_language("en"),
                link: create_signal(String::new()),
                open: None,
                number: number.clone(),
                start: Rc::new(move |server| start_seen.borrow_mut().started.push(server)),
                cancel: Rc::new(move || cancel_seen.borrow_mut().cancelled += 1),
            }),
        );
        (view, seen, number, busy)
    });
    let r = Rc::new(TestRenderer::new());
    let _m = mount(&r, &r.root(), view);
    // the button asks for the phone sign-in with the server that was typed, and the form is busy until it ends
    r.fire(find(&r, "sign-in-phone"), &Event::Click);
    assert_eq!(seen.borrow().started, ["https://h"]);
    assert!(busy.get_untracked());
    r.fire(find(&r, "sign-in-phone"), &Event::Click);
    assert_eq!(seen.borrow().started.len(), 1, "not twice while it waits");
    // the number shows when the host has one, and cancel is passed on
    assert!(!r.text().contains("Open the Signet app"));
    number.set("42".into());
    assert_eq!(r.text_of(find(&r, "phone-number")), "42");
    r.fire(find(&r, "phone-cancel"), &Event::Click);
    assert_eq!(seen.borrow().cancelled, 1);
    // the app clears the number when the sign-in ends, whatever way
    number.set(String::new());
    assert!(!r.text().contains("Open the Signet app"));
    // without the phone there is no button
    let (plain, _s) = create_root(|| {
        signin::form(
            "https://h",
            create_signal(String::new()),
            &create_signal(false),
            Rc::new(|_, _, _, _| {}),
        )
    });
    let r2 = Rc::new(TestRenderer::new());
    let _m2 = mount(&r2, &r2.root(), plain);
    assert!(
        r2.document_order()
            .into_iter()
            .all(|n| r2.attr(n, "id").as_deref() != Some("sign-in-phone"))
    );
}

#[quench_test::test]
fn the_phone_card_opens_the_phone_app_only_with_a_link_and_a_host_that_can_and_speaks_the_language()
{
    let opened: Rc<RefCell<Vec<String>>> = Rc::default();
    let build = |open: bool, language: &str| {
        let seen = Rc::clone(&opened);
        let (parts, scope) = create_root(|| {
            let (number, link) = (create_signal(String::new()), create_signal(String::new()));
            let view = signin::form_with_phone(
                "https://h",
                create_signal(String::new()),
                &create_signal(false),
                Rc::new(|_, _, _, _| {}),
                Some(forge_signin::Phone {
                    text: songbook_surface::app::phone_words(Some(language)),
                    link: link.clone(),
                    open: open.then(|| {
                        Rc::new(move |url: String| seen.borrow_mut().push(url))
                            as Rc<dyn Fn(String)>
                    }),
                    number: number.clone(),
                    start: Rc::new(|_| {}),
                    cancel: Rc::new(|| {}),
                }),
            );
            (view, number, link)
        });
        (parts, scope)
    };
    let present = |r: &TestRenderer, id: &str| {
        r.document_order()
            .into_iter()
            .any(|n| r.attr(n, "id").as_deref() == Some(id))
    };
    // with the host able to open links: the button shows once the number and the link are there, and asks to open the link
    let ((view, number, link), _s) = build(true, "en");
    let r = Rc::new(TestRenderer::new());
    let _m = mount(&r, &r.root(), view);
    number.set("42".into());
    assert!(!present(&r, "phone-open"), "no link yet");
    link.set("forge-phone://signin?c=c1".into());
    r.fire(find(&r, "phone-open"), &Event::Click);
    assert_eq!(*opened.borrow(), ["forge-phone://signin?c=c1"]);
    // without it the card has no such button
    let ((view, number, link), _s2) = build(false, "en");
    let r2 = Rc::new(TestRenderer::new());
    let _m2 = mount(&r2, &r2.root(), view);
    number.set("42".into());
    link.set("forge-phone://signin?c=c1".into());
    assert!(present(&r2, "phone-number") && !present(&r2, "phone-open"));
    // the words follow the phone's language: Polish, and English for what is not known
    let ((view, number, link), _s3) = build(true, "pl-PL");
    let r3 = Rc::new(TestRenderer::new());
    let _m3 = mount(&r3, &r3.root(), view);
    number.set("42".into());
    link.set("forge-phone://signin?c=c1".into());
    assert!(
        r3.text().contains("Otwórz aplikację w telefonie"),
        "{}",
        r3.text()
    );
    assert!(r3.text().contains("Anuluj"));
    assert_eq!(
        songbook_surface::app::phone_words(None).button,
        forge_signin::PhoneText::for_language("en").button
    );
    assert_eq!(
        songbook_surface::app::phone_words(Some("xx")).cancel,
        "Cancel"
    );
}

// ── The app over a stand-in service ──────────────────────────────────────────

#[derive(Default)]
struct World {
    seen: Vec<(String, String)>,
    /// What the phone sign-in's redeem answers, in turn (a 200 is the session).
    phone_redeems: Vec<u16>,
}

fn serve(world: Arc<Mutex<World>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let w = Arc::clone(&world);
            std::thread::spawn(move || answer(stream, &w));
        }
    });
    base
}

fn answer(mut stream: TcpStream, world: &Mutex<World>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let target = line.split_whitespace().nth(1).unwrap().to_string();
    let (mut length, mut auth) = (0usize, String::new());
    loop {
        let mut h = String::new();
        reader.read_line(&mut h).unwrap();
        if h.trim().is_empty() {
            break;
        }
        let (k, v) = h.split_once(':').unwrap();
        match k.to_ascii_lowercase().as_str() {
            "content-length" => length = v.trim().parse().unwrap(),
            "authorization" => auth = v.trim().to_string(),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let mut w = world.lock().unwrap();
    w.seen.push((target.clone(), auth.clone()));
    let (status, text) = if target.ends_with("/auth/phone/start") {
        (
            201,
            r#"{"id":"c1","poll_secret":"s3cret","number":"42","expires_in":120,"link":"forge-phone://signin?c=c1"}"#.to_string(),
        )
    } else if target.ends_with("/auth/phone/redeem") {
        match (!w.phone_redeems.is_empty()).then(|| w.phone_redeems.remove(0)) {
            Some(200) => (200, r#"{"access_token":"access-1","refresh_token":"refresh-phone","token_type":"Bearer","expires_in":900,"username":"alice"}"#.to_string()),
            Some(code) => (code, "{}".to_string()),
            None => (404, String::new()),
        }
    } else if target.ends_with("/auth/login") {
        (200, r#"{"access_token":"access-1","refresh_token":"refresh-1","token_type":"Bearer","expires_in":900}"#.to_string())
    } else if auth != "Bearer access-1" {
        (401, String::new())
    } else if target.contains("/library/overview") {
        (
            200,
            r#"{"songs":0,"albums":0,"artists":[],"categories":[]}"#.to_string(),
        )
    } else if target.contains("/playlists") {
        (200, "[]".to_string())
    } else {
        (404, r#"{"error":"nothing here"}"#.to_string())
    };
    drop(w);
    let _ = write!(
        stream,
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
}

/// Lets the program's loop run: timers, and what the pool brought back.
fn spin(r: &NativeRenderer, until: impl Fn() -> bool) {
    for _ in 0..300 {
        r.tick();
        if until() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out");
}

/// A touch on the element: found by asking what is at each point of the screen.
fn tap(r: &NativeRenderer, node: quench_ui_native::NodeId) {
    fn inside(
        r: &NativeRenderer,
        n: quench_ui_native::NodeId,
        out: &mut Vec<quench_ui_native::NodeId>,
    ) {
        out.push(n);
        for c in r.children(n) {
            inside(r, c, out);
        }
    }
    let mut all = Vec::new();
    inside(r, node, &mut all);
    let mut canvas = quench_raster::Canvas::new(420, 1200);
    r.render(&mut canvas);
    for y in (0..1200).step_by(4) {
        for x in (0..420).step_by(4) {
            if r.element_at(x as f32, y as f32)
                .is_some_and(|n| all.contains(&n))
            {
                r.pointer_down(x as f32 + 2.0, y as f32 + 2.0);
                r.pointer_up(x as f32 + 2.0, y as f32 + 2.0);
                return;
            }
        }
    }
    panic!("not on the screen");
}

fn has(r: &NativeRenderer, id: &str) -> bool {
    fn walk(r: &NativeRenderer, n: quench_ui_native::NodeId, id: &str) -> bool {
        r.attr(n, "id").as_deref() == Some(id) || r.children(n).into_iter().any(|c| walk(r, c, id))
    }
    walk(r, r.root(), id)
}

#[quench_test::test]
fn nobody_signed_in_sees_the_sign_in_and_signing_in_shows_the_player_which_asks_the_service() {
    let world = Arc::new(Mutex::new(World::default()));
    let base = serve(Arc::clone(&world));
    let dir = scratch("app");
    let store = Store::new(&dir);
    let renderer = Rc::new(NativeRenderer::new());
    songbook_surface::add_styles(&renderer);
    renderer.set_viewport(420.0, 800.0);
    let bridge = Bridge::new();
    let app = app::build(
        &renderer,
        &bridge,
        Arc::new(Auth::new(store.clone())),
        &store,
    );
    let back = app.back();
    let _m = mount(&renderer, &renderer.root(), app.view);
    assert!(has(&renderer, "signin"));
    assert!(!has(&renderer, "player"));
    // With nothing to go back to, Back leaves the program to the host.
    assert!(!back());

    // Typing into the fields and pressing the button.
    let find_node = |id: &str| {
        let mut stack = vec![renderer.root()];
        while let Some(n) = stack.pop() {
            if renderer.attr(n, "id").as_deref() == Some(id) {
                return n;
            }
            stack.extend(renderer.children(n));
        }
        panic!("no #{id}")
    };
    assert!(renderer.set_field_value(find_node("server").index(), &base));
    assert!(renderer.set_field_value(find_node("username").index(), "ann"));
    assert!(renderer.set_field_value(find_node("password").index(), "secret"));
    tap(&renderer, find_node("sign-in"));
    spin(&renderer, || has(&renderer, "player"));
    assert!(!has(&renderer, "signin"));
    // The player asked for the library, with the token.
    spin(&renderer, || {
        world
            .lock()
            .unwrap()
            .seen
            .iter()
            .any(|(t, a)| t.contains("/songbook/api/v1/library/overview") && a == "Bearer access-1")
    });
    assert!(
        store.token().is_some(),
        "the session is kept for the next run"
    );
}

#[quench_test::test]
fn the_phone_signs_the_app_in_and_giving_up_goes_back_to_the_form() {
    let world = Arc::new(Mutex::new(World::default()));
    let base = serve(Arc::clone(&world));
    let store = Store::new(scratch("app-phone"));
    let renderer = Rc::new(NativeRenderer::new());
    songbook_surface::add_styles(&renderer);
    renderer.set_viewport(420.0, 1200.0);
    let bridge = Bridge::new();
    let app = app::build(
        &renderer,
        &bridge,
        Arc::new(Auth::new(store.clone())),
        &store,
    );
    let _m = mount(&renderer, &renderer.root(), app.view);
    let find_node = |id: &str| {
        let mut stack = vec![renderer.root()];
        while let Some(n) = stack.pop() {
            if renderer.attr(n, "id").as_deref() == Some(id) {
                return n;
            }
            stack.extend(renderer.children(n));
        }
        panic!("no #{id}")
    };
    // the phone waits (nobody answers yet): its number shows, and Cancel takes it away and leaves the form
    world.lock().unwrap().phone_redeems = vec![202; 50];
    assert!(renderer.set_field_value(find_node("server").index(), &base));
    tap(&renderer, find_node("sign-in-phone"));
    spin(&renderer, || has(&renderer, "phone-number"));
    // the link came with the number: the phone app can be opened from the card
    assert!(has(&renderer, "phone-open"));
    tap(&renderer, find_node("phone-cancel"));
    spin(&renderer, || !has(&renderer, "phone-number"));
    assert!(
        !has(&renderer, "phone-open"),
        "the link goes with the number"
    );
    assert!(has(&renderer, "signin"));
    assert!(store.token().is_none());
    // again, and this time the phone answers: the player comes up on the session the phone made
    world.lock().unwrap().phone_redeems = vec![202, 200];
    tap(&renderer, find_node("sign-in-phone"));
    for _ in 0..800 {
        renderer.tick();
        if has(&renderer, "player") {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(has(&renderer, "player"), "signed in with the phone");
    assert_eq!(
        store.settings().user,
        "alice",
        "the name the server gave is kept"
    );
    assert!(!has(&renderer, "phone-number"));
    assert_eq!(store.token().as_deref(), Some("refresh-phone"));
}

/// A drag or a tap on a slider of the settings reaches the engine as it moves: the native renderer says `input` for a slider
/// and nothing else, so the settings must listen for that.
#[quench_test::test]
fn a_tap_on_a_settings_slider_in_the_native_renderer_sets_the_volume() {
    use songbook_player::{Player, Setup, player};
    let commands: Rc<RefCell<Vec<String>>> = Rc::default();
    let log = Rc::clone(&commands);
    let renderer = Rc::new(NativeRenderer::new());
    songbook_surface::add_styles(&renderer);
    renderer.set_viewport(420.0, 800.0);
    let Player { view, .. } = player(
        Rc::new(|_| {}),
        Setup {
            base: "/songbook".into(),
            history: Rc::new(quench_ui::router::MemoryHistory::new("/songbook/ui")),
            login_url: String::new(),
            mobile: true,
            engine: Some(Rc::new(move |c| log.borrow_mut().push(c))),
            sign_out: None,
        },
    );
    let _m = mount(&renderer, &renderer.root(), view);
    let find_node = |id: &str| {
        let mut stack = vec![renderer.root()];
        while let Some(n) = stack.pop() {
            if renderer.attr(n, "id").as_deref() == Some(id) {
                return Some(n);
            }
            stack.extend(renderer.children(n));
        }
        None
    };
    tap(
        &renderer,
        find_node("tab-nav-settings").expect("the settings tab"),
    );
    let slider = find_node("volume").expect("the volume slider");
    // The middle of the slider: about half the volume.
    let mut canvas = quench_raster::Canvas::new(420, 800);
    renderer.render(&mut canvas);
    let mut spot = None;
    for y in (0..800).step_by(2) {
        for x in (0..420).step_by(2) {
            if renderer.element_at(x as f32, y as f32) == Some(slider) {
                spot.get_or_insert((x, y));
            }
        }
    }
    let (x0, y) = spot.expect("the slider is on the screen");
    let right = (0..420)
        .rev()
        .find(|x| renderer.element_at(*x as f32, y as f32) == Some(slider))
        .unwrap();
    let middle = f32::midpoint(x0 as f32, right as f32);
    renderer.pointer_down(middle, y as f32 + 1.0);
    renderer.pointer_up(middle, y as f32 + 1.0);
    let sent = commands.borrow().clone();
    let last = sent.last().expect("a command was sent");
    assert!(last.contains("\"op\":\"volume\""), "{sent:?}");
    let v: f64 = last
        .split("\"v\":")
        .nth(1)
        .unwrap()
        .trim_end_matches('}')
        .parse()
        .unwrap();
    assert!((0.4..0.6).contains(&v), "{v}");
}

quench_test::main!();
