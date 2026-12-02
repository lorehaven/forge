//! Tests of `artificer::chat_ui`.

use artificer::chat::{Line, Role};
use artificer::chat_choice::Picker;
use artificer::session::Session;
use artificer::skin::Skin;
use forge_tui::{Line as Row, Tone};
use std::time::Instant;

mod tests {
    use super::*;
    use artificer::chat_ui::*;

    #[quench_test::test]
    fn wrapping_keeps_words_whole_and_cuts_long_ones() {
        assert_eq!(
            wrap("one two three four", 9),
            vec!["one two", "three", "four"]
        );
        assert_eq!(wrap("a\nb", 20), vec!["a", "b"]);
        let long = wrap("abcdefghijklmnopqrstuvwxyz", 10);
        assert_eq!(long, vec!["abcdefghij", "klmnopqrst", "uvwxyz"]);
        assert_eq!(wrap("", 10), vec![""]);
    }

    use forge_tui::{ColorLevel, Mode, Palette, Theme};

    fn blank() -> Screen {
        Screen {
            lines: Vec::new(),
            input: String::new(),
            cursor: 0,
            scroll: 0,
            status: String::new(),
            busy_since: None,
            picker: None,
            queued: Vec::new(),
            models: vec![("planner".into(), 1, true)],
            session: "20261202-100000".into(),
            resumed: false,
            tokens: 0,
        }
    }

    fn skin() -> Skin {
        Skin::new(
            Theme::new(Mode::Dark, Palette::Green),
            ColorLevel::TrueColor,
        )
    }

    /// The screen as plain text rows, and the frame itself for looking at colours.
    fn render(screen: &Screen, skin: &Skin, width: usize, height: usize) -> (Frame, Vec<String>) {
        let shown = frame(screen, skin, "/tmp/x", width, height);
        let rows = shown.rows.iter().map(Row::plain).collect();
        (shown, rows)
    }

    fn say(role: Role, text: &str) -> Line {
        Line {
            role,
            text: text.into(),
        }
    }

    #[quench_test::test]
    fn long_text_cannot_spill_out_of_the_feed_into_the_status_or_the_input() {
        let mut screen = blank();
        screen.input = "x".repeat(400);
        screen.cursor = 400;
        screen.status = "work: attempt 6/6 by planner ".repeat(12);
        screen.busy_since = Some(Instant::now());
        for i in 0..40 {
            screen.push(say(Role::System, &format!("step {i}: a fairly long progress line that has to be wrapped at the edge of the screen somewhere")));
        }
        let (shown, rows) = render(&screen, &skin(), 60, 14);
        assert_eq!(rows.len(), 14);
        assert_eq!(
            shown.cursor.map(|c| c.1),
            Some(12),
            "the cursor is on the input row"
        );
        assert!(
            rows[0].contains("artificer")
                && rows[0].contains("/tmp/x")
                && rows[0].contains("● planner"),
            "{:?}",
            rows[0]
        );
        // the last three rows are the input card; the status row above them is one line with the key to stop
        assert!(
            rows[11].trim_start().starts_with('╭') && rows[13].trim_start().starts_with('╰'),
            "{rows:?}"
        );
        assert!(
            rows[12].contains('›') && rows[12].contains("xxxx"),
            "{:?}",
            rows[12]
        );
        assert!(
            rows[10].contains("Esc") || rows[10].contains("work: attempt"),
            "{:?}",
            rows[10]
        );
        // the newest line is visible at the bottom of the feed, the oldest scrolled away
        assert!(rows[1..10].iter().any(|r| r.contains("step 39")));
        assert!(!rows.iter().any(|r| r.contains("step 0:")));
        assert!(rows.iter().all(|r| r.chars().count() == 60));
    }

    #[quench_test::test]
    fn editing_positions_are_char_based() {
        let s = "aéb";
        assert_eq!(byte_index(s, 0), 0);
        assert_eq!(byte_index(s, 2), 3);
        assert_eq!(byte_index(s, 3), s.len());
    }

    #[quench_test::test]
    fn the_screen_shows_a_welcome_the_transcript_and_the_input() {
        let mut screen = blank();
        screen.input = "add a flag".into();
        screen.cursor = 10;
        screen.status = "work".into();
        screen.push(say(Role::Agent, "Working in /tmp/x."));
        screen.push(say(Role::You, "build a word counter"));
        screen.push(say(Role::Ask, "Continue? [y/N]"));
        let (_, rows) = render(&screen, &skin(), 70, 20);
        let all = rows.join("\n");
        for needle in [
            "a coding assistant",
            "new conversation 20261202-100000",
            "Working in /tmp/x.",
            "build a word counter",
            "Continue? [y/N]",
            "add a flag",
            "● ready",
            "Enter",
            "commands",
        ] {
            assert!(all.contains(needle), "missing {needle:?} in\n{all}");
        }
        // your message sits on a raised bar of the full width, the agent's does not
        let row = rows
            .iter()
            .position(|r| r.contains("build a word counter"))
            .unwrap();
        assert!(rows[row].contains("▎ build a word counter"));
    }

    #[quench_test::test]
    fn an_open_question_replaces_the_input_and_marked_text_is_styled() {
        let mut screen = blank();
        screen.picker = Some(Picker::confirmation(
            "This runs model-written code. Continue? [y/N]",
        ));
        screen.push(say(Role::Agent, "Before I build **wc** with `cargo test`:"));
        let (shown, rows) = render(&screen, &skin(), 70, 20);
        let all = rows.join("\n");
        assert!(
            all.contains("● Before I build wc with cargo test:"),
            "marks removed: {all}"
        );
        assert!(
            all.contains("Confirm")
                && all.contains("1. Yes")
                && all.contains("❯")
                && all.contains("2. No"),
            "{all}"
        );
        assert!(
            all.contains("y/n") && all.contains("Esc"),
            "the keys of the question: {all}"
        );
        assert!(
            !all.contains("Ask about the code"),
            "no input while a question is open: {all}"
        );
        assert!(shown.cursor.is_none(), "no cursor while a question is open");
        // the bold run is bold, the code run is a chip on the raised surface (0x1b1c1f)
        let painted: Vec<String> = shown
            .rows
            .iter()
            .map(|r| r.render(ColorLevel::TrueColor))
            .collect();
        let row = painted
            .iter()
            .find(|r| r.contains("Before I build"))
            .unwrap();
        assert!(row.contains("\x1b[1;"), "bold: {row:?}");
        assert!(row.contains("48;2;27;28;31"), "code chip: {row:?}");
    }

    #[quench_test::test]
    fn a_run_reads_like_a_document_with_headings_details_and_spacing() {
        let mut screen = blank();
        for l in [
            say(Role::You, "build a uniq"),
            say(Role::Agent, "I'll build a new **program** in ./uniq."),
            say(Role::Heading, "Plan"),
            say(Role::Note, "1. Core logic"),
            say(Role::Note, "2. Binary"),
            say(Role::Heading, "Step 1/2 · Core logic"),
            say(Role::Note, "· read src/lib.rs"),
            say(Role::Note, "attempt 1/4 · worker"),
            say(Role::Good, "Core logic · 2 attempts"),
            say(Role::Bad, "Binary · failed"),
            say(Role::Heading, "Result"),
            say(Role::Warn, "Finished, with 1 open issue"),
        ] {
            screen.push(l);
        }
        let (_, rows) = render(&screen, &skin(), 60, 40);
        let text = rows.join("\n");
        let at = |needle: &str| {
            rows.iter()
                .position(|r| r.contains(needle))
                .unwrap_or_else(|| panic!("{needle} missing in\n{text}"))
        };
        // headings are a badge with a rule, and have a blank row before them
        let plan = at(" Plan ");
        assert!(
            rows[plan].contains("──") && rows[plan - 1].trim().is_empty(),
            "{text}"
        );
        assert!(
            rows[at(" Step 1/2 · Core logic ")]
                .trim_end()
                .ends_with('─')
        );
        // details are indented under their heading, an assistant's step is marked, results carry marks
        assert!(rows[at("1. Core logic")].starts_with("     1."), "{text}");
        assert!(
            rows[at("read src/lib.rs")].contains("▸ read src/lib.rs"),
            "{text}"
        );
        assert!(rows[at("Core logic · 2 attempts")].starts_with("   ✓ "));
        assert!(rows[at("Binary · failed")].starts_with("   ✕ "));
        assert!(rows[at("Finished, with 1 open issue")].starts_with("   ! "));
        // the agent's paragraph is separated from the message above it, with its bold mark removed
        assert!(rows[at("● I'll build a new program") - 1].trim().is_empty());
    }

    #[quench_test::test]
    fn typing_a_slash_lists_the_commands_that_fit_and_tab_completes_the_first() {
        assert_eq!(suggestions("hello"), Vec::new());
        assert_eq!(
            suggestions("/forget p1"),
            Vec::new(),
            "once there are arguments the list is gone"
        );
        assert!(suggestions("/").len() >= 10, "every command");
        let names: Vec<&str> = suggestions("/me").iter().map(|c| c.0).collect();
        assert_eq!(names, ["memory"]);
        let names: Vec<&str> = suggestions("/s").iter().map(|c| c.0).collect();
        assert_eq!(names, ["sessions", "status", "stop"]);
        let mut screen = blank();
        screen.input = "/s".into();
        screen.cursor = 2;
        let (_, rows) = render(&screen, &skin(), 70, 20);
        let all = rows.join("\n");
        assert!(
            all.contains("❯ /sessions") && all.contains("/status") && all.contains("/stop"),
            "{all}"
        );
        assert!(
            all.contains("earlier conversations in this directory"),
            "{all}"
        );
    }

    #[quench_test::test]
    fn the_status_line_counts_the_tokens_of_an_answer_that_is_arriving() {
        let mut screen = blank();
        screen.busy_since = Some(Instant::now());
        screen.status = "thinking".into();
        let (_, rows) = render(&screen, &skin(), 100, 20);
        assert!(
            !rows.iter().any(|r| r.contains("tokens")),
            "nothing has arrived yet"
        );
        screen.tokens = 412;
        let (_, rows) = render(&screen, &skin(), 100, 20);
        assert!(
            rows.iter()
                .any(|r| r.contains("thinking") && r.contains("412 tokens")),
            "{rows:?}"
        );
    }

    #[quench_test::test]
    fn the_header_reports_each_model_server_and_scrolling_says_how_far() {
        let mut screen = blank();
        screen.models = vec![("planner".into(), 1, true), ("worker".into(), 2, false)];
        for i in 0..50 {
            screen.push(say(Role::System, &format!("line {i}")));
        }
        screen.scroll = 12;
        let (shown, rows) = render(&screen, &skin(), 80, 20);
        assert!(
            rows[0].contains("● planner") && rows[0].contains("● worker"),
            "{:?}",
            rows[0]
        );
        assert!(
            rows.iter().any(|r| r.contains("↓ 12 rows below")),
            "{rows:?}"
        );
        // the two badges are told apart by colour: the one that is up is green, the other red
        let skin = skin();
        let painted = shown.rows[0].render(ColorLevel::TrueColor);
        assert!(
            painted.contains(
                &skin
                    .badge(Tone::Success, "planner")
                    .render(ColorLevel::TrueColor)
            )
        );
        assert!(
            painted.contains(
                &skin
                    .badge(Tone::Error, "worker")
                    .render(ColorLevel::TrueColor)
            )
        );
    }

    #[quench_test::test]
    fn without_colour_the_screen_is_plain_but_whole_and_a_tiny_terminal_does_not_panic() {
        let mut screen = blank();
        screen.push(say(Role::Agent, "hello **there**"));
        screen.picker = Some(Picker::confirmation("Go? [y/N]"));
        let (shown, rows) = render(&screen, &skin(), 70, 20);
        assert!(rows.join("\n").contains("hello there"));
        assert!(
            shown
                .rows
                .iter()
                .all(|r| !r.render(ColorLevel::None).contains('\x1b')),
            "NO_COLOR writes no colour at all"
        );
        for (w, h) in [(20, 8), (10, 6), (3, 3), (1, 1)] {
            render(&screen, &skin(), w, h);
            render(&blank(), &skin(), w, h);
        }
        // 256 colours: the page is painted with palette indexes, not true colour
        let (shown, _) = render(
            &blank(),
            &Skin::new(
                Theme::new(Mode::Light, Palette::Purple),
                ColorLevel::Ansi256,
            ),
            70,
            20,
        );
        let painted = shown.rows[3].render(ColorLevel::Ansi256);
        assert!(
            painted.contains("48;5;") && !painted.contains("48;2;"),
            "{painted:?}"
        );
    }

    /// For the eye: `cargo test a_frame_for_the_eye -- --ignored --nocapture` prints a typical screen as text.
    #[quench_test::test]
    #[ignore]
    fn a_frame_for_the_eye() {
        let mut screen = blank();
        screen.models = vec![("planner".into(), 1, true)];
        screen.input = "/me".into();
        screen.cursor = 3;
        for l in [
            say(
                Role::Agent,
                "Working in /tmp/x. Ask me about the code here, tell me what to change or run, or describe a program to build.",
            ),
            say(
                Role::System,
                "I read and change files in this directory without asking. I never use git. /help lists commands.",
            ),
            say(Role::You, "why does the parser reject `1 +`?"),
            say(Role::Note, "· search \"fn parse\""),
            say(Role::Note, "· read src/parser.rs"),
            say(
                Role::Agent,
                "It returns an **Err** because the right operand is missing; see `parse_expr` at line 42.",
            ),
            say(Role::Heading, "Step 1/2 · Core logic"),
            say(Role::Note, "attempt 1/4 · worker"),
            say(Role::Good, "Core logic · 2 attempts"),
            say(Role::Warn, "Finished, with 1 open issue"),
        ] {
            screen.push(l);
        }
        let (_, rows) = render(&screen, &skin(), 90, 26);
        println!("{}", rows.join("\n"));
        screen.input.clear();
        screen.picker = Some(Picker::confirmation(
            "Run `cargo test` in /tmp/x? It runs in the sandbox: it can write only in this directory and has no network.",
        ));
        let (_, rows) = render(&screen, &skin(), 90, 24);
        println!("{}", rows.join("\n"));
    }
}

mod session_tests {
    use super::*;
    use artificer::chat_ui::*;

    #[quench_test::test]
    fn a_conversation_begins_new_or_where_it_was_left() {
        let dir = quench_core::tmp::TempDir::new().unwrap();
        let root = dir.path();
        // nothing to continue or resume: a new conversation, with a note about it
        for start in [
            Start::Continue,
            Start::Resume(None),
            Start::Resume(Some("nope".into())),
        ] {
            let (s, resumed, notice) = choose_session(root, &start).unwrap();
            assert!(!resumed && notice.is_some(), "{start:?}");
            assert!(s.items().is_empty());
        }
        let old = Session::create(root).unwrap();
        old.append("user", "earlier");
        let (s, resumed, notice) = choose_session(root, &Start::Continue).unwrap();
        assert!(
            resumed && notice.is_none() && s.id == old.id,
            "the newest with something in it"
        );
        let (s, resumed, _) = choose_session(root, &Start::Resume(Some(old.id.clone()))).unwrap();
        assert!(resumed && s.id == old.id);
        let (s, resumed, _) = choose_session(root, &Start::New).unwrap();
        assert!(!resumed && s.id != old.id);
    }
}

mod answers {
    use artificer::chat::{Effect, Line, Role};
    use artificer::chat_ui::without_echo;

    #[quench_test::test]
    fn the_echo_of_a_yes_or_no_is_left_out_and_the_rest_stays() {
        let say = |role, text: &str| {
            Effect::Say(Line {
                role,
                text: text.into(),
            })
        };
        let kept = without_echo(vec![
            say(Role::You, "y"),
            say(Role::Agent, "Starting."),
            Effect::Quit,
        ]);
        assert_eq!(kept.len(), 2);
        assert!(matches!(&kept[0], Effect::Say(l) if l.text == "Starting."));
    }
}
