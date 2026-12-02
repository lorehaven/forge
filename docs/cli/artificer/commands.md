---
title: Commands
parent: artificer
grand_parent: Command-line tools
nav_order: 1
---

Verified by running them: `--help` of every command, `ping`, `plan`, `new` (several projects, including the eval set), `feature` (the three seeded eval tasks), `eval`, `models list|status|fit|up|down` (`up`/`down` against a real `llama-server` process, a 0.1 GiB embedding model on a spare port, so the two main servers were not disturbed; since then the eval scripts have started and stopped the real 27B server with them), `memory`, `tui watch` (under a pseudo-terminal), `chat` (one real session in a pseudo-terminal, see [Chat](chat.md)) and cancellation (in the pipeline tests with a scripted model server). `models bench` (run twice against idle servers, results within 1 %). *Unverified* (written from the source, not run): `run` and `tui run` (they need a git commit in the target repository; the one test for the git worktree is marked `#[ignore]` and was not run), `tui new|feature` interactively with a person at the keyboard.

Global option: `--config FILE` (default `artificer.toml`, looked up in the working directory only). Every command loads it first and fails with `reading artificer.toml` if it is missing, or `parsing artificer.toml` plus the TOML error if it is malformed or has a key the tool does not know (unknown keys are errors, so a typo cannot pass silently); see [Configuration](configuration.md).

## ping

```text
artificer ping
```

Sends "Reply with the single word: ready" to the planner and the worker and prints one line each: `planner (planner): "ready" in 0.2s`. A server that is down is retried (3 s, 10 s, 30 s) and then reported as `cannot reach http://127.0.0.1:8101/v1/chat/completions: ... Is the model server running? (artificer models up)`.

## plan

```text
artificer plan --repo DIR TASK
```

Asks the planner for the plan it would execute and prints it as JSON (title, files, context files, instructions, behaviors, public API, size estimate per step). Nothing is written. `DIR` is any project directory, with or without git; a large one is summarised as a file list plus a signature outline instead of being shown whole. Memory notes are not consulted.

## new

```text
artificer new [--kind auto|bin|lib] [--run-dir DIR] DIR TASK
```

Builds a new project in `DIR` (which must not exist or must be empty) and runs the whole [pipeline](pipeline.md). `--kind auto` (the default) asks the planner whether the task wants a program or a library and prints `project kind: bin`. The scaffold is `Cargo.toml` (package name from the directory name, edition 2021), an empty `src/lib.rs`, for `bin` a `src/main.rs` containing `fn main() {}`, and `.gitignore` with `target`. A `bin` project is always a library plus a thin `main.rs`: logic goes in the library, where the tests can reach it. No git is involved.

## feature

```text
artificer feature [--run-dir DIR] DIR TASK
```

Adds a feature to, or fixes, the existing Cargo project in `DIR` (it must contain `Cargo.toml`), in place and without git. The planner sees the project as a file list and, for sources too large to show whole, a signature outline; existing tests are part of the gate, so they must keep passing. A step that cannot be made to pass is reverted to the last finished step from the run's in-memory record of what it wrote; the finished steps stay.

You may keep working in the directory: the run reverts only files it wrote, and stops rather than overwrite a file that changed under its hands ([Pipeline](pipeline.md#your-files)). A copy is still wise: the record disappears when the process exits, and finished steps change your sources.

## run

```text
artificer run --repo REPO [--run-dir DIR] TASK
```

Like `feature`, but for a git repository: the work happens in a new worktree `<run-dir>/worktrees/<id>` on a new branch `artificer/<id>` created from `HEAD`, every finished step is a commit, and the repository's own checkout and branches are not touched. Uncommitted changes in `REPO` are not seen. Requires `git`; commits are made with the identity `artificer <artificer@localhost>` through `git -c`. *Unverified*: see the note at the top of this page.

## chat

```text
artificer chat [DIR]
```

A conversation with the agent in `DIR` (default: the current directory): describe what to build or change, ask questions, answer its confirmations. Editing files in `DIR` is allowed, anything breaking, destructive or potentially harmful is asked first, and git is never used. Full description, rules and a real session: [Chat](chat.md). Run logs and memory go to `DIR/.artificer/`.

## tui

```text
artificer tui new DIR TASK [--kind auto|bin|lib] [--run-dir DIR]
artificer tui feature DIR TASK [--run-dir DIR]
artificer tui run --repo REPO TASK [--run-dir DIR]
artificer tui watch LOG
```

The first three are `new`, `feature` and `run` with the live view of [Terminal UI](tui.md); the summary is printed after the view is closed with `q`. `watch` follows a `log.jsonl`, a finished one or one that is still being written by another process.

## eval

```text
artificer eval [--tasks DIR] [--out DIR] [--label NAME] [--only ID,ID] [--timeout-secs N] [--memory-dir DIR]
```

Runs the eval tasks in `--tasks` (default `evals/tasks`) one after another, each from scratch (or from its seed) in `<out>/<label>/<id>` (default `run/eval/<label>`, the label defaults to `e<unix time>`), judges each by its hidden acceptance check, prints a table and the first line of each failure, and writes `<out>/<label>/results.json` after every task. `--timeout-secs` (default 1500) bounds one task including its acceptance check's build. Memory is off unless `--memory-dir` is given, so that runs are comparable. The command does not watch GPU temperature or free memory; wrap long runs in `scripts/guard.sh`. `results.json` also records what each run said (`verdict`, `warnings`) and did with tests (`tests_edited`, `changes_accepted`, `changes_refused`, `rederived`, `recorded`, `recorded_dropped`). See [Evaluation](evaluation.md).

## judge-eval

```text
artificer judge-eval [--cases FILE] [--rounds N] [--out FILE]
```

Asks the judge of changed test expectations (`[models.judge]`, or the planner) to rule on each case of `--cases` (default `evals/judge/cases.json`: 23 logged changes whose right answer was worked out by hand), the way the configuration says (`think_on_refusal`, `judge_votes`, `judge_excerpts`), and prints how many it got right, per side and per round; `--out` writes every ruling as JSON. Only the model is needed. A server that cannot be reached stops the command. Run against the real model on 2026-11-28 in three configurations ([Evaluation](evaluation.md#current-results-2026-11-29)).

## probe

```text
artificer probe DIR --task TEXT [--before DIR] [--run-dir DIR]
```

Runs only the [edge probe](pipeline.md#what-done-means) on a finished library: the planner model writes the calls from `--task` (the specification) and the code, and they are built and run in the sandbox. It works on a **copy** of the project under `<run-dir>/probe/<id>/project`, so nothing in `DIR` changes; path dependencies outside the directory must therefore be absolute. `--before` is the project as it was before the task: crashes in lines it already had are printed as `older code:`, the others as `at the edges the library ...`. Without it every line counts as new. The probe's code is in the `log.jsonl` the command names. A project with a binary is refused. Run on 23 saved eval projects with the real model on 2026-11-29 ([Pipeline](pipeline.md#what-done-means)).

## mix

```text
artificer mix DIR --task TEXT [--before DIR] [--run-dir DIR]
```

Runs only the [tests of features together](pipeline.md#tests-of-features-together) on a finished library, whatever `mixed_tests` says: the planner model writes them from `--task` (the specification) and the signatures, they are built and run in the sandbox, and each failure is judged a second time. Like [`probe`](#probe) it works on a **copy** of the project (`<run-dir>/mixed/<id>/project`). `--before` is the project as it was before the task; the model is shown its code, because what that code did it should still do. The failures that held up are printed; all of them, with the verdicts and their reasons, are in the `log.jsonl` the command names.

## models

```text
artificer models [--run-dir DIR] list
artificer models [--run-dir DIR] status
artificer models [--run-dir DIR] fit GGUF [--context N] [--cache-type f16|q8_0|q4_0]
artificer models [--run-dir DIR] bench
artificer models [--run-dir DIR] up [NAME...] [--force]
artificer models [--run-dir DIR] down [NAME...]
```

`list` prints every GGUF under `model_roots` (first shard only, no multimodal projectors): size, architecture, block count, trained context and the servers that use it. `status` prints, for each configured server, port, `up`/`down` (an HTTP `GET /health` on localhost), the estimated VRAM, the file and whether `artificer` started it, then the GPU's used and free memory. `fit` prints the weights, KV-cache and overhead estimate of one GGUF for a total context and compares it with the free VRAM. `bench` sends one fixed coding prompt (about 80 tokens, 400 tokens of answer, prompt cache off) to the `[models.planner]` and `[models.worker]` endpoints and prints the server's own prompt and generation speeds. `up` starts the named servers (all, in the order of the configuration file's names, when none are named), refusing when the estimate exceeds the free VRAM unless `--force`, and waits up to three minutes for each `/health`; `down` stops them (SIGTERM, SIGKILL after 20 s) in reverse order. Details and the estimate's accuracy: [Models](models.md).

## memory

```text
artificer memory [--run-dir DIR] --project NAME list
artificer memory [--run-dir DIR] --project NAME add TEXT
artificer memory [--run-dir DIR] --project NAME forget NUMBER
```

Reads and edits `<run-dir>/memory/<NAME>.jsonl`. `--project _global` is the store of lessons shared by all projects. `add` stores a hand-written `note` (error codes like `E0499` in the text become its tags) and says `already known` for a duplicate; `forget` removes the entry with the number `list` shows. See [Memory](memory.md).
