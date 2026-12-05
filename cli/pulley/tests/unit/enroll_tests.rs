use pulley::enroll::{nothing_there, parse_allow, settings_toml, write_settings};
use pulley_wire::{Allow, Enrolled};
use quench_core::tmp::TempDir;

fn enrolled() -> Enrolled {
    Enrolled {
        device: "office-pc".into(),
        key: format!("pdk_{}", "ab".repeat(32)),
    }
}

#[quench_test::test]
fn allow_takes_its_three_words_and_nothing_else() {
    let allow = parse_allow(Some("run, update"), &["/data".into()]).unwrap();
    assert_eq!(
        allow,
        Allow {
            run: true,
            config: false,
            update: true,
            roots: vec!["/data".into()],
        }
    );
    assert_eq!(
        parse_allow(None, &[]).unwrap(),
        Allow::default(),
        "nothing by default"
    );
    assert!(
        parse_allow(Some("run,everything"), &[])
            .unwrap_err()
            .contains("everything")
    );
}

#[quench_test::test]
fn the_settings_written_read_back_as_they_were_meant() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("agent").join("agent.toml");
    let allow = Allow {
        run: true,
        config: true,
        update: false,
        // Backslashes (as in every Windows path) and a quote, which TOML must escape.
        roots: vec![
            if cfg!(windows) {
                "C:\\Users\\me\\Documents"
            } else {
                "/home/me/back\\slash"
            }
            .into(),
            if cfg!(windows) {
                "D:\\\"odd\""
            } else {
                "/home/me/\"odd\""
            }
            .into(),
        ],
    };
    let text = settings_toml("https://ennor.ddns.net/gantry", &enrolled(), &allow);
    let config = write_settings(&path, &text, false).unwrap();
    assert_eq!(config.server, "https://ennor.ddns.net/gantry");
    assert_eq!(config.device, "office-pc");
    assert_eq!(config.key, enrolled().key);
    assert_eq!(config.allow, allow);
    assert!(
        !path.with_extension("toml.new").exists(),
        "no temporary file is left"
    );
    #[cfg(unix)]
    assert!(
        !pulley::agent::readable_by_others(&path),
        "the key file is the owner's alone"
    );
}

#[quench_test::test]
fn settings_already_there_are_kept_unless_forced() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("agent.toml");
    let text = settings_toml("https://h/gantry", &enrolled(), &Allow::default());
    write_settings(&path, &text, false).unwrap();
    let refused = nothing_there(&path).unwrap_err();
    assert!(
        refused.contains("office-pc") && refused.contains("--force"),
        "{refused}"
    );
    assert!(write_settings(&path, &text, false).is_err());
    let other = Enrolled {
        device: "nas".into(),
        ..enrolled()
    };
    let replaced = write_settings(
        &path,
        &settings_toml("https://h/gantry", &other, &Allow::default()),
        true,
    )
    .unwrap();
    assert_eq!(replaced.device, "nas");
}
