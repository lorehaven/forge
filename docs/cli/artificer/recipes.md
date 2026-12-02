---
title: Recipes
parent: artificer
grand_parent: Command-line tools
nav_order: 9
---

Verified: everything in the first three blocks was run on the dev host. The later blocks are marked.

## Bring the models up

```bash
cd forge/cli/artificer        # where foreman.toml is
foreman                       # the model on :8101
artificer ping
artificer models status       # what runs, estimated memory, free VRAM
```

or without foreman: `artificer models up` (the eval runs of 2026-11-28 started the server this way). To free the GPU: `foreman stop` or `artificer models down`.

## A new project from a prompt

```bash
artificer new projects/roman "A library crate named roman with to_roman(n: u32) -> Option<String> for 1..=3999 and from_roman(s: &str) -> Option<u32> that only accepts canonical numerals."
cat projects/roman/README.md
cd projects/roman && cargo test
cat run/runs/r*/REPORT.md      # what happened, per step (run/ is the --run-dir)
```

`--kind lib` or `--kind bin` skips the planner's choice. The project directory must not exist or be empty. Progress goes to stderr; the log of the run, with every edit and gate output, is `run/runs/<id>/log.jsonl`.

## Talk to it

```bash
cd ~/projects && artificer chat          # or: artificer chat some/dir
```

Then type what you want ("build a small library called wordcount with ..."), answer the first-run question, ask things ("how many tests pass?"), change things ("also add longest_word"). `/help` lists the commands; Esc stops a run. See [Chat](chat.md).

## Watch it

```bash
artificer tui new projects/calc "A command-line calculator ..."     # live view; q stops the run cleanly
artificer tui watch run/runs/r1794579000/log.jsonl                  # a run in another terminal, or a finished one
```

Verified: `tui watch` of a finished log under a pseudo-terminal. *Unverified*: `tui new` watched by a person through a long run.

## Add a feature to, or fix, an existing project

```bash
cp -r projects/calc /tmp/calc-backup        # `feature` edits the directory in place
artificer feature projects/calc "Add a ^ operator for exponentiation, right-associative, binding tighter than * and /."
```

The planner sees the project (whole, or as an outline when it is large), tests of today's behaviour are recorded, tests for the new behaviour are written, the worker implements it, and the existing tests must keep passing.

Read the diff afterwards, and the list under `done, check these` if there is one ([Roadmap](roadmap.md)). A project whose tests need the network or files outside it needs `[gate] sandbox_read` or `sandbox = "off"`.

## Use a git repository

```bash
artificer run --repo ~/code/myproject "Add a --verbose flag"       # Unverified
git -C ~/code/myproject log artificer/r1794579000                  # every step is a commit on its own branch
```

The work happens in a worktree under `run/worktrees/`; your checkout is not touched. `cargo test -- --ignored` runs the one test of this path (it makes commits in a temporary repository).

## Run the eval

```bash
artificer eval --label try1 --timeout-secs 2400        # 13 tasks: 31 and 36 min on the current build
artificer eval --label x1 --tasks evals/tasks-extra    # the three extra tasks
artificer eval --label try2 --only roman,lru           # some tasks
cat run/eval/try1/results.json | python3 -m json.tool | head -40
artificer eval --label try3 --memory-dir run/memory-eval   # with memory on; lessons persist between its tasks
```

`eval` has no heat or memory cutoff. On this card the memory sensor reached 104 °C during long runs; run unattended ones under the guard, which stops them at a deadline, at memory 106 °C or junction 109 °C for three 10 s samples, or when less than 8 GiB of memory is free:

```bash
scripts/guard.sh "2026-11-29 07:00" temps.log target/release/artificer eval --label night
```

## A testing session

```bash
scripts/night.sh --check run/bench/NAME                 # freeze the builds, check everything that needs no model
scripts/night.sh run/bench/NAME "2026-11-29 07:00"      # starts the model, runs, stops it
cat run/bench/NAME/SUMMARY.md
```

What it runs: [Evaluation](evaluation.md#the-testing-session). It refuses to start while another `llama-server` runs.

## Lessons

```bash
artificer memory --project _global list                # what the pipeline has learnt
artificer memory --project _global forget 3
artificer memory --project calc add "Unary minus binds tighter than * and /."
```

## Try a different model

```bash
artificer models list                                  # GGUF files and their sizes
artificer models fit /mnt/dev/quantized/byteshape/Qwen3.8-27B-GGUF/Qwen3.8-27B-IQ3_S-3.23bpw.gguf --context 32768
```

Then point `[servers.planner]` (or `scripts/serve-planner.sh` for foreman) at the new file and restart; the pipeline only needs an OpenAI-compatible endpoint under `[models.*]`. Change one model at a time and compare with `artificer eval`, because the single-task variance is large (see [Evaluation](evaluation.md#variance)).

## Run the tests of artificer itself

```bash
cargo test                        # 129 unit tests + 24 pipeline tests against a scripted fake model server; no GPU
cargo test -- --ignored           # the git worktree test (makes commits in a temp repo)
cargo clippy --all-targets        # clean
```
