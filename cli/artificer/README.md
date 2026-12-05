# artificer

From prompt to a tested Rust project, on a local model (Qwen3.8-27B, 3-bit, 128k context, on bellows with its built-in MTP
drafter). It splits the task into small steps and writes each step's acceptance tests first, writes the code as edit
blocks (retrying with thinking on), lets `cargo` decide, and at the end checks the product against the task, runs the
program if it is one, and writes a README. A two-model setup (27B planner + 9B worker) is in `artificer-duo.toml`.

```bash
foreman                                   # start the model on bellows (or: artificer models up)
cargo build --release
./target/release/artificer new projects/roman "A library crate named roman with ..."
./target/release/artificer feature projects/roman "Add a function that ..."
./target/release/artificer tui new projects/calc "A command-line calculator ..."
./target/release/artificer eval --label try1
```

Documentation (written in the format of `forge/docs/cli/`, ready to copy there): [`docs/cli/artificer/`](docs/cli/artificer/index.md).
Work log of how it was built: [`WORKLOG.md`](WORKLOG.md).

```text
src/run.rs        the pipeline          src/plan.rs     the planner's plan
src/tdd.rs        planner-written tests src/edits.rs    SEARCH/REPLACE edit blocks
src/gate.rs       cargo gate            src/checks.rs   deterministic diff checks
src/finalize.rs   final review, README  src/memory.rs   lessons across runs
src/models.rs     GGUF sizes, servers   src/tui.rs      terminal UI
src/eval.rs       the eval set          evals/tasks/    its tasks, with hidden checks
tests/pipeline.rs the pipeline against a scripted fake model server (no GPU)
```
