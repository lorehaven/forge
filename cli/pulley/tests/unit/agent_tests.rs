use pulley::agent::{
    Agent, AgentConfig, Jobs, Link, booted_from, config_file, fingerprint, readable_by_others,
    report,
};
use pulley::config::{Config, Job};
use pulley::state::{Outcome, Run, Store};
use pulley_wire::{Allow, Command, CommandUpdate, ContactError, Report};
use quench_core::tmp::TempDir;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const KEY: &str = "pdk_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn write(dir: &TempDir, name: &str, text: &str) -> std::path::PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, text).unwrap();
    path
}

// --- the settings ---------------------------------------------------------------------

#[quench_test::test]
fn settings_are_read_and_tidied() {
    let dir = TempDir::new().unwrap();
    let path = write(
        &dir,
        "agent.toml",
        &format!(
            "server = \"https://ennor.ddns.net/gantry/\"\ndevice = \" nas \"\nkey = \"{KEY}\"\n"
        ),
    );
    assert_eq!(
        AgentConfig::from_file(&path).unwrap(),
        AgentConfig {
            server: "https://ennor.ddns.net/gantry".into(),
            device: "nas".into(),
            key: KEY.into(),
            allow: Allow::default(),
        }
    );
}

#[quench_test::test]
fn gantry_may_do_only_what_the_settings_allow() {
    let dir = TempDir::new().unwrap();
    let path = write(
        &dir,
        "agent.toml",
        &format!(
            "server = \"https://h\"\ndevice = \"nas\"\nkey = \"{KEY}\"\n[allow]\nrun = true\nroots = [\" /data \"]\n"
        ),
    );
    let allow = AgentConfig::from_file(&path).unwrap().allow;
    assert!(allow.run);
    assert!(!allow.config, "what is not said is not allowed");
    assert_eq!(allow.roots, ["/data"]);

    let relative = write(
        &dir,
        "agent.toml",
        &format!(
            "server = \"https://h\"\ndevice = \"nas\"\nkey = \"{KEY}\"\n[allow]\nroots = [\"data\"]\n"
        ),
    );
    assert!(
        AgentConfig::from_file(&relative)
            .unwrap_err()
            .contains("allow.roots")
    );
}

#[quench_test::test]
fn settings_that_cannot_be_right_are_refused_with_the_reason() {
    let dir = TempDir::new().unwrap();
    let cases = [
        (
            format!("server = \"ennor.ddns.net\"\ndevice = \"nas\"\nkey = \"{KEY}\""),
            "https://",
        ),
        (
            format!("server = \"https://h\"\ndevice = \"My NAS\"\nkey = \"{KEY}\""),
            "`device`",
        ),
        (
            "server = \"https://h\"\ndevice = \"nas\"\nkey = \"lht_abc\"".to_string(),
            "`key`",
        ),
        (
            "server = \"https://h\"\ndevice = \"nas\"".to_string(),
            "key",
        ),
    ];
    for (text, says) in cases {
        let path = write(&dir, "agent.toml", &text);
        let error = AgentConfig::from_file(&path).unwrap_err();
        assert!(error.contains(says), "{text}: {error}");
    }
}

#[cfg(unix)]
#[quench_test::test]
fn a_key_file_others_can_read_is_noticed() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new().unwrap();
    let path = write(&dir, "agent.toml", "");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(readable_by_others(&path));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(!readable_by_others(&path));
}

// --- the report -----------------------------------------------------------------------

#[quench_test::test]
fn the_boot_time_is_read_from_proc_stat() {
    assert_eq!(
        booted_from("cpu 1 2 3\nbtime 1764900000\nprocesses 9\n"),
        Some(1_764_900_000)
    );
    assert_eq!(booted_from("cpu 1 2 3\n"), None);
}

#[quench_test::test]
fn a_configuration_file_is_reported_by_hash_with_its_text_when_small() {
    let dir = TempDir::new().unwrap();
    let small = config_file(&write(&dir, "a.toml", "abc"));
    assert_eq!(
        small.sha256,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!((small.bytes, small.content.as_deref()), (3, Some("abc")));

    let large = config_file(&write(&dir, "b.toml", &"x".repeat(70 * 1024)));
    assert_eq!(large.bytes, 70 * 1024);
    assert_eq!(large.content, None);
    assert_eq!(large.sha256.len(), 64);

    let missing = config_file(&dir.path().join("gone.toml"));
    assert!(missing.error.is_some());
    assert!(missing.sha256.is_empty());
}

fn job(id: &str) -> Job {
    Job {
        id: id.to_string(),
        desc: format!("about {id}"),
        src: "/src".to_string(),
        dest: "me@host:/dest".to_string(),
        delete: true,
        skip: Vec::new(),
        no_confirm: true,
        interval: Some(900),
        marker: None,
        chmod: None,
    }
}

fn run(started: i64, outcome: Outcome) -> Run {
    Run {
        started,
        finished: started + 10,
        outcome,
        error: if outcome == Outcome::Failed {
            "boom".into()
        } else {
            String::new()
        },
        ..Run::default()
    }
}

#[quench_test::test]
fn every_job_is_reported_with_its_source_and_newest_runs_first() {
    let dir = TempDir::new().unwrap();
    let store = Store::at(dir.path().to_path_buf());
    for n in 0..8 {
        store.append_run("photos", &run(1000 + n, Outcome::Synced));
    }
    store.append_run("photos", &run(2000, Outcome::Failed));
    store.note_source("photos", "unreachable", "no route to host");
    let config = Config {
        jobs: vec![job("photos"), job("docs")],
    };
    let files = vec![write(&dir, "jobs.toml", "[[jobs]]")];

    let built = report(&Jobs::Loaded(&config), &files, Some(&store), 500, None);
    assert_eq!(built.agent.started, 500);
    assert_eq!(built.agent.version, env!("CARGO_PKG_VERSION"));
    assert!(!built.agent.hostname.is_empty());
    assert_eq!(built.configs.len(), 1);
    assert_eq!(built.config_error, None);

    let photos = &built.jobs[0];
    assert_eq!(
        (photos.id.as_str(), photos.dest.as_str()),
        ("photos", "me@host:/dest")
    );
    assert!(photos.delete);
    assert_eq!(photos.interval, Some(900));
    assert_eq!(photos.state, "idle");
    let source = photos.source.as_ref().unwrap();
    assert_eq!(
        (source.state.as_str(), source.reason.as_str()),
        ("unreachable", "no route to host")
    );
    assert_eq!(photos.runs.len(), pulley_wire::RECENT_RUNS);
    assert_eq!(photos.runs[0].started, 2000);
    assert_eq!(photos.runs[0].outcome, "failed");
    assert_eq!(photos.runs[0].error, "boom");
    assert_eq!(photos.runs[1].outcome, "synced");

    let docs = &built.jobs[1];
    assert!(docs.source.is_none());
    assert!(docs.runs.is_empty());
}

#[quench_test::test]
fn a_configuration_that_did_not_load_is_reported_instead_of_jobs() {
    let built = report(&Jobs::Broken("expected `=`".into()), &[], None, 1, None);
    assert_eq!(built.config_error.as_deref(), Some("expected `=`"));
    assert!(built.jobs.is_empty());
}

#[quench_test::test]
fn a_source_keeps_its_since_while_its_state_does() {
    let dir = TempDir::new().unwrap();
    let store = Store::at(dir.path().to_path_buf());
    store.note_source("a", "unreachable", "first");
    let first = store.source("a").unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    store.note_source("a", "unreachable", "second");
    let again = store.source("a").unwrap();
    assert_eq!(again.since, first.since);
    assert_eq!(again.reason, "second");
    assert!(again.checked > first.checked);
    store.note_source("a", "ready", "");
    assert!(store.source("a").unwrap().since > first.since);
}

#[quench_test::test]
fn the_fingerprint_ignores_when_the_report_was_put_together() {
    let mut one = Report::default();
    one.agent.sent = 1;
    let mut two = one.clone();
    two.agent.sent = 99;
    assert_eq!(fingerprint(&one), fingerprint(&two));
    two.agent.hostname = "other".into();
    assert_ne!(fingerprint(&one), fingerprint(&two));
}

// --- the loop -------------------------------------------------------------------------

/// A Gantry that answers from a script and remembers what it was sent.
#[derive(Default)]
pub struct Scripted {
    pub reports: Mutex<VecDeque<Result<(), String>>>,
    pub nexts: Mutex<VecDeque<Result<Option<Command>, String>>>,
    pub updates: Mutex<VecDeque<Result<bool, String>>>,
    pub sent: Mutex<Vec<Report>>,
    pub told: Mutex<Vec<(String, CommandUpdate)>>,
    pub waits: Mutex<usize>,
}

impl Link for Scripted {
    fn report(&self, report: &Report) -> Result<(), String> {
        self.sent.lock().unwrap().push(report.clone());
        self.reports.lock().unwrap().pop_front().unwrap_or(Ok(()))
    }

    fn next(&self) -> Result<Option<Command>, String> {
        *self.waits.lock().unwrap() += 1;
        self.nexts.lock().unwrap().pop_front().unwrap_or(Ok(None))
    }

    fn update(&self, id: &str, update: &CommandUpdate) -> Result<bool, String> {
        let answer = self.updates.lock().unwrap().pop_front().unwrap_or(Ok(true));
        if answer.is_ok() {
            self.told
                .lock()
                .unwrap()
                .push((id.to_string(), update.clone()));
        }
        answer
    }
}

fn device(host: &'static str) -> impl Fn(Option<ContactError>) -> Report {
    move |contact| {
        let mut report = Report {
            contact_error: contact,
            ..Report::default()
        };
        report.agent.hostname = host.to_string();
        report.agent.sent = 1000;
        report
    }
}

#[quench_test::test]
fn a_report_is_sent_when_it_changes_or_has_not_been_for_five_minutes() {
    let link = Scripted::default();
    let mut agent = Agent::new();
    let start = Instant::now();

    assert_eq!(
        agent.step(&link, &device("a"), start, &mut |_| {}),
        Duration::ZERO
    );
    assert_eq!(
        agent.step(
            &link,
            &device("a"),
            start + Duration::from_secs(25),
            &mut |_| {}
        ),
        Duration::ZERO
    );
    assert_eq!(
        link.sent.lock().unwrap().len(),
        1,
        "an unchanged report is not sent again"
    );
    assert_eq!(
        *link.waits.lock().unwrap(),
        2,
        "but every round waits for work"
    );

    agent.step(
        &link,
        &device("b"),
        start + Duration::from_secs(50),
        &mut |_| {},
    );
    assert_eq!(link.sent.lock().unwrap().len(), 2);
    agent.step(
        &link,
        &device("b"),
        start + Duration::from_secs(400),
        &mut |_| {},
    );
    assert_eq!(link.sent.lock().unwrap().len(), 3);
}

#[quench_test::test]
fn failures_are_counted_backed_off_and_told_once_contact_is_back() {
    let link = Scripted::default();
    link.reports.lock().unwrap().extend([
        Err("cannot reach Gantry: dns".to_string()),
        Err("cannot reach Gantry: timeout".to_string()),
        Ok(()),
    ]);
    let mut agent = Agent::new();
    let at = Instant::now();

    assert_eq!(
        agent.step(&link, &device("a"), at, &mut |_| {}),
        Duration::from_secs(5)
    );
    assert_eq!(
        *link.waits.lock().unwrap(),
        0,
        "no wait after a report that failed"
    );
    assert_eq!(
        agent.step(&link, &device("a"), at, &mut |_| {}),
        Duration::from_secs(10)
    );
    let error = agent.contact_error.clone().unwrap();
    assert_eq!(
        (error.failures, error.message.as_str()),
        (2, "cannot reach Gantry: timeout")
    );

    // Back: the report that gets through says what happened while it could not.
    assert_eq!(
        agent.step(&link, &device("a"), at, &mut |_| {}),
        Duration::ZERO
    );
    let told = link
        .sent
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .contact_error
        .clone()
        .unwrap();
    assert_eq!(told.failures, 2);

    // A new failure starts a new run of them.
    link.nexts
        .lock()
        .unwrap()
        .push_back(Err("Gantry refused the key".to_string()));
    agent.step(&link, &device("a"), at, &mut |_| {});
    let fresh = agent.contact_error.clone().unwrap();
    assert_eq!(
        (fresh.failures, fresh.message.as_str()),
        (1, "Gantry refused the key")
    );
}

#[quench_test::test]
fn the_backoff_doubles_up_to_a_minute() {
    let link = Scripted::default();
    link.reports
        .lock()
        .unwrap()
        .extend((0..8).map(|_| Err("down".to_string())));
    let mut agent = Agent::new();
    let pauses: Vec<u64> = (0..8)
        .map(|_| {
            agent
                .step(&link, &device("a"), Instant::now(), &mut |_| {})
                .as_secs()
        })
        .collect();
    assert_eq!(pauses, [5, 10, 20, 40, 60, 60, 60, 60]);
}

#[quench_test::test]
fn a_command_from_the_wait_is_handed_to_the_work() {
    let link = Scripted::default();
    link.nexts.lock().unwrap().push_back(Ok(Some(Command {
        id: "c1".into(),
        kind: "reload".into(),
        ..Command::default()
    })));
    let mut agent = Agent::new();
    let mut taken = Vec::new();
    let pause = agent.step(&link, &device("a"), Instant::now(), &mut |command| {
        taken.push(command.id);
    });
    assert_eq!(pause, Duration::ZERO);
    assert_eq!(taken, ["c1"]);
}
