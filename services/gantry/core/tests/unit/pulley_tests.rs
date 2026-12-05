use gantry_core::pulley::{Level, PulleyDevice, bytes, notes, span, worst};
use gantry_core::wire::{Agent, ContactError, JobReport, Report, RunReport, Source};

fn keys(device: &PulleyDevice) -> Vec<&'static str> {
    notes(device).iter().map(|n| n.key).collect()
}

fn report(sent: i64) -> Report {
    Report {
        agent: Agent {
            version: "0.3.0".into(),
            hostname: "nas".into(),
            os: "linux".into(),
            started: sent - 86_400,
            booted: Some(sent - 2 * 86_400),
            sent,
            ..Agent::default()
        },
        ..Report::default()
    }
}

fn online(report: Report) -> PulleyDevice {
    PulleyDevice {
        id: "nas".into(),
        online: true,
        silent_secs: Some(10),
        report: Some(report),
        ..PulleyDevice::default()
    }
}

#[quench_test::test]
fn a_device_never_heard_from_says_so_and_nothing_else() {
    let device = PulleyDevice {
        id: "nas".into(),
        ..PulleyDevice::default()
    };
    assert_eq!(keys(&device), vec!["ui_pulley_note_never"]);
    assert_eq!(worst(&device), Some(Level::Info));
}

#[quench_test::test]
fn a_healthy_device_has_nothing_to_say() {
    let device = online(report(1_000_000));
    assert_eq!(keys(&device), Vec::<&str>::new());
    assert_eq!(worst(&device), None);
}

#[quench_test::test]
fn an_offline_device_says_for_how_long_first() {
    let mut device = online(report(1_000_000));
    device.online = false;
    device.silent_secs = Some(3 * 3600 + 12 * 60);
    let found = notes(&device);
    assert_eq!(found[0].key, "ui_pulley_note_offline");
    assert_eq!(found[0].args, vec![("for", "3h 12m".to_string())]);
    assert_eq!(worst(&device), Some(Level::Error));
}

#[quench_test::test]
fn trouble_reaching_gantry_is_told_for_a_day_after_it_ended() {
    let now = 1_000_000;
    let mut r = report(now);
    r.contact_error = Some(ContactError {
        since: now - 7200,
        last: now - 60,
        failures: 240,
        message: "dns error".into(),
    });
    let found = notes(&online(r.clone()));
    assert_eq!(found[0].key, "ui_pulley_note_contact");
    assert!(found[0].args.contains(&("for", "1h 59m".to_string())));
    assert!(found[0].args.contains(&("error", "dns error".to_string())));

    r.contact_error.as_mut().unwrap().last = now - 25 * 3600;
    assert_eq!(keys(&online(r)), Vec::<&str>::new());
}

#[quench_test::test]
fn a_reboot_is_told_before_a_restart_of_the_agent_alone() {
    let now = 1_000_000;
    let mut r = report(now);
    r.agent.started = now - 120;
    assert_eq!(keys(&online(r.clone())), vec!["ui_pulley_note_restarted"]);
    r.agent.booted = Some(now - 300);
    assert_eq!(keys(&online(r.clone())), vec!["ui_pulley_note_booted"]);
    // Windows does not say when it booted.
    r.agent.booted = None;
    assert_eq!(keys(&online(r)), vec!["ui_pulley_note_restarted"]);
}

#[quench_test::test]
fn a_job_without_its_source_is_told_instead_of_its_failed_run() {
    let now = 1_000_000;
    let mut r = report(now);
    let failed = RunReport {
        outcome: "failed".into(),
        finished: now - 600,
        error: "rsync exited 23".into(),
        ..RunReport::default()
    };
    r.jobs = vec![
        JobReport {
            id: "photos".into(),
            source: Some(Source {
                state: "unreachable".into(),
                reason: "host is down".into(),
                since: now - 3600,
            }),
            runs: vec![failed.clone()],
            ..JobReport::default()
        },
        JobReport {
            id: "docs".into(),
            source: Some(Source {
                state: "ready".into(),
                since: now - 3600,
                ..Source::default()
            }),
            runs: vec![failed],
            ..JobReport::default()
        },
        JobReport {
            id: "ok".into(),
            runs: vec![RunReport {
                outcome: "synced".into(),
                ..RunReport::default()
            }],
            ..JobReport::default()
        },
    ];
    let found = notes(&online(r));
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].key, "ui_pulley_note_source");
    assert!(found[0].args.contains(&("job", "photos".to_string())));
    assert_eq!(found[1].key, "ui_pulley_note_failed");
    assert!(found[1].args.contains(&("job", "docs".to_string())));
    assert!(found[1].args.contains(&("ago", "10m".to_string())));
}

#[quench_test::test]
fn a_configuration_that_did_not_load_is_an_error() {
    let mut r = report(1_000_000);
    r.config_error = Some("expected `=`".into());
    let device = online(r);
    assert_eq!(keys(&device), vec!["ui_pulley_note_config"]);
    assert_eq!(worst(&device), Some(Level::Error));
}

#[quench_test::test]
fn lengths_of_time_read_in_two_units() {
    assert_eq!(span(-5), "0s");
    assert_eq!(span(45), "45s");
    assert_eq!(span(12 * 60 + 30), "12m");
    assert_eq!(span(3 * 3600 + 5 * 60), "3h 05m");
    assert_eq!(span(2 * 86_400 + 4 * 3600 + 59), "2d 4h");
}

#[quench_test::test]
fn sizes_read_in_1024s() {
    assert_eq!(bytes(512), "512 B");
    assert_eq!(bytes(1536), "1.5 KB");
    assert_eq!(bytes(3 * 1024 * 1024 * 1024), "3.0 GB");
}

#[quench_test::test]
fn a_device_waiting_to_enroll_says_how_long_its_code_works() {
    let device = PulleyDevice {
        id: "nas".into(),
        enroll_secs: Some(600),
        ..PulleyDevice::default()
    };
    let notes = gantry_core::pulley::notes(&device);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].key, "ui_pulley_note_enrolling");
    assert_eq!(notes[0].args[0].0, "for");
}

#[quench_test::test]
fn the_enroll_command_is_the_address_and_the_code() {
    let added = gantry_core::NewDevice {
        id: "nas".into(),
        key: "pdk_x".into(),
        server: "https://ennor.ddns.net/gantry".into(),
        code: "K7QM-4XPR".into(),
    };
    assert_eq!(
        added.enroll_command(),
        "pulley agent enroll https://ennor.ddns.net/gantry K7QM-4XPR"
    );
}
