use pulley::report::{
    WIDTH, is_notice, percent, scan_summary, short, sync_line, sync_summary, time_left,
};
use pulley::rsync::{Changes, Plan, Progress, Tally};
use std::time::Duration;

const fn secs(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

const fn changes(created: usize, modified: usize, deleted: usize) -> Changes {
    Changes {
        created,
        modified,
        deleted,
    }
}

fn tally(done: Changes, bytes: u64) -> Tally {
    Tally {
        changes: done,
        progress: Some(Progress {
            bytes,
            percent: 0,
            rate: 1024 * 1024,
        }),
        ..Tally::default()
    }
}

#[quench_test::test]
fn the_time_left_follows_the_speed_so_far() {
    assert_eq!(time_left(25, 100, secs(10)), Some(secs(30)));
    assert_eq!(time_left(100, 100, secs(10)), Some(secs(0)));
    // A source that grew since the dry run: nothing is left rather than less than nothing.
    assert_eq!(time_left(120, 100, secs(10)), Some(secs(0)));
}

#[quench_test::test]
fn the_time_left_is_not_guessed_without_something_to_judge_by() {
    assert_eq!(time_left(0, 100, secs(60)), None);
    assert_eq!(time_left(10, 0, secs(60)), None);
    assert_eq!(time_left(10, 100, secs(2)), None);
}

#[quench_test::test]
fn a_percentage_stays_between_none_and_all() {
    assert_eq!(percent(0, 0), 0);
    assert_eq!(percent(1, 3), 33);
    assert_eq!(percent(5, 4), 100);
    assert_eq!(percent(u64::MAX, u64::MAX), 100);
}

#[quench_test::test]
fn the_moving_line_has_the_times_and_the_counts() {
    let plan = Plan {
        changes: changes(40, 10, 2),
        bytes: 4 * 1024 * 1024,
    };
    let line = sync_line(
        &plan,
        &tally(changes(10, 3, 1), 1024 * 1024),
        true,
        secs(60),
    );
    assert_eq!(
        line,
        "  run 1m00s | left 3m00s | 25% | new 10/40 mod 3/10 del 1/2 | 1.0 MB/s"
    );
    let kept = sync_line(&plan, &Tally::default(), false, secs(1));
    assert_eq!(kept, "  run 1s | left ? | 0% | new 0/40 mod 0/10 | 0 B/s");
}

#[quench_test::test]
fn the_moving_line_never_wraps() {
    let big = changes(4_000_000, 4_000_000, 4_000_000);
    let plan = Plan {
        changes: big,
        bytes: u64::MAX,
    };
    let line = sync_line(&plan, &tally(big, 1), true, secs(900_000));
    assert!(line.chars().count() <= WIDTH, "{line}");
    assert!(line.contains("del 4.0M/4.0M"), "{line}");
}

#[quench_test::test]
fn the_scan_summary_says_whether_deletions_will_happen() {
    let plan = Plan {
        changes: changes(2, 1, 3),
        bytes: 2048,
    };
    assert_eq!(
        scan_summary(&plan, true, secs(65)),
        "  scan took 1m05s: 2 new, 1 changed, 3 to delete; 2.0 KB to copy"
    );
    assert!(scan_summary(&plan, false, secs(1)).contains("3 only at the destination (kept"));
}

#[quench_test::test]
fn the_sync_summary_has_what_was_done_and_how_fast() {
    assert_eq!(
        sync_summary(&tally(changes(2, 1, 0), 4096), secs(2)),
        "2s: 2 new, 1 changed, 0 deleted; copied 4.0 KB at 2.0 KB/s"
    );
}

#[quench_test::test]
fn rsyncs_warnings_are_told_from_its_chatter() {
    assert!(is_notice("cannot delete non-empty directory: old"));
    assert!(is_notice("skipping non-regular file \"socket\""));
    assert!(!is_notice("sending incremental file list"));
    assert!(!is_notice("<f+++++++++ skipping-stones.txt"));
}

#[quench_test::test]
fn long_counts_are_shortened() {
    assert_eq!(short(9_999), "9999");
    assert_eq!(short(474_263), "474k");
    assert_eq!(short(4_050_000), "4.0M");
}
