use crate::agent_tests::Scripted;
use pulley::agent::AgentConfig;
use pulley::config::{Config, Job};
use pulley::remote::{Device, Teller, backup_dir, execute, within, write_config};
use pulley_wire::{Allow, Command, kinds};
use quench_core::tmp::TempDir;

const KEY: &str = "pdk_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn sha(text: &str) -> String {
    use std::fmt::Write as _;
    quench_crypto::hash::sha256(text.as_bytes())
        .iter()
        .fold(String::new(), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

fn device(allow: Allow, jobs: Vec<Job>) -> Device {
    Device::new(
        AgentConfig {
            server: "https://h".into(),
            device: "nas".into(),
            key: KEY.into(),
            allow,
        },
        Ok(Config { jobs }),
    )
}

const fn everything() -> Allow {
    Allow {
        run: true,
        config: true,
        // Never in a test: an update runs cargo.
        update: false,
        roots: Vec::new(),
    }
}

fn job(id: &str, src: &std::path::Path, dest: &std::path::Path) -> Job {
    Job {
        id: id.into(),
        desc: String::new(),
        src: src.display().to_string(),
        dest: dest.display().to_string(),
        delete: false,
        skip: Vec::new(),
        no_confirm: true,
        interval: None,
        marker: None,
        chmod: None,
    }
}

fn command(kind: &str) -> Command {
    Command {
        id: "c1".into(),
        kind: kind.into(),
        ..Command::default()
    }
}

fn write(name: &str, content: Option<&str>, base: &str) -> Command {
    Command {
        name: name.into(),
        content: content.map(str::to_string),
        base_sha256: base.into(),
        ..command(kinds::WRITE_CONFIG)
    }
}

const JOBS: &str =
    "[[jobs]]\nid = \"docs\"\ndesc = \"d\"\nsrc = \"/data/docs\"\ndest = \"me@nas:/backup\"\n";

// --- what is allowed ------------------------------------------------------------------

#[quench_test::test]
fn nothing_runs_that_the_settings_do_not_allow() {
    let shy = device(Allow::default(), Vec::new());
    for kind in [kinds::RUN, kinds::DRY_RUN, kinds::RELOAD] {
        let error = execute(&command(kind), &shy, &mut |_| {}).unwrap_err();
        assert!(error.contains("[allow] run"), "{kind}: {error}");
    }
    let error = execute(&write("a.toml", Some(JOBS), ""), &shy, &mut |_| {}).unwrap_err();
    assert!(error.contains("[allow] config"), "{error}");

    let runs_only = device(
        Allow {
            run: true,
            ..Allow::default()
        },
        Vec::new(),
    );
    assert!(execute(&write("a.toml", Some(JOBS), ""), &runs_only, &mut |_| {}).is_err());
    let error = execute(&command("format_disk"), &runs_only, &mut |_| {}).unwrap_err();
    assert!(error.contains("does not know"), "{error}");
}

#[quench_test::test]
fn job_paths_must_stay_under_the_roots() {
    let roots = vec!["/data".to_string(), "/mnt/usb/".to_string()];
    assert!(within("/data/docs", &roots));
    assert!(within("/mnt/usb/photos/", &roots));
    assert!(
        within("me@nas:/anything", &roots),
        "the other machine's business"
    );
    assert!(!within("/database", &roots), "a prefix is not a parent");
    assert!(!within("/data/../etc", &roots));
    assert!(!within("docs", &roots), "relative paths are refused");
    assert!(!within("/home/me/.ssh", &roots));
    assert!(within("/home/me/.ssh", &[]), "no roots: anywhere");
}

// --- writing configuration ------------------------------------------------------------

#[quench_test::test]
fn a_new_file_is_written_and_an_existing_one_only_from_what_was_seen() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("jobs.toml");
    let mut said = Vec::new();

    write_config(
        &write("jobs.toml", Some(JOBS), ""),
        dir.path(),
        &[],
        &mut |l| said.push(l.to_string()),
    )
    .unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), JOBS);
    assert!(said[0].starts_with("wrote "), "{said:?}");

    // Creating what exists, or editing from a version the device no longer has, writes nothing.
    let error = write_config(
        &write("jobs.toml", Some(JOBS), ""),
        dir.path(),
        &[],
        &mut |_| {},
    )
    .unwrap_err();
    assert!(error.contains("already exists"), "{error}");
    let edited = JOBS.replace("\"d\"", "\"edited\"");
    let error = write_config(
        &write("jobs.toml", Some(&edited), &sha("old")),
        dir.path(),
        &[],
        &mut |_| {},
    )
    .unwrap_err();
    assert!(error.contains("changed on the device"), "{error}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), JOBS);

    write_config(
        &write("jobs.toml", Some(&edited), &sha(JOBS)),
        dir.path(),
        &[],
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
    let backups: Vec<_> = std::fs::read_dir(backup_dir(dir.path())).unwrap().collect();
    assert_eq!(backups.len(), 1, "the version replaced is kept");

    write_config(
        &write("jobs.toml", None, &sha(&edited)),
        dir.path(),
        &[],
        &mut |_| {},
    )
    .unwrap();
    assert!(!path.exists());
    let error =
        write_config(&write("jobs.toml", None, ""), dir.path(), &[], &mut |_| {}).unwrap_err();
    assert!(error.contains("not on the device"), "{error}");
}

#[quench_test::test]
fn what_is_not_a_configuration_or_leaves_the_roots_is_not_written() {
    let dir = TempDir::new().unwrap();
    let cases = [
        (
            write("jobs.toml", Some("jobs = 3"), ""),
            "not a pulley configuration",
        ),
        (
            write("../jobs.toml", Some(JOBS), ""),
            "not a configuration file name",
        ),
        (write("agent.toml", Some(JOBS), ""), "outside the paths"),
    ];
    for (command, says) in cases {
        let error =
            write_config(&command, dir.path(), &["/srv".to_string()], &mut |_| {}).unwrap_err();
        assert!(error.contains(says), "{error}");
    }
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        0,
        "nothing was left behind"
    );
}

#[quench_test::test]
fn only_the_last_ten_versions_of_a_file_are_kept() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("jobs.toml");
    let into = backup_dir(dir.path());
    std::fs::create_dir_all(&into).unwrap();
    for n in 0..12 {
        std::fs::write(into.join(format!("jobs.toml.{}", 1_700_000_000 + n)), "old").unwrap();
    }
    std::fs::write(into.join("other.toml.1700000000"), "other").unwrap();
    std::fs::write(&path, JOBS).unwrap();
    write_config(
        &write("jobs.toml", Some(JOBS), &sha(JOBS)),
        dir.path(),
        &[],
        &mut |_| {},
    )
    .unwrap();
    let names: Vec<String> = std::fs::read_dir(&into)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names.iter().filter(|n| n.starts_with("jobs.toml.")).count(),
        10
    );
    assert!(
        !names.contains(&"jobs.toml.1700000000".to_string()),
        "the oldest went"
    );
    assert!(
        names.contains(&"other.toml.1700000000".to_string()),
        "other files' versions stay"
    );
}

// --- running jobs ---------------------------------------------------------------------

#[quench_test::test]
fn a_dry_run_lists_what_would_change_and_changes_nothing() {
    let (src, dest) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    std::fs::write(src.path().join("new.txt"), "n").unwrap();
    std::fs::write(dest.path().join("only-there.txt"), "o").unwrap();
    let here = device(everything(), vec![job("docs", src.path(), dest.path())]);
    let mut said = Vec::new();
    let dry = Command {
        job: "docs".into(),
        ..command(kinds::DRY_RUN)
    };
    execute(&dry, &here, &mut |l| said.push(l.to_string())).unwrap();
    assert!(said.contains(&"+ new.txt".to_string()), "{said:?}");
    assert!(
        said.iter()
            .any(|l| l == "would create 1, update 0, delete 0"),
        "{said:?}"
    );
    assert!(
        said.iter()
            .any(|l| l.contains("1 file(s) only at the destination stay")),
        "{said:?}"
    );
    assert!(!dest.path().join("new.txt").exists());

    let missing = Command {
        job: "nope".into(),
        ..command(kinds::DRY_RUN)
    };
    assert!(
        execute(&missing, &here, &mut |_| {})
            .unwrap_err()
            .contains("no job `nope`")
    );
}

#[quench_test::test]
fn a_run_syncs_and_says_what_the_jobs_log_says() {
    let (src, dest) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    std::fs::write(src.path().join("a.txt"), "a").unwrap();
    let here = device(
        everything(),
        vec![job("remote-run", src.path(), dest.path())],
    );
    let mut said = Vec::new();
    let run = Command {
        job: "all".into(),
        ..command(kinds::RUN)
    };
    execute(&run, &here, &mut |l| said.push(l.to_string())).unwrap();
    assert!(dest.path().join("a.txt").exists());
    assert_eq!(said[0], "== remote-run");
    assert!(
        said.iter().any(|l| l.starts_with("sync completed")),
        "{said:?}"
    );
}

#[quench_test::test]
fn a_run_does_not_start_while_its_destination_is_being_synced() {
    let (src, dest) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let taken = job("busy", src.path(), dest.path());
    let here = device(everything(), vec![taken.clone()]);
    let _held = pulley::daemon::claim(&taken).unwrap();
    assert!(pulley::daemon::claim(&taken).is_none());
    let run = Command {
        job: "busy".into(),
        ..command(kinds::RUN)
    };
    let mut said = Vec::new();
    assert!(execute(&run, &here, &mut |l| said.push(l.to_string())).is_err());
    assert!(
        said.iter().any(|l| l.contains("same destination")),
        "{said:?}"
    );
}

#[quench_test::test]
fn a_command_is_noted_as_running_once() {
    let here = device(everything(), Vec::new());
    assert!(here.begin("c1"));
    assert!(!here.begin("c1"));
    assert_eq!(here.running(), ["c1"]);
    here.end("c1", &Err("boom".into()));
    assert!(here.running().is_empty());
    assert_eq!(
        here.finished("c1"),
        Some(Err("boom".to_string())),
        "remembered, so not run twice"
    );
    assert_eq!(here.finished("c2"), None);
}

// --- telling Gantry -------------------------------------------------------------------

#[quench_test::test]
fn output_reaches_gantry_and_so_does_how_it_ended() {
    let link = Scripted::default();
    let mut teller = Teller::new(&link, "c1");
    teller.say("one");
    teller.finish(&Err("boom".into()));
    let told = link.told.lock().unwrap().clone();
    assert_eq!(told[0].1.state.as_deref(), Some("running"));
    let last = &told.last().unwrap().1;
    assert_eq!(last.state.as_deref(), Some("failed"));
    assert_eq!(last.error.as_deref(), Some("boom"));
    let output: String = told.iter().map(|(_, u)| u.output.as_str()).collect();
    assert_eq!(output, "one\n");
}

#[quench_test::test]
fn output_that_did_not_get_through_is_sent_with_the_next() {
    let link = Scripted::default();
    let mut teller = Teller::new(&link, "c1");
    link.updates.lock().unwrap().push_back(Err("down".into()));
    std::thread::sleep(std::time::Duration::from_millis(1100));
    teller.say("one"); // a second has passed: sent, and lost
    teller.say("two");
    teller.finish(&Ok(()));
    let told = link.told.lock().unwrap().clone();
    let last = &told.last().unwrap().1;
    assert_eq!(
        (last.output.as_str(), last.state.as_deref()),
        ("one\ntwo\n", Some("succeeded"))
    );
}

#[quench_test::test]
fn once_gantry_has_closed_a_command_nothing_more_is_sent() {
    let link = Scripted::default();
    link.updates.lock().unwrap().push_back(Ok(false));
    let mut teller = Teller::new(&link, "c1");
    teller.say("one");
    teller.finish(&Ok(()));
    assert!(
        link.told.lock().unwrap().len() == 1,
        "only the refused start was sent"
    );
}
