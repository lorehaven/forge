//! Tests of `artificer::sandbox`.

use artificer::config::{Gate, Sandbox};
use std::path::{Path, PathBuf};

use artificer::gate::output_within;
use artificer::sandbox::*;

fn gate() -> Gate {
    Gate {
        sandbox: Sandbox::On,
        memory_mb: 0,
        tree_memory_mb: 0,
        ..Gate::default()
    }
}

async fn sh(gate: &Gate, dir: &Path, script: &str) -> (bool, String) {
    let mut cmd = confined(gate, "sh", Confined::new(dir)).unwrap();
    cmd.args(["-c", script]);
    let out = output_within(cmd, 60).await.unwrap().unwrap();
    (
        out.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

#[quench_test::test]
async fn confined_code_writes_only_its_own_directory_and_sees_no_secrets_or_network() {
    if !available().bwrap {
        eprintln!("skipped: no bubblewrap on this machine");
        return;
    }
    // a directory of "other files" next to the project, outside /tmp (which is private in the sandbox)
    let outside = quench_core::tmp::TempDir::new_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    std::fs::write(outside.path().join("secret"), "hunter2").unwrap();
    let project = quench_core::tmp::TempDir::new().unwrap();
    let gate = gate();
    let dir = project.path();

    assert!(sh(&gate, dir, "echo ok > mine && cat mine").await.0);
    assert_eq!(std::fs::read_to_string(dir.join("mine")).unwrap(), "ok\n");

    let secret = outside.path().join("secret");
    let (ok, seen) = sh(&gate, dir, &format!("cat {}", secret.display())).await;
    assert!(!ok && !seen.contains("hunter2"), "{seen}");
    let victim = outside.path().join("written");
    sh(&gate, dir, &format!("echo x > {}", victim.display())).await;
    assert!(!victim.exists());

    // the home directory is empty and what is written there is gone with the process
    let marker = home().join(".artificer-sandbox-test");
    assert!(
        sh(&gate, dir, "echo x > \"$HOME/.artificer-sandbox-test\"")
            .await
            .0
    );
    assert!(!marker.exists());

    // only the loopback interface exists
    let (_, interfaces) = sh(&gate, dir, "cat /proc/net/dev").await;
    let names: Vec<&str> = interfaces
        .lines()
        .filter_map(|l| l.split_once(':'))
        .map(|(n, _)| n.trim())
        .collect();
    assert_eq!(names, ["lo"], "{interfaces}");

    // the environment of the caller does not come along
    let (_, env) = sh(&gate, dir, "env").await;
    assert!(!env.contains("CARGO_MANIFEST_DIR"), "{env}");

    let mut readable = gate.clone();
    readable.sandbox_read = vec![outside.path().display().to_string()];
    assert!(
        sh(&readable, dir, &format!("cat {}", secret.display()))
            .await
            .0
    );
}

#[quench_test::test]
async fn processes_share_one_memory_limit() {
    if !(available().bwrap && available().scope) {
        eprintln!("skipped: no bubblewrap or no user systemd on this machine");
        return;
    }
    let dir = quench_core::tmp::TempDir::new().unwrap();
    // four shells that hold 60 MB each: fine one at a time, too much together under 128 MB
    let hungry = "for i in 1 2 3 4; do (x=$(head -c 60000000 /dev/zero | tr '\\0' a); sleep 2; echo ${#x}) & pids=\"$pids $!\"; done; \
for p in $pids; do wait $p || exit 1; done";
    let mut gate = gate();
    gate.tree_memory_mb = 128;
    assert!(!sh(&gate, dir.path(), hungry).await.0);
    gate.tree_memory_mb = 2048;
    let (ok, out) = sh(&gate, dir.path(), hungry).await;
    assert!(ok, "{out}");
}

#[quench_test::test]
async fn a_project_builds_and_tests_inside_the_sandbox() {
    if !available().bwrap {
        eprintln!("skipped: no bubblewrap on this machine");
        return;
    }
    let root = quench_core::tmp::TempDir::new().unwrap();
    let (app, dep) = (root.path().join("app"), root.path().join("dep"));
    for (dir, name, extra, lib) in [
        (&dep, "dep", "", "pub fn two() -> u8 { 2 }\n"),
        (
            &app,
            "app",
            "[dependencies]\ndep = { path = \"../dep\" }\n",
            "pub fn four() -> u8 { dep::two() * 2 }\n#[cfg(test)]\nmod t {\n    #[test]\n    fn four() {\n        assert_eq!(super::four(), 4);\n    }\n}\n",
        ),
    ] {
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            format!(
                "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{extra}"
            ),
        )
        .unwrap();
        std::fs::write(dir.join("src/lib.rs"), lib).unwrap();
    }
    let args: Vec<String> = ["test", "--quiet"].map(String::from).to_vec();
    // with a shared build directory and with the project's own
    for target in [Some(root.path().join("shared").display().to_string()), None] {
        let mut gate = gate();
        gate.memory_mb = 16384;
        gate.tree_memory_mb = 32768;
        gate.target_dir = target;
        let cmd = cargo(&gate, &app, &args).await.unwrap();
        let out = output_within(cmd, 300).await.unwrap().unwrap();
        assert!(
            out.status.success(),
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[quench_test::test]
fn local_sources_are_the_workspace_and_path_packages() {
    let metadata = quench_serde::json!({
        "workspace_root": "/w",
        "packages": [
            { "source": null, "manifest_path": "/w/a/Cargo.toml" },
            { "source": null, "manifest_path": "/elsewhere/b/Cargo.toml" },
            { "source": "registry+x", "manifest_path": "/home/u/.cargo/registry/c/Cargo.toml" }
        ]
    });
    assert_eq!(
        local_sources(&metadata),
        ["/elsewhere/b", "/w", "/w/a"].map(PathBuf::from)
    );
}
