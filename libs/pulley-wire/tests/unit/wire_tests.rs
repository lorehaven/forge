use pulley_wire::{
    Agent, Command, ConfigFile, JobReport, Report, RunReport, Source, command_path, is_config_name,
    is_device_id, is_key, kinds,
};

#[quench_test::test]
fn a_report_survives_json_both_ways() {
    let report = Report {
        agent: Agent {
            version: "0.3.0".into(),
            hostname: "nas".into(),
            os: "windows".into(),
            arch: "x86_64".into(),
            booted: None,
            started: 100,
            sent: 200,
        },
        contact_error: None,
        config_error: None,
        configs: vec![ConfigFile {
            path: "C:\\Users\\me\\.config\\pulley\\jobs.toml".into(),
            sha256: "ab".into(),
            bytes: 2,
            content: Some("[[jobs]]".into()),
            error: None,
            name: Some("jobs.toml".into()),
        }],
        jobs: vec![JobReport {
            id: "photos".into(),
            src: "/a".into(),
            dest: "/b".into(),
            source: Some(Source {
                state: "unreachable".into(),
                reason: "no route to host".into(),
                since: 150,
            }),
            runs: vec![RunReport {
                started: 1,
                finished: 2,
                outcome: "failed".into(),
                error: "boom".into(),
                ..RunReport::default()
            }],
            ..JobReport::default()
        }],
        ..Report::default()
    };
    let text = quench_serde::json::to_string(&report);
    let back: Report = quench_serde::json::from_str(&text).unwrap();
    assert_eq!(back, report);
    assert!(!back.jobs[0].source.as_ref().unwrap().is_ready());
    assert!(back.jobs[0].runs[0].failed());
}

#[quench_test::test]
fn an_older_agent_that_leaves_fields_out_is_still_read() {
    let back: Report = quench_serde::json::from_str(
        r#"{"agent":{"version":"0.3.0","hostname":"h","os":"linux","started":1,"sent":2},
            "jobs":[{"id":"j","src":"/a","dest":"/b"}]}"#,
    )
    .unwrap();
    assert_eq!(back.jobs[0].id, "j");
    assert!(back.configs.is_empty());
    assert_eq!(back.agent.booted, None);
}

#[quench_test::test]
fn device_keys_are_told_by_their_prefix_and_length() {
    assert!(is_key(&format!("pdk_{}", "a".repeat(43))));
    assert!(!is_key("pdk_short"));
    assert!(!is_key(&format!("lht_{}", "a".repeat(43))));
    assert!(!is_key(&format!("pdk_{} ", "a".repeat(43))));
}

#[quench_test::test]
fn device_ids_are_plain_lowercase_words() {
    assert!(is_device_id("nas"));
    assert!(is_device_id("office-pc-2"));
    assert!(!is_device_id(""));
    assert!(!is_device_id("-nas"));
    assert!(!is_device_id("Nas"));
    assert!(!is_device_id("nas/../x"));
    assert!(!is_device_id(&"a".repeat(64)));
}

#[quench_test::test]
fn config_names_are_plain_toml_file_names() {
    assert!(is_config_name("jobs.toml"));
    assert!(is_config_name("office_2.v1.toml"));
    assert!(!is_config_name(".toml"));
    assert!(!is_config_name(".hidden.toml"));
    assert!(!is_config_name("jobs.yaml"));
    assert!(!is_config_name("../jobs.toml"));
    assert!(!is_config_name("agent/agent.toml"));
    assert!(!is_config_name("a\\b.toml"));
}

#[quench_test::test]
fn a_command_reads_with_only_what_its_kind_needs() {
    let command: Command = quench_serde::json::from_str(r#"{"id":"c1","kind":"reload"}"#).unwrap();
    assert_eq!(command.kind, kinds::RELOAD);
    assert_eq!(command.content, None);
    assert!(kinds::ALL.contains(&command.kind.as_str()));
    assert_eq!(command_path("c1"), "/agent/v1/pulley/commands/c1");
}

#[quench_test::test]
fn enrollment_codes_are_read_loosely_and_shown_in_two_groups() {
    use pulley_wire::{normalize_code, show_code};
    assert_eq!(normalize_code("k7qm-4xpr").as_deref(), Some("K7QM4XPR"));
    assert_eq!(normalize_code(" K7QM 4XPR ").as_deref(), Some("K7QM4XPR"));
    assert_eq!(normalize_code("K7QM-4XP"), None, "too short");
    assert_eq!(
        normalize_code("K7QM-4XP0"),
        None,
        "0 is not in the alphabet"
    );
    assert_eq!(normalize_code("K7QM-4XPRR"), None, "too long");
    assert_eq!(show_code("K7QM4XPR"), "K7QM-4XPR");
}
