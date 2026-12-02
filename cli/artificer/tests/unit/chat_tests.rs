//! Tests of `artificer::chat`.

use artificer::config::Config;
use artificer::llm::Message;
use artificer::session::{Places, Scope, Session};
use artificer::{assistant, repo};
use std::path::{Path, PathBuf};

use artificer::chat::*;
use quench_serde::json;

fn chat() -> Chat {
    let cfg: Config = quench_serde::toml::from_str(
        r#"
[models.planner]
url = "http://127.0.0.1:1/v1"
model = "p"
[models.worker]
url = "http://127.0.0.1:2/v1"
model = "w"
[gate]
commands = [["cargo", "test"]]
"#,
    )
    .unwrap();
    Chat::new(cfg, std::env::temp_dir().join("artificer-chat-test-root"))
}

fn texts(effects: &[Effect]) -> Vec<String> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Say(l) => Some(l.text.clone()),
            _ => None,
        })
        .collect()
}

fn done(s: Submit) -> Vec<Effect> {
    match s {
        Submit::Done(e) => e,
        Submit::Turn { .. } => panic!("expected a local answer"),
    }
}

fn intent(kind: &str, name: &str, task: &str) -> Intent {
    Intent {
        intent: kind.into(),
        name: name.into(),
        kind: "lib".into(),
        task: task.into(),
        reply: String::new(),
        questions: Vec::new(),
    }
}

#[quench_test::test]
fn clarifying_questions_become_a_choice_and_the_answers_go_back_through_the_router() {
    let mut c = chat();
    let mut ask = intent("clarify", "", "");
    ask.reply = "Two things decide how this behaves.".into();
    let opt = |l: &str| Choice {
        label: l.into(),
        description: String::new(),
    };
    ask.questions = vec![
        Question {
            header: "Scope".into(),
            question: "How much parity?".into(),
            options: vec![opt("Full (Recommended)"), opt("Subset")],
            multi: false,
        },
        // a question with one option cannot be a choice and is dropped
        Question {
            header: "x".into(),
            question: "Pointless?".into(),
            options: vec![opt("only")],
            multi: false,
        },
    ];
    let out = c.intent(ask);
    let asked: Vec<&Vec<Question>> = out
        .iter()
        .filter_map(|e| match e {
            Effect::Choose(q) => Some(q),
            _ => None,
        })
        .collect();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].len(), 1, "{asked:?}");
    assert_eq!(texts(&out), vec!["Two things decide how this behaves."]);
    match c.choices_done(&[("How much parity?".to_string(), "Full".to_string())]) {
        Submit::Turn { message } => {
            assert!(message.starts_with("Answers to your questions"));
            assert!(message.contains("How much parity? Full"));
        }
        Submit::Done(_) => panic!("answers must reach the router"),
    }
    // without usable questions the reply is shown as text, as before
    let mut plain = intent("clarify", "", "");
    plain.reply = "Which format?".into();
    assert_eq!(texts(&c.intent(plain)), vec!["Which format?"]);
}

#[quench_test::test]
fn open_issues_are_offered_for_fixing_with_the_original_task_as_the_specification() {
    let mut c = chat();
    // the first run asks before running generated code
    c.intent(intent("new_project", "uniqq", "Build a clone of `uniq`"));
    c.submit("y");
    c.run_ended(PathBuf::from("/work/uniqq"));
    assert!(
        c.run_finished(Vec::new(), false).is_empty(),
        "nothing open, nothing to offer"
    );
    let offer = c.run_finished(vec!["exit code differs".to_string()], false);
    assert_eq!(texts(&offer), vec!["Fix the 1 open issue now? [y/N]"]);
    assert!(
        c.context().contains("exit code differs"),
        "'fix those' must have something to work from"
    );
    let yes = done(c.submit("y"));
    let task = yes
        .iter()
        .find_map(|e| match e {
            Effect::Run {
                task,
                scaffold: None,
                ..
            } => Some(task.clone()),
            _ => None,
        })
        .expect("a follow-up run");
    assert!(
        task.starts_with("Build a clone of `uniq`") && task.contains("- exit code differs"),
        "{task}"
    );
    // declining runs nothing
    c.run_ended(PathBuf::from("/work/uniqq"));
    c.run_finished(vec!["again".to_string()], false);
    assert!(
        !done(c.submit("n"))
            .iter()
            .any(|e| matches!(e, Effect::Run { .. }))
    );
}

#[quench_test::test]
fn a_run_stopped_by_its_time_limit_is_offered_to_be_finished() {
    let mut c = chat();
    c.intent(intent("new_project", "longest", "Build `longest`"));
    c.submit("y");
    c.run_ended(PathBuf::from("/work/longest"));
    let offer = c.run_finished(Vec::new(), true);
    assert_eq!(
        texts(&offer),
        vec!["The run stopped at its time limit. Finish it now? [y/N]"]
    );
    let task = done(c.submit("y"))
        .iter()
        .find_map(|e| match e {
            Effect::Run { task, .. } => Some(task.clone()),
            _ => None,
        })
        .expect("a follow-up run");
    assert!(
        task.starts_with("Build `longest`") && task.contains("Build what is missing"),
        "{task}"
    );
    // the limit is the run's, not a requirement of the product
    assert!(!task.contains("time budget"), "{task}");
}

#[quench_test::test]
fn names_become_safe_directory_names_and_paths_stay_inside() {
    assert_eq!(slug("My CSV Tool!!"), "my-csv-tool");
    assert_eq!(slug("../../etc"), "etc");
    assert_eq!(slug("???"), "project");
    let root = Path::new("/work");
    assert_eq!(
        inside(root, "app/sub"),
        Some(PathBuf::from("/work/app/sub"))
    );
    assert_eq!(inside(root, "../x"), None);
    assert_eq!(inside(root, "/etc"), None);
    assert_eq!(inside(root, "a/../../b"), None);
}

#[quench_test::test]
fn a_new_project_asks_once_before_running_generated_code_and_then_never_again() {
    let mut c = chat();
    let effects = c.intent(intent("new_project", "Word Count", "a word counter"));
    assert!(
        texts(&effects)
            .iter()
            .any(|t| t.contains("runs code the models write")
                || t.contains("builds and runs code")),
        "{:?}",
        texts(&effects)
    );
    assert!(
        !effects.iter().any(|e| matches!(e, Effect::Run { .. })),
        "nothing runs before the answer"
    );
    // "no" runs nothing
    let no = done(c.submit("no"));
    assert!(!no.iter().any(|e| matches!(e, Effect::Run { .. })));
    // ask again, say yes
    c.intent(intent("new_project", "Word Count", "a word counter"));
    let yes_effects = done(c.submit("yes"));
    let run = yes_effects.iter().find_map(|e| match e {
        Effect::Run { dir, scaffold, .. } => Some((dir.clone(), scaffold.clone())),
        _ => None,
    });
    assert_eq!(run.unwrap().1.as_deref(), Some("lib"));
    // the permission lasts for the session
    let again = c.intent(intent("new_project", "Other", "another"));
    assert!(
        again.iter().any(|e| matches!(e, Effect::Run { .. })),
        "no second question"
    );
}

#[quench_test::test]
fn a_change_needs_a_current_project() {
    let mut c = chat();
    let none = c.intent(intent("change", "", "add a flag"));
    assert!(texts(&none)[0].contains("no current project"));
    c.project = Some(PathBuf::from("/work/app"));
    c.code_ok = true;
    let some = c.intent(intent("change", "", "add a flag"));
    assert!(some.iter().any(
        |e| matches!(e, Effect::Run { dir, scaffold: None, .. } if dir == Path::new("/work/app"))
    ));
}

#[quench_test::test]
fn git_is_refused_in_every_form_and_the_switch_is_on() {
    let mut c = chat();
    assert!(
        !repo::git_allowed(),
        "starting a session forbids git for the process"
    );
    let out = c.intent(Intent {
        intent: "git".into(),
        name: String::new(),
        kind: "bin".into(),
        task: String::new(),
        reply: "I never use git.".into(),
        questions: Vec::new(),
    });
    assert_eq!(texts(&out), vec!["I never use git."]);
    let cmd = done(c.submit("/git"));
    assert!(texts(&cmd).iter().any(|t| t.contains("never use git")));
}

#[quench_test::test]
fn questions_and_commands_that_change_things_wait_for_a_yes() {
    let mut c = chat();
    let ask = done(c.submit("/models down"));
    assert!(ask.iter().any(|e| matches!(
        e,
        Effect::Say(Line {
            role: Role::Ask,
            ..
        })
    )));
    let no = done(c.submit("nope"));
    assert!(!no.iter().any(|e| matches!(e, Effect::ModelsDown)));
    done(c.submit("/models up"));
    let yes = done(c.submit("y"));
    assert!(yes.iter().any(|e| matches!(e, Effect::ModelsUp)));
    // the answer is consumed: it is not treated as a request
    assert!(!yes.iter().any(|e| matches!(e, Effect::Run { .. })));
}

#[quench_test::test]
fn the_pipelines_question_is_answered_by_the_next_line() {
    let mut c = chat();
    let asked = c.ask_plan(&["step \"x\" edits Cargo.toml".to_string()]);
    assert!(texts(&asked)[0].contains("Cargo.toml") && texts(&asked)[0].contains("[y/N]"));
    let answer = done(c.submit("yes"));
    assert!(answer.iter().any(|e| matches!(e, Effect::Approve(true))));
    c.ask_plan(&["x".to_string()]);
    let answer = done(c.submit("hmm, not sure"));
    assert!(
        answer.iter().any(|e| matches!(e, Effect::Approve(false))),
        "anything but a clear yes is a no"
    );
}

#[quench_test::test]
fn project_paths_outside_the_directory_are_refused_and_messages_during_a_run_wait() {
    let mut c = chat();
    let out = done(c.submit("/project ../elsewhere"));
    assert!(texts(&out).iter().any(|t| t.contains("only work inside")));
    c.running = true;
    let busy = done(c.submit("also add tests"));
    assert!(
        texts(&busy)
            .iter()
            .any(|t| t.contains("run is in progress"))
    );
    let stop = done(c.submit("/stop"));
    assert!(stop.iter().any(|e| matches!(e, Effect::Stop)));
}

#[quench_test::test]
fn pipeline_events_become_short_transcript_lines() {
    let step = json!({ "kind": "step-done", "data": { "title": "Add parser", "attempts": 2 } });
    let lines = event_lines(&step);
    assert_eq!(
        (lines[0].role, lines[0].text.as_str()),
        (Role::Good, "Add parser · 2 attempts")
    );
    let gate = json!({ "kind": "gate", "data": { "ok": false, "output": "\nerror[E0382]: borrow of moved value\n  --> src/lib.rs" } });
    assert!(event_lines(&gate)[0].text.contains("E0382"));
    assert!(event_lines(&json!({ "kind": "worker", "data": { "reply": "long text" } })).is_empty());
    assert!(
        event_lines(&json!({ "kind": "gate", "data": { "ok": true, "output": "" } })).is_empty()
    );
}

/// A chat in a real temporary directory, with global notes kept inside it too.
fn chat_in(dir: &Path) -> Chat {
    let mut c = chat();
    c.root = dir.to_path_buf();
    c.run_dir = dir.join(".artificer");
    c.places = Places {
        root: dir.to_path_buf(),
        global: Some(dir.join("home")),
    };
    c
}

#[quench_test::test]
fn a_conversation_is_recorded_and_taken_up_again_in_a_later_chat() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let mut c = chat_in(dir.path());
    c.attach(Session::create(dir.path()).unwrap(), false);
    assert!(matches!(
        c.submit("what does main do?"),
        Submit::Turn { .. }
    ));
    c.turn_done(assistant::Done {
        outcome: assistant::Outcome::Reply("It prints hello.".into()),
        steps: vec!["read src/main.rs".into()],
    });
    c.note_summary("built fine".into());
    let id = Session::latest(dir.path()).unwrap().id;

    let mut later = chat_in(dir.path());
    let shown = later.attach(Session::open(dir.path(), &id).unwrap(), true);
    let said = texts(&shown);
    assert!(
        said[0].starts_with("Resumed session") && said[0].contains("1 message of yours"),
        "{said:?}"
    );
    assert_eq!(&said[1..], ["what does main do?", "It prints hello."]);
    let (env, convo) = later.turn_input();
    assert_eq!(
        convo
            .iter()
            .map(|m| (m.role, m.content.as_str()))
            .collect::<Vec<_>>(),
        [
            ("user", "what does main do?"),
            ("assistant", "It prints hello.")
        ]
    );
    assert!(
        env.context.contains("Last run: built fine"),
        "{}",
        env.context
    );
    // what the assistant did to answer is in the record, but not given to the model again
    let items = Session::open(dir.path(), &id).unwrap().items();
    assert!(
        items
            .iter()
            .any(|i| i.role == "step" && i.text == "read src/main.rs")
    );
}

#[quench_test::test]
fn the_conversation_given_to_the_assistant_alternates_and_starts_with_the_person() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let mut c = chat_in(dir.path());
    c.convo = vec![
        Message::assistant("old answer"),
        Message::user("a"),
        Message::user("b"),
        Message::assistant("c"),
    ];
    let (_, convo) = c.turn_input();
    assert_eq!(
        convo
            .iter()
            .map(|m| (m.role, m.content.as_str()))
            .collect::<Vec<_>>(),
        [("user", "a\n\nb"), ("assistant", "c")]
    );
}

#[quench_test::test]
fn a_build_from_the_assistant_goes_through_the_usual_question_first() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let mut c = chat_in(dir.path());
    let out = c.turn_done(assistant::Done {
        outcome: assistant::Outcome::Build {
            name: "todo".into(),
            kind: "bin".into(),
            task: "a todo list".into(),
        },
        steps: Vec::new(),
    });
    assert!(
        texts(&out).iter().any(|t| t.contains("Continue? [y/N]")),
        "{:?}",
        texts(&out)
    );
    assert!(
        !out.iter().any(|e| matches!(e, Effect::Run { .. })),
        "nothing runs before the yes"
    );
    assert!(done(c.submit("y")).iter().any(|e| matches!(
        e,
        Effect::Run {
            scaffold: Some(_),
            ..
        }
    )));
    // with a project and no name, it is a change to that project
    let mut d = chat_in(dir.path());
    d.project = Some(dir.path().join("app"));
    d.code_ok = true;
    let out = d.turn_done(assistant::Done {
        outcome: assistant::Outcome::Build {
            name: String::new(),
            kind: String::new(),
            task: "add a flag".into(),
        },
        steps: Vec::new(),
    });
    assert!(
        out.iter()
            .any(|e| matches!(e, Effect::Run { dir, scaffold: None, .. } if dir == &dir_of(&d))),
        "{out:?}"
    );
}

fn dir_of(c: &Chat) -> PathBuf {
    c.project.clone().unwrap()
}

#[quench_test::test]
fn notes_are_added_listed_and_forgotten_with_a_question_first() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let mut c = chat_in(dir.path());
    assert_eq!(
        texts(&done(c.submit("/remember tests live in tests/")))[1],
        "Noted (project)."
    );
    assert_eq!(
        texts(&done(c.submit("/remember global answer briefly")))[1],
        "Noted (global)."
    );
    assert_eq!(
        texts(&done(c.submit("/remember tests live in tests/")))[1],
        "I have that note already."
    );
    let listing = texts(&done(c.submit("/memory")))[1].clone();
    assert!(
        listing.contains("g1  answer briefly") && listing.contains("p1  tests live in tests/"),
        "{listing}"
    );
    // forgetting asks, and only a yes removes it
    let ask = done(c.submit("/forget p1"));
    assert!(texts(&ask)[1].contains("Delete the project note"));
    done(c.submit("n"));
    assert_eq!(c.places.notes(Scope::Project).len(), 1);
    done(c.submit("/forget p1"));
    assert_eq!(
        texts(&done(c.submit("y")))[1],
        "Forgot: tests live in tests/"
    );
    assert!(c.places.notes(Scope::Project).is_empty());
    assert!(texts(&done(c.submit("/forget p9")))[1].contains("no note p9"));
    assert!(texts(&done(c.submit("/forget x")))[1].starts_with("Usage"));
    // a greeting says that notes were loaded
    assert!(texts(&c.greeting())[0].contains("1 note loaded"));
}

#[quench_test::test]
fn new_and_sessions_start_and_list_conversations() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let mut c = chat_in(dir.path());
    assert!(texts(&done(c.submit("/sessions")))[1].contains("No earlier"));
    c.attach(Session::create(dir.path()).unwrap(), false);
    let first = c.session.as_ref().unwrap().id.clone();
    c.submit("hello there");
    assert!(texts(&done(c.submit("/sessions")))[1].contains("hello there"));
    let said = texts(&done(c.submit("/new")));
    assert!(said[1].starts_with("New conversation"), "{said:?}");
    assert_ne!(c.session.as_ref().unwrap().id, first);
    assert!(c.convo.is_empty(), "the new conversation starts empty");
}

#[quench_test::test]
fn every_listed_command_exists_and_every_command_is_listed() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let mut c = chat_in(dir.path());
    for (name, what) in COMMANDS {
        assert!(!what.is_empty());
        let out = texts(&c.command(name));
        assert!(
            !out.iter().any(|t| t.starts_with("Unknown command")),
            "/{name} is listed but unknown"
        );
        c.pending = None;
    }
    // what /help shows names the same commands
    let help = texts(&c.command("help")).join(" ");
    for (name, _) in COMMANDS.iter().filter(|(n, _)| !["help"].contains(n)) {
        assert!(
            help.contains(&format!("/{name}")),
            "/{name} is missing from /help"
        );
    }
}

#[quench_test::test]
fn a_chat_opened_in_a_cargo_project_is_about_that_project() {
    let dir = quench_core::tmp::TempDir::new().unwrap();
    let plain = chat_in(dir.path());
    assert!(plain.project.is_none());
    std::fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    let mut here = Chat::new(plain.cfg.clone(), dir.path().to_path_buf());
    assert_eq!(here.project.as_deref(), Some(dir.path()));
    // a build the assistant hands over without a name is a change to it, not a new project beside it
    here.code_ok = true;
    let out = here.turn_done(artificer::assistant::Done {
        outcome: artificer::assistant::Outcome::Build {
            name: String::new(),
            kind: String::new(),
            task: "add a flag".into(),
        },
        steps: Vec::new(),
    });
    assert!(
        out.iter()
            .any(|e| matches!(e, Effect::Run { dir: d, scaffold: None, .. } if d == dir.path())),
        "{out:?}"
    );
}
