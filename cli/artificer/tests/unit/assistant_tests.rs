//! Tests of `artificer::assistant`.

use artificer::config::{Assistant, Gate};
use artificer::llm::{Client, Message};
use artificer::sandbox;
use artificer::session::{Places, Scope};
use quench_core::error::Result;
use quench_serde::{Value, json};
use std::path::Path;

use artificer::assistant::*;
use std::sync::Mutex;
use tokio::sync::mpsc::unbounded_channel;

/// Plays a fixed list of steps and records what it was asked.
struct Script(Mutex<Vec<String>>, Mutex<Vec<Vec<Message>>>);

impl Script {
    fn new(steps: Vec<Value>) -> Self {
        let mut steps: Vec<String> = steps.into_iter().map(|s| s.to_string()).collect();
        steps.reverse();
        Self(Mutex::new(steps), Mutex::new(Vec::new()))
    }
}

impl Brain for Script {
    async fn next(&self, messages: &[Message]) -> Result<String> {
        self.1.lock().unwrap().push(messages.to_vec());
        Ok(self
            .0
            .lock()
            .unwrap()
            .pop()
            .unwrap_or_else(|| step("reply", &[("s9_content", "(script ended)")]).to_string()))
    }
}

fn step(tool: &str, fields: &[(&str, &str)]) -> Value {
    let mut v = json!({ "s1_tool": tool });
    for (k, val) in fields {
        v[*k] = json!(val);
    }
    v
}

fn env(dir: &Path) -> Env {
    let gate = Gate {
        sandbox: artificer::config::Sandbox::Off,
        ..Gate::default()
    };
    Env {
        root: dir.to_path_buf(),
        gate,
        places: Places {
            root: dir.to_path_buf(),
            global: Some(dir.join("home")),
        },
        project: None,
        busy: false,
        context: String::new(),
        limits: Assistant {
            budget_chars: 280_000,
            ..Assistant::default()
        },
    }
}

async fn ask_with(brain: &Script, env: &Env, msg: &str, answers: Vec<bool>) -> (Done, Vec<String>) {
    let (tx, mut rx) = unbounded_channel();
    let mut answers = answers;
    answers.reverse();
    let seen = tokio::spawn(async move {
        let mut asked = Vec::new();
        while let Some(o) = rx.recv().await {
            if let Out::Ask { question, reply } = o {
                asked.push(question);
                let _ = reply.send(answers.pop().unwrap_or(false));
            }
        }
        asked
    });
    let done = answer(brain, env, &[], msg, &tx).await.unwrap();
    drop(tx);
    (done, seen.await.unwrap())
}

#[quench_test::test]
async fn it_reads_edits_and_answers() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(dir.path().join("a.txt"), "one\ntwo\nthree\n").unwrap();
    let e = env(dir.path());
    let brain = Script::new(vec![
        step("list", &[]),
        step("read", &[("s2_path", "a.txt")]),
        step(
            "edit",
            &[("s2_path", "a.txt"), ("s7_old", "two"), ("s8_new", "2")],
        ),
        step("reply", &[("s9_content", "changed it")]),
    ]);
    let (done, asked) = ask_with(&brain, &e, "change two to 2", vec![]).await;
    assert_eq!(done.outcome, Outcome::Reply("changed it".into()));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "one\n2\nthree\n"
    );
    assert!(
        asked.is_empty(),
        "files in the directory change without a question"
    );
    assert_eq!(done.steps, ["list", "read a.txt", "edit a.txt"]);
    // the model saw each result
    let last = brain.1.lock().unwrap().last().unwrap().clone();
    assert!(
        last.iter().any(|m| m.content.contains("1\tone\n2\ttwo")),
        "{last:?}"
    );
    assert!(
        last.iter()
            .any(|m| m.content.starts_with("Result of edit:\nchanged a.txt"))
    );
}

#[quench_test::test]
async fn paths_that_leave_the_directory_are_refused() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let outside = dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    std::os::unix::fs::symlink(&outside, work.join("link")).unwrap();
    let e = env(&work);
    for bad in ["../outside/x", "/etc/passwd", "link/x"] {
        let r = tool_write(&e, bad, "x");
        assert!(r.contains("outside") || r.contains("link"), "{bad}: {r}");
        assert!(
            tool_read(&work, bad, "", 24_000).contains("outside")
                || tool_read(&work, bad, "", 24_000).contains("link")
        );
    }
    assert!(!outside.join("x").exists());
    assert!(tool_write(&e, ".git/config", "x").contains("not mine"));
    assert!(tool_write(&e, ".artificer/notes.md", "x").contains("not mine"));
}

#[quench_test::test]
async fn a_running_build_makes_the_assistant_read_only() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let mut e = env(dir.path());
    e.busy = true;
    assert!(tool_write(&e, "a", "x").contains("build is running"));
    assert!(tool_edit(&e, "a", "x", "y").contains("build is running"));
    let (tx, _rx) = unbounded_channel();
    assert!(tool_run(&e, "ls", &tx).await.contains("build is running"));
    assert!(system_prompt(&e).contains("only look"));
}

#[quench_test::test]
fn edit_wants_the_text_exactly_once() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(dir.path().join("f"), "x\nx\ny\n").unwrap();
    let e = env(dir.path());
    assert!(tool_edit(&e, "f", "x", "z").contains("occurs 2 times"));
    assert!(tool_edit(&e, "f", "q", "z").contains("not in 'f'"));
    assert!(tool_edit(&e, "f", "", "z").contains("empty"));
    assert!(tool_edit(&e, "f", "y", "z").starts_with("changed f"));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("f")).unwrap(),
        "x\nx\nz\n"
    );
}

#[quench_test::test]
fn long_files_are_read_in_parts_and_searched() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let body: String = (1..=3000).map(|i| format!("line number {i}\n")).collect();
    std::fs::write(dir.path().join("big.txt"), &body).unwrap();
    let first = tool_read(dir.path(), "big.txt", "", 24_000);
    assert!(first.starts_with("1\tline number 1\n"));
    let tail_note = first.lines().last().unwrap();
    assert!(
        tail_note.contains("of 3000; read on with s3_query = "),
        "{tail_note}"
    );
    let next: usize = tail_note
        .rsplit("= ")
        .next()
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(
        tool_read(dir.path(), "big.txt", &next.to_string(), 24_000)
            .starts_with(&format!("{next}\tline number {next}\n"))
    );
    assert!(tool_read(dir.path(), "big.txt", "99999", 24_000).contains("nothing at line"));
    let hit = tool_search(dir.path(), "", "NUMBER 2999");
    assert_eq!(hit, "big.txt:2999: line number 2999");
    assert!(tool_search(dir.path(), "", "nothing like this").starts_with("no line contains"));
}

#[quench_test::test]
fn harmless_commands_are_a_short_list_without_shell_syntax() {
    for yes in [
        "ls",
        "ls src",
        "cargo test",
        "cargo build --release",
        "cargo clippy --quiet",
        "grep -n foo src/lib.rs",
        "cat Cargo.toml",
    ] {
        assert!(is_harmless(yes), "{yes}");
    }
    for no in [
        "rm -rf x",
        "cargo run",
        "cargo install x",
        "ls; rm x",
        "cat a | sh",
        "cat ../x",
        "cat /etc/passwd",
        "ls > x",
        "echo $(x)",
        "cargo test --manifest-path /tmp/x/Cargo.toml",
        "cargo test --config a=b",
        "curl http://x",
        "grep -r foo ~",
        "",
    ] {
        assert!(!is_harmless(no), "{no}");
    }
    assert!(mentions_git("git status"));
    assert!(mentions_git("ls && /usr/bin/git log"));
    assert!(mentions_git("echo $(git rev-parse HEAD)"));
    assert!(!mentions_git("cat gitignore.txt"));
}

#[quench_test::test]
async fn a_command_that_is_not_harmless_waits_for_the_answer() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let e = env(dir.path());
    let brain = Script::new(vec![
        step("run", &[("s4_command", "echo hi > made.txt")]),
        step("run", &[("s4_command", "echo again > second.txt")]),
        step("reply", &[("s9_content", "ok")]),
    ]);
    // sandbox off in the test configuration: the command runs directly, which is what is asked
    let (done, asked) = ask_with(&brain, &e, "go", vec![true, false]).await;
    assert_eq!(done.outcome, Outcome::Reply("ok".into()));
    assert_eq!(asked.len(), 2);
    assert!(
        asked[0].contains("echo hi > made.txt") && asked[0].contains("sandbox is switched off"),
        "{asked:?}"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("made.txt"))
            .unwrap()
            .trim(),
        "hi"
    );
    assert!(
        !dir.path().join("second.txt").exists(),
        "declined: nothing ran"
    );
    let seen = brain.1.lock().unwrap().last().unwrap().clone();
    assert!(seen.iter().any(|m| m.content.contains("did not allow")));
}

#[quench_test::test]
async fn git_is_never_used_and_a_missing_sandbox_stops_commands() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let e = env(dir.path());
    let (tx, mut rx) = unbounded_channel();
    assert!(
        tool_run(&e, "git status", &tx)
            .await
            .contains("never use git")
    );
    assert!(rx.try_recv().is_err(), "no question was asked about git");
    // `auto` on a machine without bubblewrap would run the command unconfined: it does not
    let mut auto = e.clone();
    auto.gate.sandbox = artificer::config::Sandbox::Auto;
    if !sandbox::available().bwrap {
        assert!(
            tool_run(&auto, "ls", &tx)
                .await
                .contains("without a sandbox")
        );
    }
}

#[quench_test::test]
async fn a_global_note_is_asked_about_and_a_project_note_is_not() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let e = env(dir.path());
    let brain = Script::new(vec![
        step(
            "remember",
            &[
                ("s5_scope", "project"),
                ("s9_content", "tests live in tests/"),
            ],
        ),
        step(
            "remember",
            &[("s5_scope", "global"), ("s9_content", "answer in German")],
        ),
        step("reply", &[("s9_content", "noted")]),
    ]);
    let (_, asked) = ask_with(&brain, &e, "remember these", vec![false]).await;
    assert_eq!(asked.len(), 1);
    assert!(asked[0].contains("every project"));
    assert_eq!(e.places.notes(Scope::Project), ["tests live in tests/"]);
    assert!(e.places.notes(Scope::Global).is_empty(), "declined");
    assert!(system_prompt(&e).contains("Notes for this directory:\n- tests live in tests/"));
}

#[quench_test::test]
async fn a_build_ends_the_request_and_an_empty_task_is_sent_back() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let e = env(dir.path());
    let brain = Script::new(vec![
        step("build", &[("s2_path", "todo"), ("s6_kind", "bin")]),
        step(
            "build",
            &[
                ("s2_path", "todo"),
                ("s6_kind", "bin"),
                ("s9_content", "a todo list program"),
            ],
        ),
    ]);
    let (done, _) = ask_with(&brain, &e, "make a todo program", vec![]).await;
    assert_eq!(
        done.outcome,
        Outcome::Build {
            name: "todo".into(),
            kind: "bin".into(),
            task: "a todo list program".into()
        }
    );
}

#[quench_test::test]
async fn unusable_output_is_retried_twice_and_endless_work_is_stopped() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let e = env(dir.path());
    struct Bad;
    impl Brain for Bad {
        async fn next(&self, _: &[Message]) -> Result<String> {
            Ok("not json".to_string())
        }
    }
    let (tx, _rx) = unbounded_channel();
    let done = answer(&Bad, &e, &[], "x", &tx).await.unwrap();
    assert!(matches!(done.outcome, Outcome::Reply(r) if r.contains("usable step")));
    struct Forever;
    impl Brain for Forever {
        async fn next(&self, _: &[Message]) -> Result<String> {
            Ok(step("list", &[]).to_string())
        }
    }
    let done = answer(&Forever, &e, &[], "x", &tx).await.unwrap();
    assert_eq!(done.steps.len(), e.limits.max_steps);
    assert!(matches!(done.outcome, Outcome::Reply(r) if r.contains("all my steps")));
}

#[quench_test::test]
async fn old_results_make_room_when_the_request_grows() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let big = "x".repeat(40_000);
    std::fs::write(dir.path().join("big"), &big).unwrap();
    let e = env(dir.path());
    let mut steps: Vec<Value> = (0..16)
        .map(|_| step("read", &[("s2_path", "big")]))
        .collect();
    steps.push(step("reply", &[("s9_content", "done")]));
    let brain = Script::new(steps);
    let (done, _) = ask_with(&brain, &e, "go", vec![]).await;
    assert_eq!(done.outcome, Outcome::Reply("done".into()));
    let last = brain.1.lock().unwrap().last().unwrap().clone();
    let total: usize = last.iter().map(|m| m.content.len()).sum();
    assert!(
        total < e.limits.budget_chars + 2 * e.limits.result_chars,
        "{total}"
    );
    assert!(
        last.iter()
            .any(|m| m.content.contains("left out to save room"))
    );
}

#[quench_test::test]
fn the_schema_keys_sort_with_the_tool_first_and_the_text_last() {
    let sent = quench_serde::json::to_string(&artificer::llm::sorted(&action_schema()));
    let at = |k: &str| sent.find(&format!("\"{k}\":{{")).unwrap();
    let keys = [
        "s1_tool",
        "s2_path",
        "s3_query",
        "s4_command",
        "s5_scope",
        "s6_kind",
        "s7_old",
        "s8_new",
        "s9_content",
    ];
    assert!(keys.windows(2).all(|w| at(w[0]) < at(w[1])), "{sent}");
}

/// The real client against a stand-in server: the request carries the action schema, and the reply text comes back.
#[quench_test::test]
async fn the_client_asks_for_the_action_schema_and_returns_the_text() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut got = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let n = sock.read(&mut buf).await.unwrap();
            got.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&got).to_string();
            if let Some(at) = text.find("\r\n\r\n") {
                let want: usize = text[..at]
                    .lines()
                    .find_map(|l| {
                        l.to_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse().unwrap())
                    })
                    .unwrap_or(0);
                if got.len() >= at + 4 + want {
                    break;
                }
            }
        }
        let reply = json!({ "choices": [{ "message": { "content": step("reply", &[("s9_content", "hi")]).to_string() }, "finish_reason": "stop" }], "usage": {} }).to_string();
        let response = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
            reply.len()
        );
        sock.write_all(response.as_bytes()).await.unwrap();
        String::from_utf8_lossy(&got).to_string()
    });
    let cfg: artificer::config::Config = quench_serde::toml::from_str(&format!(
        "[models.planner]\nurl = \"http://127.0.0.1:{port}/v1\"\nmodel = \"p\"\n[models.worker]\nurl = \"http://127.0.0.1:{port}/v1\"\nmodel = \"p\"\n[gate]\ncommands = [[\"cargo\", \"test\"]]\n"
    ))
    .unwrap();
    let client = Client::new(cfg.models.planner).unwrap();
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let (tx, _rx) = unbounded_channel();
    let done = answer(&client, &env(dir.path()), &[], "hello", &tx)
        .await
        .unwrap();
    assert_eq!(done.outcome, Outcome::Reply("hi".into()));
    let request = server.await.unwrap();
    assert!(
        request.contains("\"json_schema\"")
            && request.contains("s1_tool")
            && request.contains("\"strict\":true"),
        "{request}"
    );
    assert!(
        request.contains("You are artificer") && request.contains("hello"),
        "{request}"
    );
}

/// With a real sandbox: commands see the directory, write only there, and have no network.
#[quench_test::test]
async fn commands_run_confined_where_the_sandbox_works() {
    if !sandbox::available().bwrap {
        return;
    }
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(dir.path().join("in.txt"), "inside\n").unwrap();
    let mut e = env(dir.path());
    e.gate.sandbox = artificer::config::Sandbox::On;
    e.gate.tree_memory_mb = 0;
    let (tx, mut rx) = unbounded_channel();
    let answerer = tokio::spawn(async move {
        while let Some(o) = rx.recv().await {
            if let Out::Ask { reply, .. } = o {
                let _ = reply.send(true);
            }
        }
    });
    let r = tool_run(&e, "cat in.txt", &tx).await;
    assert!(r.starts_with("exit 0") && r.contains("inside"), "{r}");
    let r = tool_run(&e, "echo made > out.txt && cat out.txt", &tx).await;
    assert!(r.contains("made"), "{r}");
    assert!(dir.path().join("out.txt").exists());
    let r = tool_run(&e, "echo x > /etc/artificer-test || echo blocked", &tx).await;
    assert!(r.contains("blocked"), "{r}");
    assert!(!Path::new("/etc/artificer-test").exists());
    drop(tx);
    answerer.await.unwrap();
}

#[quench_test::test]
async fn too_much_looking_in_a_row_is_answered_with_the_order_to_act() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(dir.path().join("a.txt"), "x\n").unwrap();
    let mut e = env(dir.path());
    e.limits.explore_steps = 3;
    // three looks, a fourth that is refused, a change that resets the count, a look that is allowed again
    let brain = Script::new(vec![
        step("read", &[("s2_path", "a.txt")]),
        step("list", &[]),
        step("search", &[("s3_query", "x")]),
        step("read", &[("s2_path", "a.txt")]),
        step("write", &[("s2_path", "b.txt"), ("s9_content", "y\n")]),
        step("read", &[("s2_path", "b.txt")]),
        step("reply", &[("s9_content", "done")]),
    ]);
    let (done, _) = ask_with(&brain, &e, "go", vec![]).await;
    assert_eq!(done.outcome, Outcome::Reply("done".into()));
    let seen = brain.1.lock().unwrap().last().unwrap().clone();
    let said: Vec<&str> = seen.iter().map(|m| m.content.as_str()).collect();
    assert_eq!(
        said.iter()
            .filter(|m| m.contains("that is enough. Act now"))
            .count(),
        1,
        "only the fourth look is refused: {said:?}"
    );
    assert!(
        said.iter().any(|m| m.starts_with("Result of read:\n1\ty")),
        "the look after the write works"
    );
    // 0 means no limit
    e.limits.explore_steps = 0;
    let brain = Script::new(vec![
        step("list", &[]),
        step("list", &[]),
        step("list", &[]),
        step("list", &[]),
        step("reply", &[("s9_content", "ok")]),
    ]);
    ask_with(&brain, &e, "go", vec![]).await;
    let seen = brain.1.lock().unwrap().last().unwrap().clone();
    assert!(!seen.iter().any(|m| m.content.contains("Act now")));
}

#[quench_test::test]
fn a_chain_of_harmless_commands_is_harmless_and_anything_else_in_it_is_not() {
    for yes in [
        "cargo fmt --check && cargo clippy --all-targets && cargo test",
        "ls && cat Cargo.toml",
        "cargo check --all-targets&&cargo test",
    ] {
        assert!(is_harmless(yes), "{yes}");
    }
    for no in [
        "cargo test && rm -rf target",
        "ls && ls ../x",
        "ls && cargo run",
        "ls && ",
        "ls || ls",
        "ls & ls",
        "cargo test && cat /etc/passwd",
        "ls && ls; rm x",
        "ls && cargo test --manifest-path /tmp/x/Cargo.toml",
    ] {
        assert!(!is_harmless(no), "{no}");
    }
    assert_eq!(chain("a &&  b&&c"), ["a", "b", "c"]);
    assert_eq!(chain("a"), ["a"]);
}

#[quench_test::test]
async fn a_chain_runs_one_command_after_the_other_and_stops_at_the_first_that_fails() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    std::fs::write(dir.path().join("a.txt"), "one\ntwo\n").unwrap();
    let e = env(dir.path());
    let (tx, mut rx) = unbounded_channel();
    let out = tool_run(&e, "wc -l a.txt && cat missing.txt && ls", &tx).await;
    assert!(out.contains("$ wc -l a.txt\nexit 0\n2 a.txt"), "{out}");
    assert!(out.contains("$ cat missing.txt\nexit 1"), "{out}");
    assert!(
        !out.contains("$ ls"),
        "the third command was not started: {out}"
    );
    assert!(
        rx.try_recv().is_err(),
        "a chain of harmless commands is not asked about"
    );
    // one command keeps the shape it had
    let one = tool_run(&e, "wc -l a.txt", &tx).await;
    assert!(one.starts_with("exit 0\n"), "{one}");
}

#[quench_test::test]
fn the_prompt_says_to_edit_directly_and_to_keep_build_for_new_programs() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let prompt = system_prompt(&env(dir.path()));
    assert!(
        prompt.contains("Make changes yourself with `edit` and `write`"),
        "{prompt}"
    );
    assert!(prompt.contains("Use `build` only to create a new program or library"));
    assert!(!prompt.contains("is a job for `build`"));
}
