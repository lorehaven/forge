use foreman::doctor::{PROGRAMS, find, missing};
use std::ffi::OsStr;

#[cfg(unix)]
#[quench_test::test]
fn a_program_is_found_only_if_it_may_be_run() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let file = dir.path().join("curl");
    std::fs::write(&file, "").unwrap();
    let path = dir.path().as_os_str();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(find("curl", path), None);

    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(find("curl", path), Some(file));
}

#[quench_test::test]
fn what_is_missing_is_named_with_what_it_is_for() {
    let gone = missing(&["curl", "docker"], OsStr::new(""));

    assert_eq!(
        gone.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        ["curl", "docker"]
    );
    for (name, purpose) in gone {
        assert!(!purpose.is_empty(), "{name}");
        assert!(PROGRAMS.iter().any(|(known, _)| *known == name));
    }
}
