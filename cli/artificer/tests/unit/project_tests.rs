//! Tests of `artificer::project`.

use artificer::project::*;

#[quench_test::test]
fn scaffolds_and_refuses_a_used_directory() {
    let root = quench_core::tmp::TempDir::new().unwrap();
    let dir = root.path().join("my proj");
    assert_eq!(scaffold(&dir, "lib").unwrap(), "my_proj");
    assert!(dir.join("src/lib.rs").exists() && !dir.join("src/main.rs").exists());
    assert!(scaffold(&dir, "lib").is_err());
    assert!(scaffold(&root.path().join("x"), "dll").is_err());
}

#[quench_test::test]
fn a_new_project_counts_as_formatted() {
    for kind in ["lib", "bin"] {
        let root = quench_core::tmp::TempDir::new().unwrap();
        scaffold(&root.path().join("p"), kind).unwrap();
        let check = std::process::Command::new("cargo")
            .args(["fmt", "--check"])
            .current_dir(root.path().join("p"))
            .output()
            .unwrap();
        assert!(check.status.success(), "{kind}: {check:?}");
    }
}
