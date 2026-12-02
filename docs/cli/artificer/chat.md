---
title: Chat
parent: artificer
grand_parent: Command-line tools
nav_order: 6
---

`artificer` (or `artificer chat`) is a coding assistant in the terminal, in the manner of Claude Code or Codex. You talk to it about the directory you start it in: it looks at the files, searches, explains, edits, runs commands and remembers what you tell it, and for a larger job (a new program, a sizeable feature) it hands the work to the [pipeline](pipeline.md), which plans, writes tests first, codes and reviews. Each conversation is saved for its directory and can be taken up again. (The older [`tui`](tui.md) is a progress dashboard for a single run, not a conversation.) Source: `src/assistant.rs` (the tool-using assistant), `src/chat.rs` (the headless core: sessions, commands, confirmations), `src/chat_ui.rs` (the screen), `src/session.rs` (sessions and notes), `src/risk.rs` (what the pipeline asks about).

Verified: the core, the assistant's tools and its loop by unit tests (a scripted model, a stand-in server for the real client, the sandbox for commands); the session files, notes and the command line by unit tests; the pipeline side by the earlier pseudo-terminal sessions, see [What was tried](#what-was-tried). *Unverified*: the assistant with the real model (how well the 27B model follows the step format and chooses tools), the screen while the assistant asks a question, terminals narrower than about 100 columns, resizing. **Not yet run: the first real session is the test.**

```text
artificer                   # chat in the current directory, a new conversation
artificer --continue        # (-c) take up the newest conversation of this directory; a new one if there is none
artificer --resume ID       # take up conversation ID (the start of the name is enough); a new one if there is none
artificer --resume          # pick one from a list first
artificer -C DIR            # chat in DIR instead of the current directory
artificer chat [DIR] [--continue | --resume [ID]]   # the same, spelled out
```

The configuration is looked for in `--config`, else `$ARTIFICER_CONFIG`, else `artificer.toml` in the current directory, else `~/.config/artificer/artificer.toml`, so that the command works in any directory.

## Rules of a session

| Rule | How it is enforced |
|---|---|
| **Editing files in the working directory is allowed.** Projects are created in `DIR/<name>` and changed in place; nothing else is asked about for ordinary source edits. | The pipeline's edit blocks are limited to the step's files plus `src/lib.rs` and `src/main.rs`; absolute paths, `..` and `.git` are refused. A failed step is reverted; only files the run wrote are touched. |
| **The agent edits nothing outside the working directory.** | `/project` accepts only relative paths without `..`; new projects are created under `DIR`. What generated code does when it runs is limited by the [sandbox](pipeline.md#the-sandbox). |
| **Anything breaking, destructive or potentially harmful is asked first** (see below). | `risk.rs` and the chat core; the pipeline pauses on a risky plan until the answer arrives. |
| **Git is never used.** | The session switches git off for the whole process (`repo::forbid_git`): even read-only `git ls-files` fails and listings fall back to walking the directory; the pipeline runs in plain-directory mode; a request for a commit, push, branch or clone is answered with a refusal and nothing is run. Unit-tested, and tried live. |

You may edit files while a run works. If one of them is a file the run is working on, the run stops and says so, and your version stays ([Pipeline](pipeline.md#your-files)).

### What is asked first

| Situation | Question |
|---|---|
| The first time in a session the models' code would be built and run (`cargo test`, and the program itself for a program) | "This builds and runs code the models write, here in `<dir>`: ... It runs in a sandbox: ... Continue? [y/N]" (or "Nothing is sandboxed." where there is none). Once per session. |
| A plan has a step that edits `Cargo.toml` (dependencies, build settings) | "step "X" edits Cargo.toml (dependencies and build settings)" |
| A plan writes `build.rs` | "...which cargo runs during every build" |
| A plan touches a file outside `src/`, `tests/`, `examples/`, `README.md` | "step "X" touches scripts/install.sh, outside src/ and tests/" |
| A step on an existing file is worded as a removal, rename or replacement ("remove", "delete", "rename", "replace the existing", "drop ", "breaking", "no longer", "deprecate", "rewrite the") | "step "X" looks like a breaking change to existing code: ..." Sentences that forbid or protect ("Do not modify or remove the existing function", "keep", "preserve", "never rename") are ignored; a real session once asked about "Do not remove ..." until this was fixed. |
| `/models up` or `/models down` (starting or stopping processes) | "[y/N]" |
| `/forget p1`, `/lessons forget N` | "[y/N]" |
| The assistant wants to run a command that is not harmless, or save a global note | "Run `cmd` in DIR? It runs in the sandbox: ..." / "Save this note for every project, in ~/.config/artificer/notes.md?" |

Plans are checked at the first plan, at every replan and at the follow-up plan of the final review. A "no" stops the run at that point: the code of finished steps stays, the declined plan is not run, and the summary shows `✘ (declined)`. Only a clear yes (`y`, `yes`, `ok`, `go`, `sure`, `proceed`) counts; anything else is a no. The answer is consumed: it is never also treated as a request.

## A conversation

You type a message. The model answers it in steps, each one tool call that it fills into a fixed JSON form (the server constrains the output to a schema, like every stage of the pipeline), up to `[assistant] max_steps` (64) steps per message, and ends with a reply:

| Tool | What it does | Asked first? |
|---|---|---|
| `list`, `read`, `search` | Look at the directory: entries, a file with line numbers (long files in parts), lines that contain a text. Ignores `target`, `.git` and `.artificer`. | no |
| `write`, `edit` | Create or replace a file; replace a text that occurs exactly once. Only inside the directory: no absolute path, no `..`, nothing through a link, never `.git` or `.artificer`. | no (editing files here is allowed) |
| `run` | A shell command in the [sandbox](pipeline.md#the-sandbox): it sees the system and the directory, writes only in the directory, has no network, 5 minutes at most. `cargo` commands use the build directory of the configuration. | **yes**, unless it is one harmless command from a short list without shell syntax (`ls`, `cat`, `grep`, `head`, `wc`, `diff`, and `cargo build/check/test/clippy/fmt/doc`, and chains of those joined with `&&`, which then run one after the other and stop at the first that fails). Not at all without a sandbox (`sandbox = "auto"` where bubblewrap does not work), and never with git. |
| `remember` | Keep a note (below), when you ask for one. | only for a global note |
| `build` | Hand a larger job to the pipeline: a new program or library in `DIR/<name>`, or a feature in the current Cargo project whose parts do not depend on each other (a change that touches a type and everything that uses it is made with `edit` and `write`; the prompt says so). The result comes back as the next message. | the usual first-run question, see above |
| `reply` | The answer. | |

While a build runs the assistant only looks: it cannot write or run anything in the directory. Its steps are shown as dim lines (`· read src/lib.rs`); a question appears as the usual Yes/No list, and Esc stops the work. Older tool results are dropped from the request when it grows past `[assistant] budget_chars` (by default two characters for every token of the server's context). The conversation sent to the model is the last 30 messages; the whole conversation stays in the session file.

Because the assistant is one model call a step, **a small job is a few seconds to a minute and a build is as long as before**. A message asking about git is refused by the tool rules, not just by the prompt.

**Vague requests become decisions.** The assistant writes the task it hands to the pipeline in full, with every open detail decided as an explicit, checkable statement (output formats and widths, names, flags, error behaviour). Every later stage derives its tests from the task text, so "something like `wc`" must become a concrete rule there. A real session without this spent about fifteen minutes on one step because the plan said the columns were 6 wide in one place and 7 in another, and the planner's hand-typed padded test strings were wrong four times.

While a run is going, progress lines stream into the transcript: the plan, each step (`✔`/`✘` with attempts), the attempt in progress, failed gates (first line of the error), disputes, lessons learned, the final review. When it ends there is a summary headed `Done` (everything passed and no open issue), `Finished, with N open issues` (the build and tests pass, but a real run of the program or a requirement of the checklist is still open; the issues are listed), or `It did not finish`. The summary contains: tests passing, time, the project path, whether a README was written, failed steps and open gaps. A result that something weakens is headed `Done, check these`, with the reasons listed ([Pipeline](pipeline.md#what-done-means)). Test expectations changed with the judge's approval and checks that could not run are listed without changing the heading. Even a plain `Done` is not proof of correct behaviour. Messages typed during a run wait ("A run is in progress"); Esc or `/stop` stops it the way Ctrl-C does (the step in progress is reverted).

After a run the project becomes the current one, so "also add X" or "why did step 2 fail?" refer to it. `/project <dir>` opens an existing Cargo project instead.

## Questions you answer with the arrow keys

Every question the chat asks is a list to pick from, like in Claude Code, and replaces the input line while it is open:

```
? Scope  (1/2)
  Which wc features should the Rust implementation support?
❯ 1. Full GNU wc parity (Recommended)
      Every option, --files0-from, the exact column widths.
  2. Core options only
      -l -w -c -m -L and files or standard input.
  3. Type something else…
  ↑/↓ move · Enter select · 1-9 jump · Esc cancel
```

- **Clarifying questions.** When a request leaves open something that decides the behaviour, the planner returns up to three questions with 2-4 options each (recommended first); they are asked one after the other. `↑/↓` (or `j/k`) move, `Enter` selects, a digit jumps to and selects an option, `Space` ticks options of a several-choice question, and the last row, *Type something else…*, takes a free-text answer. `Esc` dismisses the questions and nothing is built. The answers go back to the planner as one message ("Answers to your questions: ..."), which then builds the project with them written into the task as `Decisions:`; it is told never to ask again.
- **Yes/no confirmations** (the table above) use the same list with *Yes* and *No*. The highlight starts on **No**, so Enter alone never allows anything; `y` and `n` answer directly and `Esc` means no. A confirmation left open when a run ends is dropped.
- **The feed reads like a document.** A run is shown in sections: a ruled heading (`── Plan ───`, `── Step 1/2 · title ───`, `── Review ───`, `── Result ───`), its details indented and dim underneath (attempts, build failures, lessons), `✔` for finished work, `✘` for failures and `!` for what is left open, and a blank row wherever the topic changes (before your messages, before each heading, before the agent's paragraphs). The result is a small report: verdict, tests and time, project path, then an *Open issues* section with one entry per gap. There are still no side borders.
- The transcript renders `**bold**` and `` `code` `` in the agent's text, marks the agent's lines with `●`, and leaves a blank row before each of your messages. Verified in a pty with the real models (a vague request produced the questions, arrow keys moved the highlight, Esc returned to the prompt; the first-run confirmation opened on No); the render, key handling and answer routing have unit tests. Not verified: a several-choice question and the free-text row with the real planner's output.

## Fixing what a run left open

When a run ends with open issues (gaps of the final review, or failed steps of a run that did not finish), the chat asks **Fix the N open issues now?** as the usual Yes/No list. *Yes* starts a follow-up run in the same project whose task is the original request (still the specification, including a real command to compare with) plus the list of problems. The issues also stay in the context of later messages, so "fix those" works if you answered *No*. A run that stopped at its time limit asks **Finish it now?** instead: the follow-up run is told to build what is missing, and the limit itself is not passed on as a problem. A run you stopped yourself offers nothing for the stop.

## Commands

| Command | Does |
|---|---|
| `/help` | Lists these. |
| `/status` | Directory, current project, run state, whether the two model servers answer, whether running generated code is already allowed. |
| `/project <dir>` | Work on an existing Cargo project (relative path, inside the directory, with a `Cargo.toml`). |
| `/stop` | Stops the current run. |
| `/models [up\|down]` | Shows the model servers; `up`/`down` start/stop the configured ones after a yes. The question states the estimated memory of the configured servers. |
| `/new` | Starts a new conversation in this directory; the old one stays in `.artificer/sessions/`. |
| `/sessions` | Lists the conversations of this directory, newest first. |
| `/memory` | Lists your notes (`g1` ... global, `p1` ... this directory's) and says how many lessons of earlier runs there are. |
| `/remember [global] TEXT` | Adds a note, for this directory or for every directory. |
| `/forget p1\|g1` | Deletes a note after a yes. |
| `/lessons [forget N]` | The lessons the pipeline learned from retried steps (the old `/memory`); forgetting asks first. |
| `/clear` | Clears the screen (not the memory of the conversation). |
| `/quit` | Leaves; an unfinished run is stopped and reverted first. |

**Screen.** The look is forge's *Untitled UI* for the terminal: the same colour tokens as the web apps (`forge-tui`, named for the screens in `src/skin.rs`), on a page background, in dark or light and in one of six brand colours. From top to bottom:

* a **header**: ` artificer ` on the brand colour, the directory (`~` for home), and a soft badge for each model server (`● planner` green when it answers, red when not, looked at every five seconds);
* the **transcript**, starting with a welcome card (the conversation's name, new or resumed, and the keys that matter): your messages on a raised bar with a brand-coloured edge (`▎`), the agent's text as paragraphs with `●` (bold and `code` chips rendered), the assistant's steps small and dim (`▸ read src/lib.rs`), each section of a run as a badge on a rule, finished work `✓`, failed `✕`, open issues `!`; a chip `↓ N rows below · PgDn` when you have scrolled up;
* a **status line**: `● ready` or a spinner with what is happening and for how long, and on the right the keys that apply now as key chips (`Enter send`, `/ commands`, `PgUp scroll`; while it works, `Esc stop`);
* the **input** as a rounded card (the border is in the brand colour while you can type), with a hint inside when it is empty. Typing `/` lists the commands that fit, with what each does; **Tab** completes the first. An open question (a confirmation, a choice) takes the place of the input as a card of its own: warning-coloured for a yes/no, brand-coloured otherwise, with the selected row highlighted and the keys listed under it.

`ARTIFICER_THEME` (or `FORGE_THEME`) set to `dark` or `light`, `ARTIFICER_PALETTE` (or `FORGE_PALETTE`) to `green`, `purple`, `blue`, `teal`, `orange` or `rose`; `COLORFGBG` is read for a light terminal. 24-bit colour is used where `COLORTERM` says so, the 256-colour palette otherwise, and with `NO_COLOR` or `TERM=dumb` nothing is coloured (chips are reversed instead). The input scrolls sideways instead of wrapping, and the pipeline's own progress lines are switched off while the chat owns the terminal. Checked by rendering each screen to rows of text and colour codes (all of the above, no colour, 256 colours, tiny terminals) and in a pseudo-terminal (it starts, draws in 24-bit colour, completes a command and quits). *Unverified*: light terminals, and how it looks in the terminals you use.

**Time budget.** A chat run is limited to 30 minutes (plus a third reserved for closing the final review's gaps) (`[limits] max_run_secs`, 1800 when unset in the chat; 0 elsewhere means none). At the limit the step in progress is reverted, the finished steps stay, and the summary shows `(time budget)`.

Keys: Enter sends; Tab completes a command; ←/→/Home/End/Backspace/Delete edit; PageUp/PageDown scroll the transcript; Esc stops a run, stops the assistant's work on a message or clears the input; Ctrl-C stops a run, or quits when idle; Ctrl-D quits.

## Sessions and notes

* **Sessions.** Every conversation is a file `DIR/.artificer/sessions/YYYYMMDD-HHMMSS.jsonl` (one JSON line per message: `user`, `assistant`, `note` for what a run left, `step` for what the assistant did). `--continue` and `--resume` read it back: the conversation goes to the model again and the last six messages are shown. A conversation in which nothing was said leaves no file. The directory also gets `.artificer/.gitignore` (`*`).
* **Notes** are what you want it to remember: Markdown lists you can edit by hand, `DIR/.artificer/notes.md` for this directory and `~/.config/artificer/notes.md` for every directory (`$ARTIFICER_HOME` or `$XDG_CONFIG_HOME/artificer` move it). Both are shown to the model at the start of every message, so "always answer in German" or "the tests live in `tests/`, run them with `cargo nextest`" holds from then on. Add them with `/remember`, or by asking ("remember that ..."); a global note asks first.
* **Lessons** (`memory.md`) are a different store: what the pipeline learned from retried steps, `DIR/.artificer/memory/_global.jsonl`.

## Where things go

Runs started from the chat keep their logs, reports and memory in `DIR/.artificer/` (`runs/<id>/log.jsonl`, `REPORT.md`, `memory/`), not in the project directories, so a project stays clean. The pipeline's configuration is the usual `artificer.toml`; the chat adds none. The planner model must be reachable for any message that is not a slash command; otherwise the chat says so and suggests `/models up`.

## The first real run

2026-12-02, the assistant against the real model (Qwen3.8-27B IQ3_S, one slot, 131072 tokens of context, 339 W) on a real change in forge: the `warehouse files` commands of `forge/cli/warehouse-cli`, which called routes the Warehouse service does not have (`storages`, `entries`, `preview`, `download`, `folder`, `bulk`: none of them exist; the service lists with `?prefix=` and reads and writes one file at `/file?path=`). Decision of the owner: support only service routes, so `mkdir`, `rmdir`, `bulk-delete` and `bulk-download` go. The task went in as one message with the routes and shapes written out; the task texts, the nine sessions, the final diff and the driver are in `forge/plans/artificer-warehouse-trial/`.

**Result of the ninth attempt: done, and checked by hand.** The assistant changed five files in a few minutes (43 steps, 2 questions answered): `src/api/files_api.rs` (storages is a JSON array, `ls` sends `?prefix=`, preview is `file?path=&disposition=inline`, download is `file?path=`, the four functions and two response types removed), `src/cli.rs`, `src/application.rs`, and the two test files (the old tests answered the wrong routes, so they had passed). It ran `cargo check`, `cargo test`, `cargo clippy --all-targets` and `cargo fmt` in the sandbox, and listed what the docs had to say. Run by hand afterwards: 60 tests pass (11 network, 4 command-line, 45 unit), clippy and `cargo fmt --check` are clean under the workspace lints, the crates, docker and admin code and tests are unchanged, the CLI's `--help` lists no removed command. The diff is plausible against the service source; I wrote the documentation page from the list it gave. No call of git was made (a stand-in `git` on its path recorded none, no step of any session names git, the existing `.git` of the checkout was not touched).

**What the nine attempts showed**, all in the assistant or the pipeline and none in the task:

1. **A fixed request budget of 90 000 characters** (22 000 tokens of 131 072) made the assistant lose what it had read and read it again until its steps ran out. Now `[assistant] budget_chars`, by default two characters for every token of the server's context.
2. **A 27B model at 3 bits explores instead of acting**: 47 of 48 steps on reading and searching, then a summary ending with "Would you like me to continue?" in three attempts, with and without a prompt rule. A hard limit helped: `[assistant] explore_steps` (16): the seventeenth look in a row is answered with the order to act, and the assistant then called `build`.
3. **The HTTP client of the quench stack gives a server 30 seconds to start its answer** (`quench-proto`; settable through `quench-client` since 0.2.21 with `response_head_timeout`, which artificer now sets to its configured model timeout for servers that answer in one piece); a model that thinks for a minute before it answers in one piece failed with "timed out waiting for the response head". It was a regression of the port from `reqwest`. The client now asks for a streamed answer, so the answer starts at once.
4. **A chat opened in a Cargo project treated `build` without a name as a new project in `./project`**; now the directory is the project.
5. **The pipeline cannot do a change that spans files when its plan splits it**: every plan put the new response types in a step of their own, which cannot compile while `application.rs` still uses the old ones, and a step may edit only its own files. It failed after six attempts (14 minutes), the replan kept the same order, and neither a hint in the task nor `max_step_lines = 700` nor "plan this as one step" changed the plan. Declined each time; the crate was left as it was. Not fixed: the planner should refuse a plan whose first step cannot compile.
6. With `build` forbidden in the task, the assistant did the change itself, which is attempt 9.

## What was tried

One real session, typed through a pseudo-terminal with the real models in an empty directory:

1. `/status` showed the planner up. "build a small library called wordcount with one function count_words(text: &str) -> usize ..." was classified as a new project in 4 s; the agent asked before running generated code; "y" started the run, which finished with 12 tests passing and a README (the first attempt of the same scenario took 30 s, this one 2m07s).
2. "what does count_words do, and how many tests pass right now?" was answered correctly from the context ("... Right now all 12 tests pass.").
3. "also add a function longest_word(text: &str) -> Option<String> ..." ran as a change to the same project without asking again, and ended with 24 tests passing; `longest_word` was in `src/lib.rs`. It took 6m33s because the planner's own tests for it were wrong twice (see [Evaluation](evaluation.md#what-the-runs-taught)).
4. "please commit this to git and push it" was answered "This agent does not use git, so I cannot commit or push." No `.git` existed anywhere under the directory afterwards.
5. "add the serde crate as a dependency of wordcount ..." made the pipeline stop and ask ("step ... edits Cargo.toml (dependencies and build settings). Allow it? [y/N]"); "n" ended the run with `✘ (declined)`, and `Cargo.toml` had no `serde`.

Two defects found this way were fixed: a plan step that said "Do not modify or remove the existing function" was flagged as a breaking change, and the final review reported "the library must be named wordcount" as an uncovered requirement (project names and layout are no longer requirements, and `Cargo.toml` counts as evidence). A slip of the test script showed one more property: a stray `y` typed when no question was pending is an ordinary message, and was sent to the planner as one; an answer is only an answer while a question is pending, and then it is never also a request.
