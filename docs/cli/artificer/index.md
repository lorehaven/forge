---
title: artificer
parent: Command-line tools
nav_order: 11
has_children: true
permalink: /cli/artificer/
---

Artificer takes a prompt to a tested Rust project. A **planner** model splits the task into small steps and writes each step's acceptance tests before any code exists; a smaller **worker** model writes the code as edit blocks; `cargo` decides whether the step passes; a stronger model takes over when the small one keeps failing; and at the end the planner checks the finished product against the task, runs the program for real if it is one, and writes a README. The models are served locally by `llama-server` (llama.cpp). Since 2026-11-27 the shipped setup is **solo**: one 27B model fills both roles (see [Models](models.md)); where these pages say "worker", that is the same model without thinking. You can use it from the command line (`new`, `feature`) or in a conversation (`artificer`), a coding assistant that reads, searches, edits, runs commands in the sandbox, remembers notes and hands larger jobs to the pipeline.

Version: `artificer 0.1.0` (`forge/cli/artificer/Cargo.toml`). Binary and library crate: `artificer`. Since 2026-12-02 it is a member of the forge workspace, built on the quench crates like the other tools (`quench-args`, `quench-serde`, `quench-client`, `quench-cli`, `quench-core`) and on [`forge-tui`](../../libs/forge-tui/index.md) for the terminal look; its tests are in `tests/unit/` and `tests/pipeline.rs` on the `quench-test` harness. The benchmark runs and their saved data were made in a standalone checkout, `/mnt/dev/artificer`, which was removed on 2026-12-02 after its source, tests, `evals/`, `scripts/` and docs were moved here; the pages in this folder describe those runs, and their numbers stand without the raw data.

Status (2026-12-01): a working prototype, run end to end on the [eval set](evaluation.md): 13 main tasks (new libraries and programs, features and a bug fix on existing code) and five further ones. In two sessions the build with the fixes of the [Roadmap](roadmap.md) accepted **79 of 90** runs (62 of 65 on the main tasks, 4.7 minutes a task over all), the build before it 75 of 90 (3.7 minutes): a difference chance could explain. Three defaults and the library probe's rules were changed afterwards; four further sessions, with those and later fixes, accepted 30, 31, 27 and 31 of 36 runs, six single rounds of 18 after later fixes 16, 14, 16, 14, 15 and 15, and then four rounds against the first sandboxed build: 60 of 72 accepted against 61 of 72, the current one a third slower and the only one that writes verdicts (7 of its 12 failures flagged). The final review's check of command-line programs [raised false alarms](roadmap.md#9-the-command-line-check-raises-false-alarms) in them; the two causes found are fixed since (afterwards 1 false complaint in 15 checks on the two command-line tasks). Sections marked *Unverified* were written from the source and not run.

**Before you use it on code you care about:** `done` does not mean correct, and the sandbox is a seat belt, not a vault. Both are on the [Roadmap](roadmap.md), with the other weak parts.

## Install

```bash
sudo pacman -S llama-cpp ggml-hip          # llama-server with the ROCm (HIP) backend
cd forge
cargo build --release -p artificer         # target/release/artificer (or: anvil build)
```

External programs used: `llama-server` (the models), `cargo` and `rustfmt` (the gate and formatting; `cargo clippy` is not used), `bwrap` from bubblewrap, `systemd-run` and `prlimit` from util-linux ([the sandbox](pipeline.md#the-sandbox)), `rocm-smi` (VRAM readings for `models`), `kill` (stopping model servers and timed-out commands), `git` (only for `artificer run`, see [Pipeline](pipeline.md#existing-repositories)). Models are GGUF files, by default under `/mnt/dev/quantized/`; see [Models](models.md).

## Synopsis

```text
artificer [--config FILE] [COMMAND]      # no command: chat here; --version prints `artificer 0.1.0`
artificer [-C DIR] [--continue | --resume [ID]]   # chat: a new conversation, the newest, or a chosen one

artificer ping
artificer plan --repo DIR TASK
artificer new DIR TASK [--kind auto|bin|lib] [--run-dir DIR]
artificer feature DIR TASK [--run-dir DIR]
artificer run --repo DIR TASK [--run-dir DIR]
artificer chat [DIR]
artificer tui new|feature|run ...  |  artificer tui watch LOG   # a progress dashboard
artificer eval [--tasks DIR] [--out DIR] [--label NAME] [--only ID,ID] [--timeout-secs N] [--memory-dir DIR]
artificer judge-eval [--cases FILE] [--rounds N] [--out FILE]
artificer probe DIR --task TEXT [--before DIR] [--run-dir DIR]
artificer mix DIR --task TEXT [--before DIR] [--run-dir DIR]
artificer models list|status|bench|fit GGUF|up [NAME...]|down [NAME...]
artificer memory --project NAME list|add TEXT|forget N
```

`--config` defaults to `artificer.toml` in the working directory (all keys: [Configuration](configuration.md)). All commands are described on [Commands](commands.md).

## What a run leaves behind

| Path | Content |
|---|---|
| the project directory (`DIR`) | The product: `Cargo.toml`, `src/`, `tests/s01_*.rs ...` (the planner's acceptance tests, one file per step), `README.md`. |
| `<run-dir>/runs/<id>/log.jsonl` | Every event of the run: prompts' results, edits, gate output, verdicts. One JSON object per line, `{at, kind, data}`. [Pipeline](pipeline.md#the-log) lists the kinds. |
| `<run-dir>/runs/<id>/REPORT.md` | The run report: result, tests passing, steps with attempts, open gaps, failures. |
| `<run-dir>/memory/*.jsonl` | Lessons and notes, per project and `_global`; see [Memory](memory.md). |
| `<run-dir>/models/` | Pid files and logs of servers started by `artificer models up`. |
| `<run-dir>/target/` | The shared Cargo target directory of every gate run (`[gate] target_dir`). |
| `<run-dir>/eval/<label>/` | One eval run: a project directory per task, the logs, `results.json`. |

`<run-dir>` defaults to `run` in the working directory. `git` is never required except for `artificer run`; `new` and `feature` work in plain directories.

## Output and exit codes

Progress goes to stderr as `[stage] detail` lines (`[start]`, `[plan]`, `[step]`, `[tests]`, `[work]`, `[gate]`, `[judge]`, `[dispute]`, `[replan]`, `[smoke]`, `[probe]`, `[final-review]`, `[readme]`); the result summary goes to stdout. A real run (`artificer new projects/hello "A command-line program that prints Hello, world! and, given a name argument, prints Hello, NAME! instead."`, 1m30s; the paths are shortened):

```text
project kind: bin
[plan] the planner splits the task into steps
[step] 1/2: Add greet function to library
[tests] the planner writes the acceptance tests
[work] attempt 1/4 by worker
[gate] build and tests
[step] 2/2: Wire binary to greet function
[tests] the planner writes the acceptance tests
[work] attempt 1/4 by worker
[gate] build and tests
[work] attempt 2/4 by planner
[gate] build and tests
[work] attempt 3/4 by planner
[gate] build and tests
[final-review] the planner checks the product against the task
[smoke] building and running the program
[readme] writing README.md
done · 22 tests pass · 1m29s
  [ok] Add greet function to library (1 attempt)
  [ok] Wire binary to greet function (3 attempts)
project  projects/hello (README.md written)
report   run/runs/r1794591283/REPORT.md
log      run/runs/r1794591283/log.jsonl
```

| Code | When |
|---|---|
| `0` | The run finished and every step passed. Open gaps and things to check are listed but do not change the code. |
| `1` | A step could not be made to pass after replanning, the run was interrupted, or any error (model server unreachable, bad config, directory not empty). |
| `2` | Argument parse error. |

Ctrl-C during a run reverts the step in progress, writes the report and exits `1`.

## Safety note

`new`, `feature`, `run`, `chat` and `eval` execute `cargo build`, `cargo test` and, for programs, the freshly generated binary, on code a language model wrote a minute earlier. By default that happens in a [sandbox](pipeline.md#the-sandbox): no network, nothing writable but the project and the build directory, your home directory hidden, and memory limits. Where bubblewrap does not work the code runs unconfined and the run says so (`[gate] sandbox`). The sandbox limits accidents; do not run a task you would not run yourself. `feature` edits the directory in place (a failed step is reverted, a finished one is kept) and touches only [files it wrote](pipeline.md#your-files). `models up` and `models down` start and stop processes; `memory forget` deletes a line from a file.

Edit blocks are restricted to the files a step lists and cannot name paths outside the project or under `.git`. In the pipeline the model never gets a shell: the only commands run are the ones in `[gate] commands`, `cargo fmt`, `cargo check --tests`, `cargo build` and the built program. The [chat](chat.md#a-conversation) assistant can run a shell command, in the sandbox, after you allow it (a short list of harmless ones such as `cargo test` and `ls` excepted), and never git.

## Known limits

The weak parts, with the evidence and where each stands, are on the [Roadmap](roadmap.md). In short:

* **`done` is not correct.** It means the build and the run's own tests pass. Of 11 failed eval runs, 7 would say plain `done` under today's rule. `done, check these` marks what is known to weaken a result and catches only some of the rest. Read the code and the report.
* **Wrong tests.** The 3-bit model gets some expected values wrong, and the check on changed expectations is the same model: right on 18 to 20 of 23 hard cases with its second look.
* **The sandbox has limits.** See [what it does not stop](roadmap.md#5-generated-code-and-your-machine). A project whose tests need the network fails under it.
* **Rust only.** The gate commands are configurable, but the prompts, the test writer, the edit-block checks and the scaffold assume Cargo projects.
* **Small projects.** The measured eval tasks are 50 to 400 lines of code. Larger repositories reach the models partly or as an outline; this was not measured.
* **Speed.** On the last measured build a task took 0.7 to 6.5 minutes (mean per task over two rounds). With one server and one slot nothing runs in parallel.
* **`chat` asks, but the rules are simple.** It asks before the first run of generated code and before plans it recognises as risky; a plan the rules do not recognise runs. The rules are keyword and file-path rules (see [Chat](chat.md)).
* **The git path is unverified** (see [Commands](commands.md)); the plain-directory path is the one that was run.

## Pages

| Page | Content |
|---|---|
| [Commands](commands.md) | Every command and flag. |
| [Configuration](configuration.md) | `artificer.toml`. |
| [Pipeline](pipeline.md) | The stages, the edit-block format, escalation, replanning, the log. |
| [Models](models.md) | The model set, VRAM budget, `models` commands, foreman. |
| [Memory](memory.md) | Lessons across runs. |
| [Chat](chat.md) | `artificer chat`: converse with the agent; what it asks before acting. |
| [Terminal UI](tui.md) | `artificer tui`: a progress dashboard for one run. |
| [Evaluation](evaluation.md) | The eval set, scoring, results, how to add a task. |
| [Recipes](recipes.md) | Day-to-day use. |
| [Roadmap](roadmap.md) | The weak parts, the evidence for each, and what comes next. |
