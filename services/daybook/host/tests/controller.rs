#![allow(clippy::unwrap_used, clippy::too_many_lines)]

use std::cell::RefCell;
use std::rc::Rc;

use daybook_core::calendar::{all_day_time, at_local};
use daybook_core::{Data, Draft, ListRef, Msg, Reminder, Request, Task, Unit};
use daybook_host::{Controller, Op, Platform, Reply};
use daybook_net::{NetError, Store};
use quench_core::date::Date;
use quench_core::time::Time;
use quench_tz::Zone;

type Then<T> = Box<dyn FnOnce(T)>;
type Call = (Op, Then<Result<Reply, NetError>>);
type Later = (u64, Box<dyn FnOnce()>);
type PhoneCall = (
    String,
    Rc<dyn Fn(String, String)>,
    Then<Result<Reply, NetError>>,
);

#[derive(Default)]
struct Fake {
    calls: RefCell<Vec<Call>>,
    phone: RefCell<Vec<PhoneCall>>,
    phone_cancelled: RefCell<u32>,
    opened: RefCell<Vec<String>>,
    later: RefCell<Vec<Later>>,
    reminders: RefCell<Vec<Vec<Reminder>>>,
    signed_out: RefCell<u32>,
    allow: RefCell<bool>,
}

impl Platform for Fake {
    fn call(&self, op: Op, then: Then<Result<Reply, NetError>>) {
        self.calls.borrow_mut().push((op, then));
    }
    fn phone_sign_in(
        &self,
        server: &str,
        shown: Rc<dyn Fn(String, String)>,
        then: Then<Result<Reply, NetError>>,
    ) {
        self.phone.borrow_mut().push((server.into(), shown, then));
    }
    fn phone_cancel(&self) {
        *self.phone_cancelled.borrow_mut() += 1;
    }
    fn open_link(&self, url: &str) {
        self.opened.borrow_mut().push(url.into());
    }
    fn replace_reminders(&self, reminders: &[Reminder]) {
        self.reminders.borrow_mut().push(reminders.to_vec());
    }
    fn ask_notifications(&self, then: Then<bool>) {
        then(*self.allow.borrow());
    }
    fn signed_out(&self) {
        *self.signed_out.borrow_mut() += 1;
    }
    fn now(&self) -> Time {
        at_local(Date::from_ymd(2026, 10, 28).unwrap(), 10, 0, &self.zone()).unwrap()
    }
    fn zone(&self) -> Zone {
        Zone::named("Europe/Warsaw").unwrap()
    }
    fn later(&self, ms: u64, f: Box<dyn FnOnce()>) {
        self.later.borrow_mut().push((ms, f));
    }
}

impl Fake {
    /// Answers the oldest call, and tells what it was.
    fn answer(&self, result: Result<Reply, NetError>) -> Op {
        let (op, then) = self.calls.borrow_mut().remove(0);
        then(result);
        op
    }
    fn fire_later(&self) {
        let all: Vec<_> = self.later.borrow_mut().drain(..).collect();
        for (_, f) in all {
            f();
        }
    }
}

fn task(id: &str) -> Task {
    Task {
        id: id.into(),
        project_id: None,
        content: id.into(),
        description: None,
        is_completed: false,
        sort_order: 0,
        due_at: None,
        due_all_day: false,
        remind_at: None,
        label_ids: vec![],
        recurrence: None,
        created_at: Time::from_unix(1),
        updated_at: Time::from_unix(1),
    }
}

struct Rig {
    fake: Rc<Fake>,
    out: Rc<RefCell<Vec<Msg>>>,
    c: Rc<Controller>,
    dir: std::path::PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn rig(name: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("daybook-host-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let fake = Rc::new(Fake {
        allow: RefCell::new(true),
        ..Fake::default()
    });
    let out: Rc<RefCell<Vec<Msg>>> = Rc::default();
    let sink = Rc::clone(&out);
    let c = Controller::new(
        fake.clone(),
        Store::new(&dir),
        Rc::new(move |m| sink.borrow_mut().push(m)),
    );
    Rig { fake, out, c, dir }
}

impl Rig {
    fn data(&self) -> Data {
        self.out
            .borrow()
            .iter()
            .rev()
            .find_map(|m| {
                if let Msg::Data(d) = m {
                    Some((**d).clone())
                } else {
                    None
                }
            })
            .expect("data sent")
    }
    fn notices(&self) -> Vec<String> {
        self.out
            .borrow()
            .iter()
            .filter_map(|m| {
                if let Msg::Notice(t) = m {
                    Some(t.clone())
                } else {
                    None
                }
            })
            .collect()
    }
    fn loaded(&self, tasks: Vec<Task>) {
        self.c.start();
        self.fake.answer(Ok(Reply::Loaded(Box::new(Data {
            tasks,
            ..Data::default()
        }))));
    }
}

#[quench_test::test]
fn start_loads_everything_and_schedules_reminders() {
    let r = rig("start");
    let mut t = task("a");
    t.remind_at = Some(r.fake.now() + quench_core::time::Duration::hours(2));
    r.c.start();
    assert!(matches!(r.fake.calls.borrow()[0].0, Op::Load));
    assert_eq!(r.out.borrow()[0], Msg::Loading(true));
    r.fake.answer(Ok(Reply::Loaded(Box::new(Data {
        tasks: vec![t],
        ..Data::default()
    }))));
    assert_eq!(r.data().tasks.len(), 1);
    assert!(r.out.borrow().contains(&Msg::Loading(false)));
    let sets = r.fake.reminders.borrow();
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0][0].task_id, "a");
}

#[quench_test::test]
fn checking_a_task_off_shows_at_once_and_comes_back_if_refused() {
    let r = rig("toggle");
    r.loaded(vec![task("a")]);
    r.c.request(Request::SetCompleted {
        id: "a".into(),
        done: true,
    });
    assert!(r.data().task("a").unwrap().is_completed, "optimistic");
    r.fake.answer(Err(NetError::Status(500)));
    assert!(!r.data().task("a").unwrap().is_completed, "rolled back");
    assert!(r.notices()[0].starts_with("Could not update the task"));
}

#[quench_test::test]
fn a_repeating_task_waits_for_the_service_and_says_when_it_is_next() {
    let r = rig("repeat");
    let mut t = task("a");
    t.due_at = Some(all_day_time(Date::from_ymd(2026, 10, 28).unwrap()));
    t.due_all_day = true;
    t.recurrence = Some(daybook_core::Recurrence::every(Unit::Day, "Europe/Warsaw"));
    r.loaded(vec![t.clone()]);
    r.c.request(Request::SetCompleted {
        id: "a".into(),
        done: true,
    });
    assert!(
        !r.data().task("a").unwrap().is_completed,
        "not closed before the service says"
    );
    let mut next = t;
    next.due_at = Some(all_day_time(Date::from_ymd(2026, 10, 29).unwrap()));
    r.fake.answer(Ok(Reply::Task(Box::new(next))));
    assert_eq!(r.notices(), ["Done — next: Tomorrow"]);
    assert!(!r.data().task("a").unwrap().is_completed);
}

#[quench_test::test]
fn a_delete_is_at_once_and_undone_if_refused() {
    let r = rig("delete");
    r.loaded(vec![task("a"), task("b")]);
    r.c.request(Request::Delete { id: "a".into() });
    assert_eq!(r.data().tasks.len(), 1);
    r.fake.answer(Err(NetError::Status(500)));
    assert_eq!(r.data().tasks.len(), 2);
    r.c.request(Request::Delete { id: "a".into() });
    r.fake.answer(Err(NetError::NotFound));
    assert_eq!(r.data().tasks.len(), 1, "already gone is fine");
}

#[quench_test::test]
fn only_the_last_change_schedules_the_reminders() {
    let r = rig("debounce");
    r.loaded(vec![task("a"), task("b")]);
    let before = r.fake.reminders.borrow().len();
    r.c.request(Request::Delete { id: "a".into() });
    r.c.request(Request::Delete { id: "b".into() });
    assert_eq!(r.fake.later.borrow().len(), 2);
    assert!(r.fake.later.borrow().iter().all(|(ms, _)| *ms == 2000));
    r.fake.fire_later();
    assert_eq!(r.fake.reminders.borrow().len(), before + 1);
}

#[quench_test::test]
fn an_unreachable_server_keeps_the_person_signed_in_and_is_tried_again_until_it_answers() {
    let r = rig("offline");
    r.c.start();
    r.fake.answer(Err(NetError::Network("no route".into())));
    assert!(r.out.borrow().contains(&Msg::Offline(true)));
    assert!(!r.out.borrow().contains(&Msg::SignedOut));
    assert!(r.notices().is_empty(), "the banner says it, not a toast");
    assert_eq!(*r.fake.signed_out.borrow(), 0);

    // Again, and again (a 5xx is a server that is down or restarting, not a refusal).
    r.fake.fire_later();
    r.fake.answer(Err(NetError::Status(502)));
    assert_eq!(r.fake.later.borrow().len(), 1, "the next try is waiting");
    assert!(r.fake.later.borrow()[0].0 > 3000, "the wait grows");
    assert!(!r.out.borrow().contains(&Msg::SignedOut));

    r.fake.fire_later();
    r.fake.answer(Ok(Reply::Loaded(Box::default())));
    assert!(r.out.borrow().contains(&Msg::Offline(false)));
    assert!(r.fake.later.borrow().is_empty());
}

fn save_new(r: &Rig, content: &str) {
    let mut draft = Draft::new(&ListRef::Inbox);
    draft.content = content.into();
    r.c.request(Request::Save {
        id: None,
        draft: Box::new(draft),
    });
}

#[quench_test::test]
fn changes_made_offline_wait_and_go_to_the_server_in_order_when_it_answers() {
    let r = rig("queue");
    r.loaded(vec![task("a")]);
    // The server goes away while the person works.
    r.c.request(Request::SetCompleted {
        id: "a".into(),
        done: true,
    });
    r.fake.answer(Err(NetError::Network("no route".into())));
    assert!(r.out.borrow().contains(&Msg::Offline(true)));
    assert!(r.data().task("a").unwrap().is_completed, "kept, not undone");
    assert_eq!(r.notices(), [] as [String; 0]);

    // More work: nothing is sent, all of it shows at once.
    save_new(&r, "Milk");
    assert!(r.out.borrow().contains(&Msg::Saved(Ok(()))));
    let milk = r
        .data()
        .tasks
        .iter()
        .find(|t| t.content == "Milk")
        .unwrap()
        .id
        .clone();
    assert!(milk.starts_with("local-"));
    // ...also a change to what was made offline.
    r.c.request(Request::SetCompleted {
        id: milk,
        done: true,
    });
    r.c.request(Request::Delete { id: "a".into() });
    assert!(
        r.fake.calls.borrow().is_empty(),
        "nothing is sent while offline"
    );
    assert!(r.data().task("a").is_none());

    // The server is back: the changes go in the order they were made, with the real id for the new task.
    r.fake.fire_later();
    let first = r.fake.answer(Ok(Reply::Task(Box::new(task("a")))));
    assert!(matches!(first, Op::UpdateTask(id, _) if id == "a"));
    let second = r.fake.answer(Ok(Reply::Task(Box::new(task("srv-1")))));
    assert!(matches!(second, Op::CreateTask(_)));
    let third = r.fake.answer(Ok(Reply::Task(Box::new(task("srv-1")))));
    assert!(
        matches!(third, Op::UpdateTask(ref id, _) if id == "srv-1"),
        "the id the server gave is used: {third:?}"
    );
    let fourth = r.fake.answer(Ok(Reply::Done));
    assert!(matches!(fourth, Op::DeleteTask(id) if id == "a"));
    // Then everything is read again, and the waiting state is over.
    let last = r.fake.answer(Ok(Reply::Loaded(Box::new(Data {
        tasks: vec![task("srv-1")],
        ..Data::default()
    }))));
    assert!(matches!(last, Op::Load));
    assert!(r.out.borrow().contains(&Msg::Offline(false)));
    assert_eq!(r.data().tasks.len(), 1);
    assert_eq!(r.c.settings().list, ListRef::Inbox);
}

#[quench_test::test]
fn a_change_the_server_cannot_be_asked_about_is_kept_across_a_restart() {
    let r = rig("restart");
    r.loaded(vec![]);
    save_new(&r, "Milk");
    r.fake.answer(Err(NetError::Network("no route".into())));
    r.c.start();
    drop(r.fake.calls.borrow_mut().drain(..));

    // A new run of the app with the same files: the work is still there and goes out first.
    let fake = Rc::new(Fake::default());
    let out: Rc<RefCell<Vec<Msg>>> = Rc::default();
    let sink = Rc::clone(&out);
    let c = Controller::new(
        fake.clone(),
        Store::new(&r.dir),
        Rc::new(move |m| sink.borrow_mut().push(m)),
    );
    c.start();
    let shown = out
        .borrow()
        .iter()
        .rev()
        .find_map(|m| {
            if let Msg::Data(d) = m {
                Some(d.clone())
            } else {
                None
            }
        })
        .expect("the last known data is shown at once");
    assert_eq!(shown.tasks.len(), 0, "the cache is from the last read");
    let op = fake.answer(Err(NetError::Network("still no route".into())));
    assert!(
        matches!(op, Op::CreateTask(_)),
        "the waiting change is sent first"
    );
    assert!(out.borrow().contains(&Msg::Offline(true)));
}

#[quench_test::test]
fn a_refused_change_is_told_and_the_others_still_go() {
    let r = rig("refused");
    r.loaded(vec![]);
    save_new(&r, "One");
    r.fake.answer(Err(NetError::Network("no route".into())));
    save_new(&r, "Two");
    r.fake.fire_later();
    r.fake.answer(Err(NetError::Invalid));
    assert!(r.notices()[0].starts_with("A change made offline was not accepted"));
    let next = r.fake.answer(Ok(Reply::Task(Box::new(task("two")))));
    assert!(matches!(next, Op::CreateTask(_)));
    assert!(matches!(
        r.fake.answer(Ok(Reply::Loaded(Box::default()))),
        Op::Load
    ));
}

#[quench_test::test]
fn signing_out_drops_what_was_waiting() {
    let r = rig("drop");
    r.loaded(vec![]);
    save_new(&r, "One");
    r.fake.answer(Err(NetError::Network("no route".into())));
    r.c.request(Request::Logout);
    assert_eq!(Store::new(&r.dir).outbox(), "");
    assert!(Store::new(&r.dir).cache().is_none());
}

#[quench_test::test]
fn a_session_that_ended_signs_out_and_cancels_the_reminders() {
    let r = rig("expired");
    r.loaded(vec![task("a")]);
    r.c.request(Request::SetCompleted {
        id: "a".into(),
        done: true,
    });
    r.fake.answer(Err(NetError::Unauthorized));
    assert!(r.out.borrow().contains(&Msg::SignedOut));
    assert_eq!(*r.fake.signed_out.borrow(), 1);
    assert_eq!(r.fake.reminders.borrow().last().unwrap().as_slice(), []);
    assert!(matches!(
        r.fake.calls.borrow().last().unwrap().0,
        Op::Logout
    ));
}

#[quench_test::test]
fn signing_in_keeps_the_server_and_loads() {
    let r = rig("login");
    r.c.request(Request::Login {
        server: " https://x.example/ ".into(),
        username: "me".into(),
        password: "secret".into(),
        code: String::new(),
    });
    let op = r.fake.answer(Ok(Reply::Done));
    assert!(matches!(op, Op::Login { ref server, .. } if server == "https://x.example"));
    assert!(r.out.borrow().contains(&Msg::LoggedIn));
    assert_eq!(r.c.settings().server, "https://x.example");
    assert!(matches!(r.fake.calls.borrow()[0].0, Op::Load));
    r.c.request(Request::Login {
        server: "x".into(),
        username: "me".into(),
        password: "bad".into(),
        code: String::new(),
    });
    let _ = r.fake.calls.borrow_mut().remove(0);
    r.fake.answer(Err(NetError::Unauthorized));
    assert!(
        r.out
            .borrow()
            .iter()
            .any(|m| matches!(m, Msg::LoginFailed(_)))
    );
}

#[quench_test::test]
fn a_phone_sign_in_tells_its_number_then_signs_in_and_loads() {
    let r = rig("phone-ok");
    r.c.request(Request::PhoneSignIn {
        server: " https://x.example/ ".into(),
    });
    let (server, shown, then) = r.fake.phone.borrow_mut().remove(0);
    assert_eq!(server, "https://x.example");
    shown("42".into(), "forge-phone://signin?c=c1".into());
    assert!(r.out.borrow().contains(&Msg::PhoneNumber {
        number: "42".into(),
        link: "forge-phone://signin?c=c1".into()
    }));
    r.c.request(Request::Login {
        server: "x".into(),
        username: "bob".into(),
        password: "p".into(),
        code: String::new(),
    });
    r.fake.answer(Ok(Reply::Done));
    assert_eq!(r.c.settings().user, "bob");
    r.fake.calls.borrow_mut().clear();
    // the name the server gave replaces the old one; without a name the old one stays
    then(Ok(Reply::User("alice".into())));
    assert_eq!(r.c.settings().user, "alice");
    assert!(r.out.borrow().contains(&Msg::LoggedIn));
    assert_eq!(r.c.settings().server, "https://x.example");
    assert!(matches!(r.fake.calls.borrow()[0].0, Op::Load));
}

#[quench_test::test]
fn a_phone_sign_in_that_does_not_know_the_name_keeps_the_old_one() {
    let r = rig("phone-noname");
    r.c.request(Request::Login {
        server: "x".into(),
        username: "bob".into(),
        password: "p".into(),
        code: String::new(),
    });
    r.fake.answer(Ok(Reply::Done));
    r.fake.calls.borrow_mut().clear();
    r.c.request(Request::PhoneSignIn { server: "x".into() });
    let (_, _, then) = r.fake.phone.borrow_mut().remove(0);
    then(Ok(Reply::Done));
    assert_eq!(r.c.settings().user, "bob");
}

#[quench_test::test]
fn opening_a_link_goes_to_the_platform() {
    let r = rig("open-link");
    r.c.request(Request::OpenLink("forge-phone://signin?c=c1".into()));
    assert_eq!(*r.fake.opened.borrow(), ["forge-phone://signin?c=c1"]);
}

#[quench_test::test]
fn a_phone_sign_in_that_fails_says_why_and_one_given_up_is_forgotten() {
    let r = rig("phone-fail");
    r.c.request(Request::PhoneSignIn {
        server: "https://x.example".into(),
    });
    let (_, _, then) = r.fake.phone.borrow_mut().remove(0);
    then(Err(NetError::PhoneDenied));
    assert!(r.out.borrow().contains(&Msg::LoginFailed(
        "the sign-in was refused on the phone".into()
    )));
    // giving up reaches the platform, and what the old try still tells is not heard
    r.out.borrow_mut().clear();
    r.c.request(Request::PhoneSignIn {
        server: "https://x.example".into(),
    });
    let (_, shown, then) = r.fake.phone.borrow_mut().remove(0);
    r.c.request(Request::PhoneCancel);
    assert_eq!(*r.fake.phone_cancelled.borrow(), 1);
    shown("99".into(), String::new());
    then(Ok(Reply::Done));
    assert!(r.out.borrow().is_empty(), "{:?}", r.out.borrow());
    assert!(r.fake.calls.borrow().is_empty());
}

#[quench_test::test]
fn a_detached_job_tells_how_it_goes_on_the_programs_thread_and_does_not_hold_up_the_queue() {
    use std::sync::mpsc::channel;
    let (tx, rx) = channel();
    let tx = std::sync::Mutex::new(tx);
    let worker = daybook_host::worker::Worker::new(move |id, a| {
        let _ = tx.lock().unwrap().send((id, a));
    });
    let told: Rc<RefCell<Vec<String>>> = Rc::default();
    let (gate_tx, gate_rx) = channel::<()>();
    let (log_progress, log_end) = (Rc::clone(&told), Rc::clone(&told));
    worker.detached(
        move |tell: &dyn Fn(String)| {
            tell("42".to_string());
            let _ = gate_rx.recv();
            "done".to_string()
        },
        move |n| log_progress.borrow_mut().push(format!("number {n}")),
        move |end| log_end.borrow_mut().push(end),
    );
    // while it waits, an ordinary job still runs
    let sum: Rc<RefCell<Option<u32>>> = Rc::default();
    let got = Rc::clone(&sum);
    worker.enqueue(|| 2 + 3, move |n| *got.borrow_mut() = Some(n));
    for _ in 0..2 {
        let (id, answer) = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        worker.complete(id, answer);
    }
    assert_eq!(*sum.borrow(), Some(5));
    assert_eq!(*told.borrow(), ["number 42"]);
    gate_tx.send(()).unwrap();
    let (id, answer) = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    worker.complete(id, answer);
    assert_eq!(*told.borrow(), ["number 42", "done"]);
}

#[quench_test::test]
fn a_phone_with_nothing_behind_it_says_so() {
    struct Bare;
    impl Platform for Bare {
        fn call(&self, _: Op, _: Then<Result<Reply, NetError>>) {}
        fn replace_reminders(&self, _: &[Reminder]) {}
        fn now(&self) -> Time {
            Time::from_unix(1)
        }
        fn zone(&self) -> Zone {
            Zone::named("Europe/Warsaw").unwrap()
        }
        fn later(&self, _: u64, _: Box<dyn FnOnce()>) {}
    }
    let out: Rc<RefCell<Vec<Msg>>> = Rc::default();
    let log = Rc::clone(&out);
    let dir = std::env::temp_dir().join("daybook-phone-bare");
    let c = Controller::new(
        Rc::new(Bare),
        Store::new(&dir),
        Rc::new(move |m| log.borrow_mut().push(m)),
    );
    c.request(Request::PhoneSignIn {
        server: "https://x.example".into(),
    });
    assert!(matches!(out.borrow().as_slice(), [Msg::LoginFailed(_)]));
}

#[quench_test::test]
fn saving_sends_the_form_and_reports_back() {
    let r = rig("save");
    r.loaded(vec![]);
    let mut draft = Draft::new(&ListRef::Inbox);
    draft.content = "Milk".into();
    r.c.request(Request::Save {
        id: None,
        draft: Box::new(draft.clone()),
    });
    let (op, then) = r.fake.calls.borrow_mut().remove(0);
    let Op::CreateTask(body) = op else {
        panic!("expected a create")
    };
    assert_eq!(body.get("content").and_then(|v| v.as_str()), Some("Milk"));
    then(Ok(Reply::Task(Box::new(task("new")))));
    assert!(r.out.borrow().contains(&Msg::Saved(Ok(()))));
    assert_eq!(r.data().tasks.len(), 1);
    r.c.request(Request::Save {
        id: Some("new".into()),
        draft: Box::new(draft),
    });
    let op = r.fake.answer(Err(NetError::Invalid));
    assert!(matches!(op, Op::UpdateTask(..)));
    assert!(
        r.out
            .borrow()
            .iter()
            .any(|m| matches!(m, Msg::Saved(Err(_))))
    );
}

#[quench_test::test]
fn deleting_the_open_list_goes_back_to_the_inbox() {
    let r = rig("project");
    r.loaded(vec![]);
    r.c.request(Request::Open(ListRef::Project("p".into())));
    assert_eq!(r.c.settings().list, ListRef::Project("p".into()));
    r.c.request(Request::DeleteProject { id: "p".into() });
    r.fake.answer(Ok(Reply::Done));
    assert_eq!(r.c.settings().list, ListRef::Inbox);
}

#[quench_test::test]
fn a_blocked_notification_permission_is_told() {
    let r = rig("perm");
    *r.fake.allow.borrow_mut() = false;
    let mut t = task("a");
    t.remind_at = Some(r.fake.now() + quench_core::time::Duration::hours(2));
    r.loaded(vec![t]);
    assert!(r.out.borrow().contains(&Msg::NotificationsBlocked(true)));
}

quench_test::main!();
