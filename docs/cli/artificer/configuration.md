---
title: Configuration
parent: artificer
grand_parent: Command-line tools
nav_order: 2
---

Everything is in one TOML file, `artificer.toml`, read by every command from `--config FILE`, else `$ARTIFICER_CONFIG`, else the working directory, else `~/.config/artificer/artificer.toml`. **When none of them exists, the first run writes the last one with the default settings** (the commented file `artificer.default.toml` of the crate: a model server at `http://127.0.0.1:8101/v1`, `cargo check` and `cargo test` as the gate, the sandbox on `auto`) and says so on standard error; a file that is there is never written over. Every table rejects keys it does not know, so a misspelt key is an error (`unknown field ...`), not a silent default. Source: `src/config.rs`. Verified: the shipped file parses (unit test `the_shipped_config_parses`), defaults are as listed (unit test `a_minimal_config_gets_the_defaults`) and unknown keys fail (`unknown_keys_are_errors...`).

A minimal file needs `[models.planner]`, `[models.worker]` and `[gate]`:

```toml
[models.planner]
url = "http://127.0.0.1:8101/v1"
model = "planner"

[models.worker]
url = "http://127.0.0.1:8102/v1"
model = "worker"

[gate]
commands = [["cargo", "check", "--all-targets", "--quiet"], ["cargo", "test", "--quiet"]]
```

## Top level

| Key | Type | Default | Meaning |
|---|---|---|---|
| `model_roots` | array of string | `["/mnt/dev/quantized"]` | Directories `models list` searches for `.gguf` files (to depth 6). Must come before the first `[table]`, otherwise TOML makes it a key of that table. |

## [models.planner], [models.worker], [models.judge]

Two OpenAI-compatible chat endpoints, and optionally a third, `[models.judge]`, with the same keys, that rules on changed test expectations (default: the planner). The **planner** plans, writes the tests, takes over failing steps, reviews the finished product and decides the project kind; the **worker** writes the first attempts of every step and the README, summarises lessons, and (if enabled) reviews diffs. They may be the same server.

| Key | Type | Default | Meaning |
|---|---|---|---|
| `url` | string | required | Base URL including `/v1`; `/chat/completions` is appended. |
| `model` | string | required | Model name sent in requests (llama-server's `--alias`). |
| `temperature` | float | `0.2` | Sampling temperature. Retries of a step raise it by 0.2 per attempt, up to 0.8. |
| `max_tokens` | integer | `4096` | Output limit per reply. Replies cut at the limit are detected (`finish_reason = length`) and never used as edits or plans. The plan call itself is capped at 6000 tokens. |
| `thinking` | bool | `false` | Sends `chat_template_kwargs.enable_thinking`. Thinking text comes back separately and is discarded; only the answer is used. |
| `timeout_secs` | integer | `600` | HTTP timeout of one request. |

A request that cannot connect, times out, or gets `502`/`503` (a server that is still loading) is retried after 3 s, 10 s and 30 s.

## [gate]

The deterministic validator. Commands run in order in the project directory; the first one that fails ends the gate, and its output (warnings removed, first 4000 and last 2000 bytes kept) is what the worker sees.

| Key | Type | Default | Meaning |
|---|---|---|---|
| `commands` | array of arrays of string | required | Each inner array is a program and its arguments. Not run through a shell. |
| `timeout_secs` | integer | `900` | Per command. A timeout stops the command and everything it started (a hanging test binary included) and fails the gate with `timed out after Ns`. |
| `memory_mb` | integer | `16384` | Private memory each process may allocate while building or running generated code (`prlimit --data`; core dumps off). Past it the allocation fails, the process aborts and the gate output says so. `0`: no limit. |
| `sandbox` | `"auto"`, `"on"`, `"off"` | `"auto"` | Whether generated code runs in a [sandbox](pipeline.md#the-sandbox). `auto`: where bubblewrap works, otherwise unconfined with a note in the run. `on`: in the sandbox or not at all. |
| `tree_memory_mb` | integer | `32768` | In the sandbox: memory a command and everything it starts may use together (a systemd user scope; skipped where there is none). `0`: no limit. |
| `sandbox_read` | array of string | `[]` | Further paths sandboxed code may read. It already sees the system, the toolchain, the project, and its workspace and path dependencies. |
| `target_dir` | string | unset | Exported as `CARGO_TARGET_DIR` to every gate command, so the many short-lived projects share compiled dependencies. A relative path is taken from where `artificer` starts. |

## [pipeline]

Switches for the stages in [Pipeline](pipeline.md). All default to the values below, which are what the shipped file sets.

| Key | Type | Default | Meaning |
|---|---|---|---|
| `tdd` | bool | `true` | The planner writes each step's acceptance tests (`tests/sNN_*.rs`) before the worker starts; the worker adds no tests of its own (see `coder_owns_tests` for fixing them). Off: the worker writes its own. |
| `characterize` | bool | `true` | For a project that already has code: before the first edit, tests of what it does today are written, and those that pass on the unchanged code are kept ([Pipeline](pipeline.md#existing-repositories)). |
| `coder_owns_tests` | bool | `true` | The coder may fix a wrong test itself (the test file is among its editable files); a guard refuses weakening it. Off: tests are read-only and a wrong one is disputed with the planner (`disputes`). |
| `disputes` | integer | `2` | Only with `coder_owns_tests = false`: times per step the planner may be asked whether a failing test of its own is wrong: when the worker is out of ideas, when the coder reports a `TEST-BUG`, and when the attempts run out. |
| `reviewer` | `"none"` or `"model"` | `"none"` | `none`: only the deterministic [diff checks](pipeline.md#diff-checks). `model`: the worker also reviews the diff (it must quote a line of the diff for every complaint; on the last attempt a rejection no longer blocks a passing step). Measured to hurt more than help with the small worker; see [Evaluation](evaluation.md). |
| `requirements` | bool | `true` | Extract the task's requirements as a checklist, give it to every planning call, and check it item by item (with evidence) in the final review. |
| `plan_coverage` | bool | `true` | After planning, the planner checks that every requirement has a step and rewrites the plan once if some have none. |
| `plan_coupling` | bool | `true` | For a change to existing code with two or more steps, the planner names the steps that cannot compile apart and they become one step (see the pipeline page). |
| `reference` | bool | `true` | A task that asks for an equivalent of an existing command (`wc`, `sort`, ... see [Pipeline](pipeline.md#the-real-command-as-specification)) uses the real command as its specification. |
| `prefetch_tests` | bool | `true` (shipped: `false`) | Write the next step's tests while the current step is coded. Off when one server with one slot does both. |
| `verify_test_changes` | bool | `true` | A coder's change to what a test expects is judged from the task, without the new code, before it is accepted ([Pipeline](pipeline.md#tests-first-tdd--true)). Often wrong on hard cases ([Roadmap](roadmap.md#3-the-judge-of-changed-tests-is-often-wrong)). |
| `compiler_suggestions` | bool | `true` | Apply rustc's `MachineApplicable` suggestions without spending an attempt; missing imports are added either way. |
| `final_review` | bool | `true` | After the last step the planner compares the product with the task (and, for programs, with a real run), and may add steps. |
| `finish_rounds` | integer | `1` | Times the final review may add steps. |
| `format` | bool | `true` | Run `cargo fmt` after every edit, before the gate. |
| `readme` | bool | `true` | Write `README.md` for a finished project. |
| `think_on_escalation` | bool | `true` | When the planner model takes over a failing step, switch thinking on (output limit 8192 tokens). Compared with it off on three tasks: all accepted either way, 1018 s against 1187 s in total, fewer but about four times longer planner attempts; see [Evaluation](evaluation.md#thinking-when-the-planner-takes-over-ablation). |
| `think_on_refusal` | bool | `true` | Before a changed test expectation is refused, judge the refused assertions a second time with thinking switched on. Right in 57 of 69 rulings on the fixed cases against 44 without: far fewer right changes refused, more wrong ones let through ([Pipeline](pipeline.md#tests-first-tdd--true)). |
| `judge_votes` | integer | `1` | Rulings per change. With more, each assertion is accepted only if more than half of them say so. Three: 47 of 69 against 44, at twice the time. |
| `judge_excerpts` | bool | `false` | Show the judge the parts of a long test file and of the earlier code that the assertions refer to, instead of the first 6000 characters of each. *Not measured.* |
| `verify_tests` | bool | `false` | [Work the expected values of new tests out a second time](pipeline.md#a-second-working-out) before the coder sees them. No gain measured: 47 of 52 main eval tasks against 62 of 65. |
| `probe_library` | bool | `true` | After the last step, call a finished library without a binary at its edges and list crashes in its own code ([Pipeline](pipeline.md#what-done-means)). |
| `mixed_tests` | bool | `true` | After the probe, write tests in which the library's features meet, judge each failure a second time and list those that hold up, for you to check (the verdict then says `done, check these`); about a minute per library ([Pipeline](pipeline.md#tests-of-features-together)). |
| `memory` | bool | `true` | Use and update [memory](memory.md) (only when the command has a memory directory; `eval` has none unless `--memory-dir` is given). |

## [limits]

| Key | Type | Default | Meaning |
|---|---|---|---|
| `retries_per_step` | integer | `2` (shipped: `3`) | Attempts after the first, so a step gets `1 + retries` attempts (more after a successful dispute, and two more once when the last failure is only a compile error). |
| `escalate_after` | integer | `1` | Attempts by the worker before the planner model takes the step. Measured on 50 worker attempts in one eval run: the first passed 10 times of 30, the second once of 20, while the planner's first attempt passed 12 of 19; a second try by the same small model mostly repeats its mistake. |
| `replans` | integer | `1` | Times in a row the planner may rewrite the remaining plan after a step gave up, without a step passing in between: a passing step refills it. |
| `max_replans` | integer | `4` | Replans in the whole run. |
| `max_run_secs` | integer | `0` | Wall-clock budget of one run in seconds, `0` for none. At the limit the step in progress is reverted and the run ends with the finished steps kept (`(time budget)` in the report). `artificer chat` uses 1800 when it is `0`. A third on top is reserved for closing the final review's gaps. |
| `max_steps` | integer | `8` | Steps per plan. Also bounds the plan's JSON schema. |
| `max_step_lines` | integer | `120` | A step whose `size_estimate` exceeds this is sent back to be split; after three tries the plan is built as it is. |
| `context_bytes` | integer | `40000` (shipped: `80000`) | File text shown to the worker per attempt; files beyond it are listed as omitted. |

## [assistant]

What the [chat](chat.md#a-conversation) assistant may spend on one message.

| Key | Type | Default | Meaning |
|---|---|---|---|
| `max_steps` | integer | `64` | Tool calls before it has to answer with what it has. |
| `result_chars` | integer | `24000` | What one tool result may add to the conversation, in characters; a longer file is read in parts. |
| `explore_steps` | integer | `16` | Looking steps (`list`, `read`, `search`) in a row before it has to act: the next look is answered with the order to change a file or to hand the job to `build`; any change resets the count. `0` for no limit. Added because the 27B model read and searched 47 of 48 steps and then asked whether to continue. |
| `budget_chars` | integer | `0` | What the messages of one request may hold together before the oldest tool results are dropped from it. `0`: two characters for every token of the smallest `[servers.*] context`, and `100000` when no server is configured. (With `90000` fixed, the assistant lost what it had read and read it again until its steps ran out: see [the first real run](chat.md#the-first-real-run).) |

## [servers.NAME]

Servers that `artificer models up|down|status` manage. The names should match the `model` aliases above. Not used by the pipeline itself, which only needs the endpoints.

| Key | Type | Default | Meaning |
|---|---|---|---|
| `engine` | `"bellows"` or `"llama"` | `"bellows"` | The program that serves the model: forge's [bellows](https://github.com/lorehaven/bellows) (`bellows serve`, Vulkan; the default since bellows 0.3.0 drafts with the MTP head), or llama.cpp's `llama-server`. |
| `binary` | string | `bellows` or `llama-server` | The program to start, when it is not the one on `PATH` (a development build, say). |
| `gguf` | string | required | Path of the model file (the first shard for split files). |
| `port` | integer | required | Bound on `127.0.0.1`. |
| `context` | integer | `16384` | Context tokens **per slot**. |
| `slots` | integer | `1` | Parallel requests; the server's `-c` is `context * slots`. |
| `cache_type` | string | `"q8_0"` | KV-cache type for K and V (`f16`, `q8_0`, `q4_0`). |
| `alias` | string | the table name | `--alias` (llama-server), `--served-model-name` (bellows). |
| `reasoning_budget` | integer | none | Tokens of thinking before the reasoning block is closed for the model; both engines' `--reasoning-budget`. |
| `reasoning_budget_message` | string | none | Written before the block is closed at the budget (`--reasoning-budget-message`). |
| `gpu_memory_utilization` | number | bellows' default (0.9) | bellows only: the share of the GPU's memory it takes (weights, recurrent state and KV cache). bellows also leaves 1 GiB for the desktop. |
| `mtp` | bool | `false` | Draft tokens with the multi-token-prediction head inside the model file (Qwen3.5/3.8 files that carry one); the model verifies them, so the output is the same, about twice as fast. bellows: `--speculative-config {"method":"mtp"}` (3 head drafts, after prompt lookup of 5-10 tokens). llama-server: `--spec-type draft-mtp --spec-draft-n-max 3`. |
| `extra` | array of string | `[]` | Further flags of the engine's program, appended last. The shipped planner needs none: it sets `mtp = true`, `gpu_memory_utilization = 0.85` and `reasoning_budget = 3072`. |

The command line that results for llama-server: `llama-server -m GGUF --host 127.0.0.1 --port PORT -ngl 99 -c CONTEXT*SLOTS -np SLOTS -ctk TYPE -ctv TYPE --flash-attn on --jinja --alias ALIAS [--spec-type draft-mtp --spec-draft-n-max 3] [--reasoning-budget N [--reasoning-budget-message M]] EXTRA...` (unit test `server_command_line_splits_the_context_across_slots`).

For bellows: `bellows serve GGUF --host 127.0.0.1 --port PORT --served-model-name ALIAS --max-model-len CONTEXT --max-num-seqs SLOTS --kv-cache-dtype fp8|auto --reasoning-parser qwen3 [--gpu-memory-utilization U] [--speculative-config {"method":"mtp"}] [--reasoning-budget N [--reasoning-budget-message M]] EXTRA...` (unit tests `bellows_gets_the_same_settings_in_its_own_flags`, `mtp_drafting_reaches_each_engine_in_its_own_flags`). A quantized `cache_type` becomes bellows' one-byte FP8 cache, `f16`/`f32`/`bf16` its default. The 1.5 GiB drafter memory of the estimate applies to llama-server only: bellows' MTP head is one more layer of the same model. The estimate does not know bellows' fixed share either: `status` shows about 15.7 GiB for the shipped planner, where bellows reserves `gpu_memory_utilization` of the card (0.85: about 20.4 GiB).

**bellows against llama-server** (2026-12-05, lorien, the shipped Qwen3.8-27B IQ3_S at 128k context; bellows 0.2.0 plus `--reasoning-budget`, before it could draft):

| | llama-server with the MTP drafter | bellows |
|---|---:|---:|
| `models bench` generation | 103 tok/s | 39 tok/s |
| Prefill, a 4.3k / 15.7k-token code prompt | 957 / 911 tok/s | 985 / 932 tok/s |
| A long-reasoning question (thinking on) | 32.9 s | 62.6 s |
| GPU memory | 16.3 GiB | 20.4 GiB at 0.85 (most of it KV cache) |

Both gave the same answers. llama-server stayed the shipped engine until bellows could draft too.

bellows 0.3.0 drafts with the same MTP head and multiplies on the int8 dot instructions. Measured by bellows' own speculative benchmark (same card, model, greedy, thinking off; bellows docs, `guides/performance.md`): rewriting a 250-line Rust file 159 tok/s against llama-server's 105, 400 words of new text 78 against 69. So bellows is now the default engine. Through artificer (same day, `models up` with the shipped planner, `mtp = true`, 0.85): `models bench` generation 110 tok/s in three runs (109.9-110.8; 78% of drafts accepted), against llama-server's 103 in the table above; GPU memory 20.4 GiB as set. *Not yet measured:* an eval round with bellows serving.

## foreman.toml

The shipped `foreman.toml` runs the solo setup's one server through [foreman](../foreman/index.md) instead of `models up`: `foreman` starts it, `foreman stop` stops it, `foreman run eval` runs the eval. The service is the script `scripts/serve-planner.sh`, which `exec`s `bellows serve` with the settings `models up` gives the shipped planner, so the pid foreman tracks is the server. foreman warns about a `llama-server` or a `bellows serve` still holding VRAM. Use either `foreman` or `models up`, not both: they bind the same port. `artificer-duo.toml` holds the two-model setup.
