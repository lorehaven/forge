#![allow(clippy::unwrap_used)]

use forge_appdir::AppDir;

fn scratch(name: &str) -> AppDir {
    let dir = std::env::temp_dir().join(format!("forge-appdir-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    AppDir::new(dir)
}

#[quench_test::test]
fn a_file_is_written_whole_and_read_back() {
    let d = scratch("rw");
    assert_eq!(d.read("a"), None);
    d.write("a", "one", false);
    d.write("a", "two", false);
    assert_eq!(d.read("a").as_deref(), Some("two"));
    assert!(!d.file("a.tmp").exists(), "the temporary name is gone");
    let _ = std::fs::remove_dir_all(d.path());
}

#[cfg(unix)]
#[quench_test::test]
fn a_private_file_is_the_users_only() {
    use std::os::unix::fs::PermissionsExt;
    let d = scratch("private");
    d.write("session", "secret", true);
    let mode = std::fs::metadata(d.file("session"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o077, 0);
    let _ = std::fs::remove_dir_all(d.path());
}

#[quench_test::test]
fn removing_a_missing_file_is_fine() {
    let d = scratch("rm");
    d.remove("nothing");
    d.write("x", "1", false);
    d.remove("x");
    assert_eq!(d.read("x"), None);
    let _ = std::fs::remove_dir_all(d.path());
}

#[quench_test::test]
fn the_standard_directory_is_named_for_the_app() {
    assert!(AppDir::standard("sage").path().ends_with("sage"));
}

quench_test::main!();
