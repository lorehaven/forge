use pulley::config::Job;
use pulley::rsync::{
    Change, Changes, Said, Tally, classify_line, is_remote, parse_progress, run_command,
    run_streaming, run_watched, scan, update_quietly,
};
use std::process::Command;

fn job(src: &std::path::Path, dest: &std::path::Path) -> Job {
    Job {
        id: "test-job".to_string(),
        desc: "test sync".to_string(),
        src: src.display().to_string(),
        dest: dest.display().to_string(),
        delete: false,
        skip: vec![],
        no_confirm: true,
        interval: None,
        marker: None,
        chmod: None,
    }
}

#[quench_test::test]
fn classify_line_recognizes_a_deletion() {
    let change = classify_line("*deleting old-file.txt");
    assert_eq!(change, Some(Change::Delete("old-file.txt".to_string())));
}

#[quench_test::test]
fn classify_line_recognizes_a_new_file() {
    let change = classify_line(">f+++++++++ new-file.txt");
    assert_eq!(
        change,
        Some(Change::Create(Some("new-file.txt".to_string())))
    );
}

#[quench_test::test]
fn classify_line_recognizes_a_new_file_received_from_the_other_side() {
    let change = classify_line("<f+++++++++ new-file.txt");
    assert_eq!(
        change,
        Some(Change::Create(Some("new-file.txt".to_string())))
    );
}

#[quench_test::test]
fn classify_line_recognizes_a_new_directory() {
    let change = classify_line("cd+++++++++ new-dir/");
    assert_eq!(change, Some(Change::Create(Some("new-dir/".to_string()))));
}

#[quench_test::test]
fn classify_line_recognizes_a_modified_file() {
    let change = classify_line(">f.st...... existing-file.txt");
    assert_eq!(
        change,
        Some(Change::Modify(Some("existing-file.txt".to_string())))
    );
}

#[quench_test::test]
fn classify_line_counts_a_change_even_without_a_parseable_path() {
    // No space in the line, so there's nothing after the itemize flags to
    // print - but rsync still reported a change, so it must still count.
    let change = classify_line(">f+++++++++");
    assert_eq!(change, Some(Change::Create(None)));
}

#[quench_test::test]
fn classify_line_ignores_unrelated_output() {
    assert_eq!(classify_line("sending incremental file list"), None);
    assert_eq!(classify_line(""), None);
    assert_eq!(classify_line("total size is 1,234"), None);
}

// `run_command` is generic over any `Command`, so
// they can be exercised with harmless short-lived real processes
// instead of `rsync` itself.

#[quench_test::test]
fn run_command_returns_trimmed_stdout_lines() {
    let mut cmd = Command::new("printf");
    cmd.arg("first\n  second  \nthird/\n");
    let lines = run_command(&mut cmd).unwrap();
    // Lines ending in `/` (directory entries, in rsync's real output)
    // are filtered out.
    assert_eq!(lines, vec!["first".to_string(), "second".to_string()]);
}

#[quench_test::test]
fn run_command_errors_with_stderr_on_a_nonzero_exit() {
    let mut cmd = Command::new("sh");
    cmd.args(["-c", "echo boom 1>&2; exit 3"]);
    let err = run_command(&mut cmd).unwrap_err();
    assert!(err.to_string().contains("boom"), "{err}");
}

#[quench_test::test]
fn a_scan_finds_changes_when_new_files_would_be_created() {
    let src = quench_core::tmp::TempDir::new().unwrap();
    let dest = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(src.path().join("a.txt"), "hello").unwrap();

    let changed = scan(&job(src.path(), dest.path())).unwrap().changes.total() > 0;
    assert!(changed);
    // A dry run must never actually write anything.
    assert!(!dest.path().join("a.txt").exists());
}

#[quench_test::test]
fn a_scan_finds_nothing_when_source_and_dest_already_match() {
    let src = quench_core::tmp::TempDir::new().unwrap();
    let dest = quench_core::tmp::TempDir::new().unwrap();

    let changed = scan(&job(src.path(), dest.path())).unwrap().changes.total() > 0;
    assert!(!changed);
}

#[quench_test::test]
fn a_scan_finds_deletions_when_dest_has_extra_files_and_delete_is_set() {
    let src = quench_core::tmp::TempDir::new().unwrap();
    let dest = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(dest.path().join("stale.txt"), "old").unwrap();

    let changed = scan(&job(src.path(), dest.path())).unwrap().changes.total() > 0;
    assert!(changed);
    // Dry run only reports; it never actually deletes.
    assert!(dest.path().join("stale.txt").exists());
}

#[quench_test::test]
fn update_actually_copies_files_from_source_to_dest() {
    let src = quench_core::tmp::TempDir::new().unwrap();
    let dest = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(src.path().join("a.txt"), "hello").unwrap();

    update_quietly(&job(src.path(), dest.path())).unwrap();

    assert_eq!(
        std::fs::read_to_string(dest.path().join("a.txt")).unwrap(),
        "hello"
    );
}

#[quench_test::test]
fn update_with_delete_removes_files_gone_from_source() {
    let src = quench_core::tmp::TempDir::new().unwrap();
    let dest = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(dest.path().join("stale.txt"), "old").unwrap();

    let mut config = job(src.path(), dest.path());
    config.delete = true;
    update_quietly(&config).unwrap();

    assert!(!dest.path().join("stale.txt").exists());
}

#[quench_test::test]
fn update_with_skip_excludes_the_named_entry() {
    let src = quench_core::tmp::TempDir::new().unwrap();
    let dest = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(src.path().join("keep.txt"), "keep").unwrap();
    std::fs::write(src.path().join("skip.txt"), "skip").unwrap();

    let mut config = job(src.path(), dest.path());
    config.skip = vec!["skip.txt".to_string()];
    update_quietly(&config).unwrap();

    assert!(dest.path().join("keep.txt").exists());
    assert!(!dest.path().join("skip.txt").exists());
}

#[quench_test::test]
fn is_remote_recognises_ssh_and_daemon_sources() {
    assert!(is_remote("losseheil@192.168.0.9:/mnt/backup/genealogy/"));
    assert!(is_remote("host:dir"));
    assert!(is_remote("rsync://host/module/"));
}

#[quench_test::test]
fn is_remote_leaves_local_paths_alone() {
    assert!(!is_remote("/mnt/backup/genealogy/"));
    assert!(!is_remote("relative/dir"));
    assert!(!is_remote("./odd:name/dir"));
    assert!(!is_remote("/a/b:c"));
}

// ── The quiet way: counts, not a line per file ───────────────────────────────────────────────────────────────────

#[quench_test::test]
fn changes_are_described_by_kind_and_leave_out_what_is_zero() {
    assert_eq!(Changes::default().describe(), "no changes");
    assert_eq!(Changes::default().total(), 0);
    let some = Changes {
        created: 12,
        modified: 0,
        deleted: 1,
    };
    assert_eq!(some.describe(), "12 new, 1 deleted");
    assert_eq!(some.total(), 13);
    assert_eq!(
        Changes {
            created: 1,
            modified: 2,
            deleted: 3
        }
        .describe(),
        "1 new, 2 changed, 3 deleted"
    );
}

#[quench_test::test]
fn a_scan_counts_new_changed_and_deleted_files_by_kind() {
    let src = quench_core::tmp::TempDir::new().unwrap();
    let dest = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(src.path().join("same.txt"), "same").unwrap();
    std::fs::write(src.path().join("changed.txt"), "one").unwrap();
    std::fs::write(src.path().join("gone.txt"), "going").unwrap();
    std::fs::create_dir(src.path().join("sub")).unwrap();
    std::fs::write(src.path().join("sub/inside.txt"), "x").unwrap();
    let job = job(src.path(), dest.path());
    update_quietly(&job).expect("the first sync");

    std::fs::write(src.path().join("new.txt"), "new").unwrap();
    std::fs::write(src.path().join("sub/another.txt"), "more").unwrap();
    std::fs::write(src.path().join("changed.txt"), "a longer text").unwrap();
    std::fs::remove_file(src.path().join("gone.txt")).unwrap();

    let found = scan(&job).expect("scan");

    // The bytes of the files to copy: what the time left is judged by.
    assert_eq!(
        found.bytes,
        "new".len() as u64 + "more".len() as u64 + "a longer text".len() as u64
    );
    assert_eq!(
        found.changes,
        Changes {
            created: 2,
            modified: 1,
            deleted: 1
        }
    );
    // Nothing was copied or deleted by looking.
    assert!(!dest.path().join("new.txt").exists());
    assert!(dest.path().join("gone.txt").exists());
}

#[quench_test::test]
fn a_scan_of_a_tree_in_sync_finds_nothing() {
    let src = quench_core::tmp::TempDir::new().unwrap();
    let dest = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(src.path().join("a.txt"), "a").unwrap();
    let job = job(src.path(), dest.path());

    assert_eq!(scan(&job).unwrap().changes.created, 1);

    update_quietly(&job).expect("sync");
    assert_eq!(scan(&job).unwrap().changes, Changes::default());
}

#[quench_test::test]
fn a_quiet_update_copies_and_deletes_like_the_other() {
    let src = quench_core::tmp::TempDir::new().unwrap();
    let dest = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(src.path().join("a.txt"), "hello").unwrap();
    std::fs::write(dest.path().join("old.txt"), "gone at the source").unwrap();
    let mut job = job(src.path(), dest.path());

    // Without `delete` the old file stays.
    update_quietly(&job).expect("sync");
    assert_eq!(
        std::fs::read_to_string(dest.path().join("a.txt")).unwrap(),
        "hello"
    );
    assert!(dest.path().join("old.txt").exists());

    job.delete = true;
    update_quietly(&job).expect("sync");
    assert!(!dest.path().join("old.txt").exists());
}

#[quench_test::test]
fn a_quiet_update_of_a_source_that_cannot_be_read_fails() {
    let dest = quench_core::tmp::TempDir::new().unwrap();
    let missing = std::env::temp_dir().join(format!("pulley-quiet-missing-{}", std::process::id()));
    assert!(update_quietly(&job(&missing, dest.path())).is_err());
}

#[cfg(unix)]
#[quench_test::test]
fn streaming_hands_over_trimmed_lines_without_the_directory_ones() {
    let mut seen = Vec::new();
    run_streaming(
        Command::new("sh").args(["-c", "printf '  a  \\ndir/\\nb\\n'"]),
        |line| seen.push(line.to_string()),
    )
    .unwrap();
    assert_eq!(seen, ["a", "b"]);
}

#[cfg(unix)]
#[quench_test::test]
fn streaming_keeps_only_the_last_of_the_complaints_for_the_error() {
    let error = run_streaming(
        Command::new("sh").args([
            "-c",
            "for i in $(seq 1 50); do echo err$i >&2; done; exit 3",
        ]),
        |_| {},
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("exited with"), "{error}");
    assert!(error.ends_with("err50"), "{error}");
    assert!(
        error.contains("err31 |") && !error.contains("err30 |"),
        "{error}"
    );
}

#[cfg(unix)]
#[quench_test::test]
fn a_jobs_chmod_decides_the_permissions_at_the_destination() {
    use std::os::unix::fs::PermissionsExt;

    let src = quench_core::tmp::TempDir::new().unwrap();
    let dest = quench_core::tmp::TempDir::new().unwrap();
    let dir = src.path().join("private");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "hello").unwrap();
    // Owner only, as a Windows source may arrive.
    for path in [dir.clone(), dir.join("a.txt")] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let mut job = job(src.path(), dest.path());
    job.chmod = Some("Dg+rwx,Fg+rw".to_string());

    update_quietly(&job).unwrap();

    let mode = |path: &str| {
        std::fs::metadata(dest.path().join(path))
            .unwrap()
            .permissions()
            .mode()
            & 0o777
    };
    assert_eq!(mode("private"), 0o770);
    assert_eq!(mode("private/a.txt"), 0o760);
}

#[quench_test::test]
fn a_changed_file_sent_to_the_other_side_is_a_change() {
    assert_eq!(
        classify_line("<f.st...... report.txt"),
        Some(Change::Modify(Some("report.txt".to_string())))
    );
}

#[quench_test::test]
fn progress_is_read_with_or_without_the_unit_after_the_bytes() {
    for line in [
        "4489216  56% 4130164B/s    0:00:00",
        "4489216B  56% 4130164B/s    0:00:00",
    ] {
        let progress = parse_progress(line).unwrap();
        assert_eq!((progress.bytes, progress.rate), (4_489_216, 4_130_164));
    }
}

#[quench_test::test]
fn a_tally_counts_changes_and_keeps_the_latest_progress() {
    let mut tally = Tally::default();
    for line in [
        "sending incremental file list",
        "*deleting   gone",
        "<f+++++++++ new",
        "32768B   0%       0B/s    0:00:00",
        "<f.s....... changed",
        "5000012B  62% 4181181B/s    0:00:01 (xfr#2, to-chk=4/8)",
        ".f...p..... only-permissions",
        "Number of deleted files: 1 (reg: 1)",
        "Total transferred file size: 5000016 bytes",
    ] {
        tally.take(line);
    }
    assert_eq!(
        tally.changes,
        Changes {
            created: 1,
            modified: 1,
            deleted: 1
        }
    );
    assert_eq!(tally.progress.unwrap().bytes, 5_000_012);
    assert_eq!(tally.stats.bytes, 5_000_016);
}

#[cfg(unix)]
#[quench_test::test]
fn a_watched_command_is_heard_while_it_runs_and_ticks_while_it_is_silent() {
    let mut lines = Vec::new();
    let mut complaints = Vec::new();
    let mut ticks = 0;
    let ended = run_watched(
        // Its own directory: the config tests move the process into ones they delete, and a shell started there complains.
        Command::new("sh")
            .current_dir("/")
            .args(["-c", "echo one; echo oops >&2; sleep 0.3; echo two; exit 3"]),
        std::time::Duration::from_millis(50),
        |said| match said {
            Said::Line(line) => lines.push(line.to_string()),
            Said::Complaint(line) => complaints.push(line.to_string()),
            Said::Tick => ticks += 1,
        },
    )
    .unwrap();

    assert_eq!(lines, ["one", "two"]);
    assert_eq!(complaints, ["oops"]);
    assert_eq!(ended.tail, ["oops"]);
    assert_eq!(ended.status.code(), Some(3));
    assert!(ticks >= 2, "{ticks}");
}
