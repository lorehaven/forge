//! Tests of `artificer::cli`.

use artificer::config::Gate;
use std::path::Path;
use std::time::Duration;

use artificer::cli::*;
use artificer::config::Sandbox;

/// The stand-ins of these tests are system programs and scripts: no sandbox, no limits.
fn plain() -> Gate {
    Gate {
        sandbox: Sandbox::Off,
        memory_mb: 0,
        ..Gate::default()
    }
}

fn case(args: &[&str]) -> Case {
    Case {
        args: args.iter().map(std::string::ToString::to_string).collect(),
        stdin: String::new(),
        stdout: None,
        stdout_contains: None,
        code: 0,
        stderr_contains: None,
        files: std::collections::BTreeMap::default(),
        either_stream: false,
    }
}

#[quench_test::test]
async fn a_case_gets_the_input_files_it_lists_and_only_safe_names() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let cat = Path::new("/bin/cat");
    let mut reads = case(&["a.txt", "sub/b.txt"]);
    reads.files.insert("a.txt".into(), "alpha\n".into());
    reads.files.insert("sub/b.txt".into(), "beta\n".into());
    reads.stdout = Some("alpha\nbeta".into());
    assert_eq!(
        run_cases(cat, dir.path(), &[reads], &plain())
            .await
            .unwrap(),
        None
    );
    // without the file the program (rightly) fails, which is what the generated smoke cases used to hit
    let missing = case(&["nope.txt"]);
    assert!(
        run_cases(cat, dir.path(), &[missing], &plain())
            .await
            .unwrap()
            .unwrap()
            .contains("exit code 1")
    );
    // names from a model never leave the directory
    let mut evil = case(&[]);
    evil.files.insert("../escape.txt".into(), "x".into());
    assert!(
        run_cases(cat, dir.path(), &[evil], &plain())
            .await
            .unwrap()
            .unwrap()
            .contains("not allowed")
    );
    assert!(!dir.path().parent().unwrap().join("escape.txt").exists());
}

/// A stand-in program that keeps its own file, as `/bin/sh -c`: nothing executable has to be written.
const NOTES: &str = r#"case "$1" in
  add) echo "$2" >> notes.txt ;;
  list) if grep -q stale notes.txt && [ -n "$2" ]; then echo "thread 'main' panicked at src/main.rs:1:1:" >&2; exit 101; fi; cat notes.txt ;;
  clear) rm notes.txt ;;
  link) ln -s "$2" "$3" ;;
  *) echo "usage: notes add|list" >&2; exit 2 ;;
esac"#;

fn notes(args: &[&str], files: &[(&str, &str)], stdout: Option<&str>) -> Case {
    let mut c = case(&[&["-c", NOTES, "notes"], args].concat());
    c.files = files
        .iter()
        .map(|(n, t)| (n.to_string(), t.to_string()))
        .collect();
    c.stdout = stdout.map(str::to_string);
    c
}

async fn sh(dir: &Path, cases: &[Case]) -> Option<String> {
    run_cases(Path::new("/bin/sh"), dir, cases, &plain())
        .await
        .unwrap()
}

#[quench_test::test]
async fn a_file_the_program_wrote_is_not_replaced_by_a_later_example() {
    // the examples list the program's own file again, emptied and with other content: what it stored stays
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let cases = [
        notes(&["add", "milk"], &[], None),
        notes(&["add", "report"], &[("notes.txt", "")], None),
        notes(&["list"], &[("notes.txt", "other\n")], Some("milk\nreport")),
    ];
    assert_eq!(sh(dir.path(), &cases).await, None);

    // so does a file it removed
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let mut gone = notes(&["list"], &[("notes.txt", "back\n")], None);
    gone.code = 1;
    let cases = [
        notes(&["add", "milk"], &[], None),
        notes(&["clear"], &[], None),
        gone,
    ];
    let result = sh(dir.path(), &cases).await;
    assert!(!dir.path().join("notes.txt").exists(), "{result:?}");

    // a file it was only given and read: seeded before its first write, and replaced by the next example
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let cases = [
        notes(&["list"], &[("notes.txt", "one\n")], Some("one")),
        notes(&["list"], &[("notes.txt", "two\n")], Some("two")),
        notes(&["add", "three"], &[], None),
        notes(&["list"], &[("notes.txt", "four\n")], Some("two\nthree")),
    ];
    assert_eq!(sh(dir.path(), &cases).await, None);
}

#[quench_test::test]
async fn the_edge_runs_leave_the_programs_file_alone_too() {
    let cases = [
        notes(&["add", "milk"], &[], None),
        notes(&["list", "1"], &[("notes.txt", "stale\n")], None),
    ];
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let gate = plain();
    let sh = Path::new("/bin/sh");
    let mut written = Written::default();
    let ran = run_cases_noting(sh, dir.path(), &cases, &gate, &mut written).await;
    assert_eq!(ran.unwrap(), None);
    let crash = first_crash(sh, dir.path(), &cases, &gate, &mut written).await;
    assert_eq!(crash.unwrap(), None);
    // the edge runs add lines of their own; the example's other content never arrived
    let kept = std::fs::read_to_string(dir.path().join("notes.txt")).unwrap();
    assert!(
        kept.starts_with("milk\n") && !kept.contains("stale"),
        "{kept:?}"
    );
}

#[quench_test::test]
async fn example_files_are_not_written_through_a_link_the_program_made() {
    let outside = quench_core::tmp::TempDir::new().unwrap();
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let away = outside.path().to_str().unwrap();
    let file = outside.path().join("kept");
    std::fs::write(&file, "mine").unwrap();
    // a linked directory and a linked file, made in a run before any example named them
    let cases = [
        notes(&["link", away, "sub"], &[], None),
        notes(&["link", file.to_str().unwrap(), "in.txt"], &[], None),
        notes(
            &["add", "x"],
            &[("sub/new", "theirs"), ("in.txt", "theirs")],
            None,
        ),
    ];
    assert_eq!(sh(dir.path(), &cases).await, None);
    assert!(!outside.path().join("new").exists());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine");
}

#[quench_test::test]
async fn a_made_up_failure_may_say_it_on_stderr() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let mut bare = notes(&[], &[], None);
    bare.code = 2;
    bare.stdout_contains = Some("usage".into());
    // an example from a task file means stdout
    let why = sh(dir.path(), std::slice::from_ref(&bare)).await.unwrap();
    assert!(why.contains("lacks \"usage\""), "{why}");
    bare.either_stream = true;
    assert_eq!(sh(dir.path(), std::slice::from_ref(&bare)).await, None);
    bare.stdout_contains = Some("no such word".into());
    let why = sh(dir.path(), &[bare]).await.unwrap();
    assert!(why.contains("and stderr \"usage: notes"), "{why}");
    // and a task file cannot ask for the leniency
    let read: Case = quench_serde::toml::from_str("code = 2\neither_stream = true\n").unwrap();
    assert!(!read.either_stream);
}

#[quench_test::test]
async fn edge_variants_find_a_crash_the_examples_miss() {
    let variants = edge_variants(&[case(&["done", "1"])]);
    let args: Vec<Vec<&str>> = variants
        .iter()
        .map(|c| c.args.iter().map(String::as_str).collect())
        .collect();
    for wanted in [vec!["done", "0"], vec!["done", "-1"], vec!["done"], vec![]] {
        assert!(args.contains(&wanted), "{args:?}");
    }
    assert!(
        !args.contains(&vec!["done", "1"]),
        "the example itself ran already"
    );
    assert!(
        edge_variants(&vec![
            case(&["1", "2", "3", "4", "5", "6", "7", "8", "9"]);
            3
        ])
        .len()
            <= 24
    );

    let dir = quench_core::tmp::TempDir::new().unwrap();
    let program = dir.path().join("todo");
    // a stand-in that panics on `done 0` only, the way the real one did
    std::fs::write(
        &program,
        "#!/bin/sh\n[ \"$2\" = 0 ] && echo \"thread 'main' panicked at src/main.rs:60:53:\" >&2 && echo 'attempt to subtract with overflow' >&2 && exit 101\nexit 1\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    // another test's child may still hold the file open for writing for a moment ("text file busy")
    let mut result = first_crash(
        &program,
        dir.path(),
        &[case(&["done", "1"])],
        &plain(),
        &mut Written::default(),
    )
    .await;
    for _ in 0..50 {
        if result.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        result = first_crash(
            &program,
            dir.path(),
            &[case(&["done", "1"])],
            &plain(),
            &mut Written::default(),
        )
        .await;
    }
    let found = result.unwrap().unwrap();
    assert!(
        found.contains("\"done\", \"0\"") && found.contains("subtract with overflow"),
        "{found}"
    );
    assert_eq!(
        first_crash(
            Path::new("/bin/true"),
            dir.path(),
            &[case(&["1"])],
            &plain(),
            &mut Written::default()
        )
        .await
        .unwrap(),
        None
    );
}

#[quench_test::test]
async fn matches_and_reports_the_first_mismatch() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let echo = Path::new("/bin/echo");
    let mut ok = case(&["hello", "world"]);
    ok.stdout = Some("hello world".into());
    let mut contains = case(&["abc def"]);
    contains.stdout_contains = Some("c d".into());
    assert_eq!(
        run_cases(echo, dir.path(), &[ok.clone(), contains], &plain())
            .await
            .unwrap(),
        None
    );

    let mut wrong = case(&["x"]);
    wrong.stdout = Some("y".into());
    let why = run_cases(echo, dir.path(), &[ok, wrong], &plain())
        .await
        .unwrap()
        .unwrap();
    assert!(
        why.starts_with("case 2") && why.contains("expected \"y\""),
        "{why}"
    );

    let mut code = case(&[]);
    code.code = 3;
    assert!(
        run_cases(echo, dir.path(), &[code], &plain())
            .await
            .unwrap()
            .unwrap()
            .contains("exit code 0, expected 3")
    );
}
