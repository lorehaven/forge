# artificer worklog

Time box: 8 h, started 2026-11-13 14:48 CET, ends 22:48 CET.

Plan: (1) core pipeline: planner-written tests, step size cap, deterministic checks, final validation, fmt;
(2) product pipeline: auto kind, existing-repo outline, README, report; (3) memory, model management, TUI;
(4) re-run eval vs baseline (4/8), docs in forge format under docs/cli/artificer.

## Log
- 15:03 core pipeline written (tdd, checks, final review, readme, report); smoke on roman exposed truncated test files -> fixed (finish_reason, malformed codes, size cap)
- 15:08 memory, models (gguf reader, fit, up/down), tui written; smoke on roman iterating
- 15:08 git-mode worktree test written but #[ignore]d: classifier blocked running it (git commit in tests); git mode UNVERIFIED by me, user can run cargo test -- --ignored
- 15:14 feature/bugfix eval tasks (shapes, inventory, median) with verified references; thinking on escalation; starting full eval p1
- 15:23 p1 killed (uncapped thinking = minutes per attempt); planner now --reasoning-budget 3072; starting p2 full eval with smoke run + global memory + ctrl-c handling
- 15:34 plan schema bounded (maxItems/maxLength), plan max_tokens 6000, planner -np 1; restarting full eval p3 (13 tasks incl. tinycsv, markdown)
- TODO docs: replace sample outputs in index.md with a real run's output; fill Evaluation results; verify claims marked
- 15:40 mock-LLM integration tests (tests/pipeline.rs: retry+lesson+readme, revert on failure, cancel); q in TUI cancels cleanly; deny_unknown_fields found misplaced model_roots; docs: index, commands, configuration, pipeline, models, memory, tui written
- 15:48 Coder-Next Q4_K_M --cpu-moe loads (+2.6 GiB VRAM, 4m20s cold load from disk) but only 5.6 tok/s tg under contention; revisit uncontended
- 15:50 test-size cap (220 lines), rust pitfalls in worker prompt, prefetching next step's tests during coding (mock test); p3 (old binary) still running calc
- 15:51 killed p3 (calc 17min); starting p4 full eval (13 tasks) with test cap, rust hints, prefetch
- 16:16 found: planner-written test wrong (fizzbuzz(100)=='100') and escalated planner special-cased n!=100 to pass it (hidden acceptance did not catch it). Added TEST-BUG claim + dispute at escalation point + disputes=2 (mock test)
- 16:16 p4 (partial, 5 tasks: calc hello inventory lru fizzbuzz all 'accepted', but fizzbuzz was a hack) saved; strengthened fizzbuzz acceptance; starting p5 with dispute fixes
- 16:37 p5 calc exposed: replan planned 'fix' step for reverted code (prompt now says code is gone), +2 attempts after dispute/TEST-BUG, +2 grace attempts for compile-only failures
- 16:46 root cause of fizzbuzz failure: plan's own behaviours had wrong example (fizzbuzz(100)=='100'); dispute now judges against the task statement and corrects behaviours too; planner told not to invent behaviours
- 16:46 p5 stopped after 4 tasks (calc no, fizzbuzz no, hello yes, inventory yes); starting p6 with all fixes
- 16:47 models up/down/status verified against real llama-server with tiny embedding model (estimated 1.3 GiB, measured 0.4)
- 18:06 p6 so far 11/11 accepted (calc fizzbuzz hello inventory lru markdown matrix median roman shapes..); shapes showed conflicting test checks on seeds (now net counts) and wrong planner tests for numeric expectations (prompt: exact inputs/properties)
- 18:30 p6 done: 12/13 accepted in 104 min (todo failed; tinycsv accepted but hit the 25 min timeout). worker attempt2 pass 1/19, planner first escalation 12/18 -> escalate_after=1
- 18:36 real TUI run in a pty OK (q mid-run cancels cleanly, caught a real wiring gap via smoke run); real 'new' sample 1m29s; bench: planner 44 tok/s, worker 106 tok/s; starting p7 full eval with final config (escalate_after=1, wiring files editable, net test counts, layout in plan)
- 18:36 docs pass loupe --check inside a copy of forge's real book (216->225 pages); memory loop verified with real models (lesson E0716 learned from hello run)
- 19:05 p7 markdown: plan covered only block-level; final review said complete though inline/escaping missing -> requirements checklist (extracted up front, given to plan, checked item by item with real-evidence grounding)
- 19:26 p7 tinycsv: planner's own test failed to compile once code existed (assert_eq!(parse("").unwrap(), vec![]) E0282) -> 6 attempts wasted; dispute now also triggers on compile errors located only in tests/
- 19:26 p7 stopped after 10 tasks (9/10 accepted; markdown missed inline/escaping); starting p8 full (13 tasks) with requirements checklist + test-located dispute
- 20:04 p8 markdown NO again (1192s): requirements capped at 16 truncated the checklist (block rules only), then a step-3 regression after the single replan was spent -> cap 24 + merge-not-drop, replans refill after each passed step (max_replans 4)
- 20:35 p8 stopped after 10 tasks (9/10; markdown NO); starting p9 on markdown,tinycsv,todo,wordfreq with the final binary (24-item checklist, replan refill)
- 21:02 p9: markdown ACCEPTED with final build (24-item checklist, 6 steps, 1181s)
- 21:40 p9 done: markdown yes, tinycsv yes, todo NO (design conflict test vs Error: PartialEq), wordfreq yes -> latest build 12/13; docs results table regenerated, 'Reading the table' added honestly (p6 also 12/13)
- 21:41 final checks green (fmt, clippy 0, 50+6 tests, release build); ablation: think_on_escalation=false on calc,lru,matrix (label nothink1)

## State at the end of the 8 h block

**Built** (src ~7000 lines incl. tests, 50 unit + 6 pipeline tests, clippy clean, docs pass `loupe --check` in forge's book):
planner/worker pipeline with tests first, escalation, dispute, requirements checklist, smoke run, README and report;
`new` / `feature` / `run` (git) / `plan` / `ping`; `tui` (new, feature, run, watch); `models` (list, status, bench, fit, up, down);
`memory` (lessons across runs: project + global store); `eval` (13 tasks with hidden checks); foreman wiring for the models;
a no-GPU test suite with a scripted fake model server.

**Measured**: eval baseline 4/8, latest build 12/13 (todo never passes); p6 12/13 too; markdown passes or fails by run (variance).
Worker attempt 2 passes 1/20, the planner's first escalated attempt 12/19. Planner 44 tok/s, worker 106 tok/s (bench).

**Not verified**: `artificer run --repo` (git worktrees): the only test is #[ignore]d because the auto-mode classifier blocked
git commits; run `cargo test -- --ignored` yourself. A long live TUI session watched by a person. Anything non-Rust.
Whether memory improves results (it works mechanically; no scored comparison). Single runs only: eval variance is large.

**Next, in the order I would do it**: (1) run each eval config 3-5 times to separate real gains from variance;
(2) make the dispute fire on mixed test/code compile errors (the `todo` case); (3) a second planner pass that re-derives every
numeric expectation in a plan's behaviours before tests are written; (4) try a stronger/faster planner (the planner's attempts are
85 s each and dominate hard tasks); (5) the git path on a real repository.
- 22:01 ablation think off vs on (calc, lru, matrix): all accepted both ways, 1187s vs 1018s total, 17 vs 5 planner attempts; default stays on
- 22:02 servers stopped (foreman stop); block ends

## Chat (second block, started 23:00)
User clarified: 'tui' meant a conversational flow (Claude/Codex style). Rules: confirm before breaking/destructive/potentially harmful decisions; touching files in the working directory is allowed by default; git is not allowed. Built: src/risk.rs, approval hook in run.rs, git switch in repo.rs, src/chat.rs.

## Chat block (after the 8 h block, on request)

`artificer chat [DIR]`: a conversation with the agent (src/chat.rs headless core + src/chat_ui.rs screen + src/risk.rs).
Rules from the user: confirm before breaking/destructive/potentially harmful decisions; editing files in the working directory is
allowed; git is never used (repo::forbid_git switches it off for the process, even read-only calls).
Verified in a pty with the real models: build -> question -> change -> git refusal -> risky (serde) plan asks and "n" changes nothing.
Found and fixed on the way: risk heuristic flagged "Do not modify or remove the existing function" as breaking (negated sentences
are now ignored); checklist asked for "the library must be named X" (names/layout are no longer requirements; Cargo.toml counts as
evidence). Tests now: 66 unit + 7 pipeline. Not verified: /models up|down from inside the chat, narrow terminals, long sessions.
- 00:59 chat fixes from the user's wc-rs session: stderr progress leaked into the TUI (now quiet), duplicate plan steps rejected, test writer never hand-types padding, layout 'requirements' filtered, router turns vague requests into Decisions or asks (clarify), run time budget (1800 s in chat), borderless feed UI
- 01:05 per user: tests are part of coding. coder_owns_tests (default on): test file editable by the coder, check_test_edit refuses weakening, no dispute round trip; final checklist evidence = real assertion lines. Old read-only+dispute path kept behind coder_owns_tests=false (mock-tested). NOT yet measured on the eval.
- 12:38 user's wc-parity chat run (15 min, 'Done' with open issues): fixed smoke cases (input files), summary wording, auto-imports (fixup.rs, rustc suggestions), plan coverage check; PlanInput struct. Proposed (not built): reference-command oracle for parity tasks (run real wc, differential comparison).
- 14:0x after the 33-min wc re-run (4 steps, step 4 lost 520 s because earlier steps' tests could not be edited, the follow-up round was cut by the budget): earlier tests editable (check_test_edit applies), wiring-only steps refused in plan::validate + prompt, time budget +1/3 reserve for closing gaps, parity oracle (src/oracle.rs: allowlist, help text into the task, differential smoke run, `reference` config key). 80 unit + 12 pipeline tests.
- result of the first oracle run (wc, chat, 2604 s driver limit cut it at step 6): the oracle found real bugs (4 default columns instead of 3, column padding, missing-file handling) but chased --help/--version text; those are now compared by exit status only. The full GNU-wc parity task needs > 40 min on these models (help text widens the scope: --total, --files0-from); the chat budget is 1800 s + 1/3.
- chat UI: interactive questions (src/chat_choice.rs). Router returns structured `questions` for clarify; arrow-key picker with free-text row; every [y/N] is a Yes/No list starting on No; answers re-enter the router as 'Answers to your questions'. Agent text renders **bold**/`code`, bullet marks. 87 unit + 12 pipeline tests.
- fix: chat died with 'The cursor position could not be read within a normal duration': Terminal::clear() queries the cursor and the key thread shares stdin; replaced by repaint() (resize, no query).
- uniq test run (23 min, oracle found 4 differences, 3 fixed): remaining 3 'open issues' were model mistakes, not bugs: requirement '-d same as default' (contradicts uniq --help; now dropped by finalize::contradicting, checked on the real list), invented 'more than one file is an error' (real uniq takes INPUT [OUTPUT]; prompt now forbids inventing limits; smoke cases stay in scope). The follow-up plan asked 'breaking change?' about the run's own main.rs: risk now only protects files with >6 lines at run start.
- chat feed restyled as a document: Role::{Heading,Note,Good,Bad,Warn}, chat::event_lines (plan as a numbered list, step headings, attempts as dim details), summary() as a Result section with Open issues; blank rows between topics.
- tr test run (15 min, parity ok): summary no longer shows a replaced failed step as a failure next to 'Done' (shown as 'needed a new plan after'); step-failed line shows the reason, not just the header; one-step plans for >=12 requirements are sent back for a split.
- 2026-11-27 speculative decoding: planner file already holds an MTP head. bench-spec.py at 128k: none 43.7 tok/s/17.8 GiB, mtp 91.7/19.3, mtp+ngram 87.6, ngram 52.3, dflash2 89.5/20.8, dflash+ngram 85.4. Switched to SOLO (user chose 128k): one 27B for planner+coder, draft-mtp, max_tokens 16384, context_bytes 80000, prefetch_tests=false (new key), escalated retries use max(config,8192) not a fixed 8192; duo kept in artificer-duo.toml. One tr run: 13m46s, 7 steps, 78 tests, 1 open issue (extra operand without -d), peak 19.6 GiB; duo run of the same prompt was 15m37s, 0 open, 28 tests - not comparable on one run. Eval A/B not done.
- improvements 1-3: (1) arbiter.rs judges changed expectations (spec only, real command probes for parity; 2 refusals then open issue; key verify_test_changes). Live replay of 10 known cases 10/10 twice, 1-4 s; it also caught my bug: expectations() stripped spaces inside strings. (2) fixup::auto_fix applies MachineApplicable rustc suggestions after imports (auto-fixes; never in test assertions). (3) chat offers 'Fix the N open issues now?'; issues + original task kept in context.
- e2e tr chat run on solo with 1-3: 13m25s, 56 tests, 0 open, 13 coding attempts, 6 judge calls, 1 auto-fix; no fix offer (nothing open). One judge approval was wrong (bundle: right + wrong assertion, one verdict) -> now one verdict per assertion; 12/12 replays. Fix-offer follow-up run not exercised live.
- 15:44 started the eval comparison: run/bench/eval-2026-11-27 (scripts/eval-matrix.sh: solo and duo on 13 tasks, 'off' = solo without judge/compiler suggestions on the 6 hard tasks, 3 interleaved reps, task timeout 2400 s, frozen binary/configs/tasks; new key compiler_suggestions). Results: SUMMARY.md there. Smoke run saw GPU junction peak 99 C, memory 96 C.
- 2026-11-27 ~16:34 GPU power limit lowered 339 -> 305 W by the user, during duo-r1 (solo-r1 ran at 339 W). Before (10 busy min): junction mean 90.7 max 101, memory mean 98.6 max 102, 338 W.
- 16:4x run stopped on request to let the GPU cool: solo-r1 complete (12/13), duo-r1 interrupted after 1 task (calc pass 13.8 min, vs solo 3.4). Resume: scripts/eval-matrix.sh run/bench/eval-2026-11-27 (duo-r1 restarts from the beginning).
- 2026-11-27 16:48:33 power limit restored to 339 W by the user; resumed for ONE run (duo-r1, MAX_RUNS=1).

## 2026-11-27 eval pass 1: solo-r1 vs duo-r1 (339 W)

| arm  | pass  | hard (6) | wall time |
|------|-------|----------|-----------|
| solo | 12/13 | 6/6      | 43 min    |
| duo  | 10/13 | 4/6      | 70 min    |

- duo misses: `markdown` (ended in planning after 3 plan requests, nothing built), `todo` (panic on `done 0`, subtract
  overflow), `inventory` (the rename acceptance check, same as solo).
- GPU, busy samples: solo memory mean 97.6 / max 100, duo 98.6 / max 104 (one sample, 17:22:48).
- Models and temperature logger stopped by the script; no llama-server left.
- Found: an error that ends `run::run` (`outcome?`) is not written to the run log, and `eval` overwrites the "loop error"
  detail with the acceptance output, so the reason `markdown` failed is lost. Not fixed yet.
- Remaining: off-r1, then solo/duo/off r2 and r3 (about 5 h): `scripts/eval-matrix.sh run/bench/eval-2026-11-27`.

## 2026-11-27 evening: all remaining items

- Fixed: an error that ends a run is now logged (`error` event), and `eval` keeps "loop error"/"timed out" in front of
  the acceptance output. 94 unit + 14 pipeline tests pass, clippy clean.
- The eval's frozen binary was replaced by this build (logging only, no other source change since the freeze); the
  binary of pass 1 is kept as `run/bench/eval-2026-11-27/artificer.pass1`.
- Started the remaining 7 eval runs (off-r1, then solo/duo/off r2 and r3) at 339 W.

## 2026-11-28 night: eval finished, items 3-5

Eval matrix (339 W, 3 rounds): solo 34/39 (114 min), duo 35/39 (268 min), solo without judge + compiler suggestions
14/18 on the hard tasks (checks on: 14/18). Runs that ended in planning: 6 (5 x markdown "repeats step 1", 1 x calc
"130 lines > 120"). Both solo tinycsv check failures looked at (solo-r2, r3): `\r\n` not handled, final review said complete.
GPU: memory peak 104, junction 103; the stop limit (106/109) was never reached.

- Fixed planning rules: same API is a repeat only without a new behaviour; step size and main-only wiring are asked for
  again but no longer end the run.
- Live chat check: no offer after a clean run; after a time-limit stop the offer appears (default No) and Yes continues
  in the same project. It passed "(time budget)" on as a problem ("complete within the 100-second time budget" became a
  requirement) and showed "0 tests pass" with finished steps. Both fixed: **Finish it now?** and a real test count.
- 95 unit + 16 pipeline tests, clippy clean.

## 2026-11-28 00:15 - 07:00: tests and improvements (user: "see how much you can improve until then")

Limits kept: no git, no hardware changes (339 W as set), heat stop at 106/109, `scripts/deadline.sh` stops every run and
the models at 06:50. Eval task files are not edited to make numbers look better.

Findings from the eval matrix:
- `tinycsv` check failures: the requirements extraction dropped the parenthetical `(a "\r\n" ending is accepted and the
  "\r" is dropped)` in all three runs looked at, so nothing planned, tested or reviewed it.
- `inventory` rename failures: the task is ambiguous (an item at 0 "must stay in the inventory", and the check wants the
  old name gone). Left as it is.

### 00:15 - 01:00 fixes (while the test-ownership comparison runs)

- Eval bug: TOML basic strings turned `"\r\n"` in the tinycsv and markdown tasks into control characters. 10 of 11 logged
  tinycsv runs had no carriage-return requirement. Task files now keep the escapes as text (unit test). Earlier tinycsv
  and markdown results are not comparable with new ones; the first, 7-minute-old comparison run was restarted.
  (This replaces the "extraction dropped the parenthetical" explanation above.)
- `artificer feature` on a copy of forge's `mail-html`: with `autotests = false` an unlisted failing test file passes
  silently. The pipeline now adds a `[[test]]` entry for each step's test file.
- Every generated README was cut at its first code block (`extract_code` stops at the first fence). Fixed.
- An existing README is no longer overwritten (marker comment); an unformatted code base is not `cargo fmt`ed; failing
  tests before any change are reported. Step tests are numbered after earlier runs' files (no overwriting), and only
  `tests/sNN_*.rs` count as the pipeline's own (a project's `tests/s....rs` was editable by the coder before).
- 99 unit + 18 pipeline tests, clippy clean.
- Time: coverage check flagged only "include unit tests" / "existing tests must pass" lines in 52 of 92 logged runs and
  rewrote the plan each time (~36 s). Those lines are no longer requirements.
- Final program check now also runs edge variants (0, -1, huge number, missing argument) and treats a panic as a gap.
- Small projects (src/ within half of context_bytes) are shown whole to the coder.
- New eval set `evals/tasks-extra` (ledger, intervals, kvconf), references pass their hidden tests.
- 102 unit + 18 pipeline tests (five repeat runs after fixing one flaky test of mine), clippy clean.

### 00:17 - 01:48 test ownership comparison (3 rounds x shapes, tinycsv, markdown; frozen binary)

| arm | passed | min per task | coding calls |
|---|---|---|---|
| coder owns the tests (default) | 8/9 | 3.7 | 42 |
| tests read-only, disputed | 8/9 | 6.4 | 69 |

Default kept. Both failures were a wrong expectation in a planner-written test.

### 01:50 - 02:45 forge trial (`mail_html::to_text`: number ordered lists), solo, 339 W

| try | build | reported | what probing the code showed |
|---|---|---|---|
| 1 | as above | failed, 10 min | test writer never saw the code: expected a trailing newline; coder broke an old test |
| 2 | + test writer reads the code | "done", 31 tests | panics on `start="0"` and on a huge start; `<ul>` inside an item became `- - x` |
| 3 | + tests of today's behaviour (3 kept of 12) | "done", 34 tests | items holding a list lose their marker |
| 4 | + one correction round (12 kept) | 1 open issue, 55 tests, 16.5 min | all probes right; 9 recorded tests pinned what the task changes |

One run per build, so this shows what each change reacts to, not a rate. Try 5 (with the filter for changed behaviour)
is part of the night comparison.

Changes from this and the logs:
- test writer is given the project's own `src/` as it was before the run; planner sees `src/` whole when only tests
  overflow the context;
- `characterize` stage: tests of today's behaviour, run against the unchanged code, one correction round, then those the
  task is meant to change are removed;
- prompts: no panic on 0 / huge numbers from input; old tests outrank a new expectation; no `vec![]` comparisons;
- unit-test modules the coder adds to source files are cut out instead of costing an attempt (12 of 69 failed attempts);
- a step title is "about tests" only if it says test/tests/testing ("latest" was rejected).
- 107 unit + 20 pipeline tests, clippy clean.

### 02:45 - night comparison (`run/bench/night-2026-11-28`, frozen binary of 02:45)

Per round: tasks-extra, the 13 tasks, then the 6 hard ones with `escalate_after = 2`; the forge feature once in round 1.
No eval run starts after 06:15.

### 04:48 - night run stopped: a generated test took all the memory

Found when Claude Code killed the temperature watcher for low memory. The kernel had OOM-killed a generated test
binary three times (03:03, 03:07, 04:47), each at about 112 GB: `fizzbuzz_up_to(u32::MAX)`, written after the test-writer
rule added this evening ("feed 0 and too-large numbers"). artificer ran generated code with no memory limit (an older
gap; the rule triggered it). The eval was stopped at 04:48 with the unguarded rest of round 2 and round 3 not run.

Collected before the stop (one round, binary of 02:45):

| run | accepted | min/task | yesterday, same tasks |
|---|---|---|---|
| 13 tasks | 11/13 | 4.7 | 12/13, 11/13, 11/13 at 3.3, 3.1, 2.4 |
| 6 hard, `escalate_after = 2` | 6/6 | 4.9 | default tonight: 6/6 at 5.6 |
| 3 extra tasks, 2 rounds | 2/3, 2/3 | 2.5, 3.6 | first run |

Slower than yesterday, with twice the test failures per run: the new 0/huge rule made the test writer assert things
about `fizzbuzz(0)` and ask for 4 billion items. `escalate_after`: one round, no reason to change it. Forge try 5:
"done" in 3.5 min, 34 tests, every probe right; only 3 of 12 recorded tests survived.

Fixes:
- every process that builds or runs generated code is held to `[gate] memory_mb` (16 GiB, `prlimit --data`, no core
  dumps); the gate output explains a failed allocation. Checked: a runaway program aborts at the limit, real crates build;
- a command that times out or is interrupted takes its children with it (only `cargo` was killed before);
- test writer: the 0 / too-large rule now applies only to numbers parsed from text and asserts nothing; tests must stay
  cheap;
- judge: batches of 10 up to 40 (type-only edits were refused for being too many), sees the code from before the task.

The judge was wrong in 13 of 17 hand-checked refusals. Replay of 23 cases (13 to accept, 10 to refuse) on the real
model, one run each: quick 17/23, with a thinking second look also 17/23 (3 right changes rescued, 3 wrong ones
approved), so `think_on_refusal` is off.

### 05:08-06:29 - final build, two rounds (`run/bench/night-2026-11-28/final`)

Frozen binary and config, 13 tasks, temperature cutoff inside the run script (the stopped watcher was not restarted).

| round | accepted | min/task | attempts/task |
|---|---|---|---|
| final 1 | 12/13 (`inventory`) | 2.4 | 3.6 |
| final 2 | 13/13 | 2.8 | 3.9 |
| day before, 3 rounds | 34/39 | 2.9 | 3.8 |

No out-of-memory events, peak 100 C junction and memory. Not distinguishable from the day before; clearly better than
the evening build (11/13, 4.7 min, 6.0 attempts, one round).

Also tried: naming the test each assertion sits in for the judge. Two rounds each on the 23 cases: with 15 and 16
right, without 16 and 13. No gain, removed again; the rebuilt binary is byte-identical to the evaluated one.

Open: the judge's accuracy (13 to 17 of 23 on hard cases; same model as the planner, shares its misreadings); the
planner's wrong expectations; forge feature not rerun on the final build; edits made during a `feature` run are
reverted.

### 2026-11-28 docs and roadmap

`docs/cli/artificer/` brought up to date; new `roadmap.md` is the ordered list of weak parts to work from.
Found while checking: a plain-directory run restores its snapshot over anything changed meanwhile, deleting new text
files, the run directory included when it is inside the project (confirmed on `Worktree::plain` with a scratch program;
not fixed). Correction to the entry above: the day-before 34/39 ran with the broken `tinycsv`/`markdown` task files;
on the other eleven tasks it is 31/33 against 21/22, so acceptance shows no difference. Judge replay cases copied to
`run/bench/judge-replay-2026-11-28/`. No source change.

### 2026-11-28 morning: fixes for the roadmap (no model runs)

User: "start working on fixes. you will get a testing session by night again - for now, prepare all the code fixes to be
ready for tests". Source before the work: `run/backup-2026-11-28-pre-fixes/`.

- Files: a plain-directory run reverts only what it wrote and stops when a file changes under its hands (`repo.rs`);
  run directories inside a project are skipped.
- Sandbox (`sandbox.rs`): bubblewrap + systemd scope + prlimit for everything that runs generated code; `cargo fetch`
  outside, started in `/`. Same results inside and outside on the projects of six eval runs, the extra tasks, all seed
  projects and a workspace with private-registry dependencies.
- Reports: verdict `done, check these` with reasons; library edge probe (`probe.rs`, listed only).
- Judge: `judge_votes`, `judge_excerpts`, `[models.judge]`, `artificer judge-eval`, `evals/judge/cases.json` (23; case
  #40 now shows the edited file). Second working-out of expected values (`rederive.rs`, `verify_tests`, off).
- Small: chat `/models up` memory figure, drafter in the estimate, overflow hint, relative `target_dir`.
- `evals/tasks-existing` (olist: copy of forge mail-html; patchkit: 53 KB seed), references in
  `run/bench/task-references/`.
- `scripts/guard.sh`, `night.sh`, `night-summary.py`; `run/bench/session-next/` holds the frozen builds, configs and
  tasks for the testing session (`--check` passed).
- 129 unit + 24 pipeline tests, clippy clean, docs pass `loupe --check`. Nothing model-dependent is measured. The git
  worktree test was not run (`#[ignore]`).

Start of the session: `scripts/night.sh run/bench/session-next "YYYY-MM-DD HH:MM"`. If the source changes first, delete
the directory and run `scripts/night.sh --check run/bench/session-next` again.

## 2026-11-28 13:37 - 2026-11-29: testing sessions, two fixes, new defaults

Session 1 (`run/bench/session-next`, 13:37, stopped by me at 22:01 after two cycles, user approved): judge 44/69 as
shipped, 47/69 majority of three, 57/69 second look with thinking. Faults of the new build seen in cycle 1: the library
probe ran to the 16384-token limit and was skipped silently (11 of 53 library runs without a probe over both cycles, up
to 326 s); added `&` in tests was flagged as a changed expectation. Fixed (probe capped at 4096 with a second try and a
"Not checked" line; `without_borrows` in checks.rs).

Session 2 (`run/bench/session-2`, 22:02 - 07:00 deadline): new 48/54 against old 46/54; both sessions 79/90 against
75/90, new slower (4.7 against 3.7 min a task; extra tasks in both sessions, unexplained beyond the probe). verify_tests:
47/52 against 62/65 on main tasks. Probe 65/70, one real finding (calc stack overflow), three false (its own
`fizzbuzz_up_to(u32::MAX)`). Verdicts: 6 of 11 failing runs plain `done`, 38 of 79 passing runs flagged. Sandbox: no
trouble seen. GPU peak 103 C junction, 102 C memory. My end-of-session watcher never fired: its `pgrep -f` pattern
matched its own shell (anchor the pattern or watch a file).

Decided with the user on 2026-11-29 and done:
- `think_on_refusal` on by default (also when `[pipeline]` is given without the key); votes 1 and verify_tests off stay.
- the probe no longer reports failed allocations; the report says the library was only partly probed.
- approved test changes are listed (`Report::approved`, log `end.approved`) and no longer make `done, check these`.
- night.sh judge variants are now new / quick / votes. Source before: `run/backup-2026-11-29-pre-defaults/`.
Replayed on the recorded runs, the new verdict rule flags 4/79 passing and 3/11 failing runs; 7/11 failing say `done`.
Not run on the eval since these three changes.

## 2026-11-29: why failed runs said `done`; extreme values and old lines in the probe

All `new` failures of `ledger` (display of `i64::MIN`) and `olist` (list start at `u64::MAX`) are overflow panics; the
probe ran and never passed such a value (for text it tried only numbers too large to parse). Done after the user agreed:
probe instructions (integer MIN/MAX, largest parsable numbers with items after them, one test an edge, `--nocapture`),
crashes in lines that stood before the run listed apart without a flag (`probe::by_age`, `Report::older_crashes`), and
`artificer probe DIR --task T [--before DIR]` (works on a copy). Found while testing it: two probes in one second shared
a directory (fixed with `new_dir`; `run` still names its directory by the second).
132 unit + 27 pipeline tests, clippy clean. Offline, with a stand-in model returning a hand-written probe: 7/7 failed
projects flagged, 0/3 passed ones. Not run with the real model. Source before: `run/backup-2026-11-29-pre-boundary/`.

Model check of the same day (`run/bench/probe-check/gpu.sh`, about 15 min, GPU peak 98 C junction / 100 C memory): the
model's probe flagged 7/7 failed `ledger`/`olist` projects and 0/3 passed ones (2 of the 3 did not compile). 13 other
passing libraries: 10 clean, 1 not compiled, 2 flagged for real crashes (`intervals`: `from_str_list` of `i64::MAX`;
`calc`: stack overflow on deep input). 3/23 probes did not compile; median about 35 s on fresh copies.

Then: `library-probe-skipped` now logs every rejected try (reason; compiler errors and code when it did not build).

## 2026-11-29 09:39 - 12:15: third session, the new defaults

`ARMS=new ROUNDS=2 JUDGE=""`, `run/bench/session-3`, release 1de3cb63. 30/36 accepted (main 25/26, extra 4/6,
existing 1/4), 4.3 min a task. Verdicts: failures 4/6 flagged, 2 plain `done` (`inventory`, `patchkit`); passing 5/30
flagged (4 real crashes found by the probe, 1 false from a final-review case in `todo`). The probe ran in only 22/32
library runs (second session 44/48): of 20 rejected tries 9 over the 4096-token limit, 11 not compiling; median step
57 s against about 12 s, files past the 180-line limit in 12/22. So the extreme-value rules cost coverage. No judge
refusal, so the second look never ran. GPU peak 103 C junction, 102 C memory. Model stopped by the session.

## 2026-11-29 afternoon: broken probe tests are left out

User agreed. `probe::without` / `error_lines` split the probe into top-level items by layout and drop those at the first
place each compiler error names; `build_probe` repeats up to six times. A cut-off reply keeps its finished tests (and is
now logged with its code). Retry only when nothing builds, under half does, or a cut-off leaves under ten; the larger
leftover runs. Report says how much ran ("Not checked"); `library-probe` logs tests, left_out, cut_off, attempts.
134 unit + 29 pipeline tests, clippy clean, release 36f17aa1. Offline with a stand-in model: 11/11 saved non-compiling
probes of session 3 ran (one `olist` one finds the missed overflow at sanitize.rs:659; `patchkit` keeps only 4-9 of
about 28); 22/22 probes cut at 70% ran their finished tests. Not run with the real model. Source before:
`run/backup-2026-11-29-pre-salvage/`.

Model check of the repair (`run/bench/probe-check-2/`, 12:27-12:44, user agreed; GPU peak 100 C junction, 102 C
memory; model stopped): all 32 library projects of session 3 probed. 15 whole, 6 with broken tests left out, 10 cut
off (finished tests ran), 1 ended on a failed allocation (`roman`); 2 needed a second try (`patchkit`: 8/32 and 2/30
tests ran). Median 30 s, max 67 s. Failed projects: both `ledger` flagged; the `olist` crash was missed this time (the
probe passed `i64::MAX` to the list start, not `u64::MAX`); the other 3 failures are not crashes. Passing: 3/26
flagged, real crashes (`calc` stack, `intervals` twice).

## 2026-11-29 afternoon: the other large numbers are filled in

User agreed. `probe::variants` copies each probe test that holds i32/u32/i64/u64 MAX inside a string literal with the
other three (dedupe, at most 60, named `__swap_*`); they run after the model's own tests, 30 s at most, panics and
stack overflows count, a time-out does not. 137 unit + 30 pipeline tests, clippy clean, release 90fba6ad. Offline, the
32 probes of probe-check-2 through a stand-in model: 7 got 2-21 added tests, the missed `olist` overflow is found
(sanitize.rs:659), nothing else gained or lost, all finished. Not run in a session. Source before:
`run/backup-2026-11-29-pre-variants/`.

## 2026-11-29 afternoon: fourth session (probe repair + number filling)

`run/bench/session-4/`, 12:49-15:29, release 90fba6ad, new build only, 2 rounds of 18 tasks. 31/36 (main 25/26 3.7 min,
extra 4/6 3.7, existing 2/4 10.2; all 4.4). Third session: 30/36, 4.3. Failures: 4/5 flagged, each by the probe at the
hidden check's own line (`olist` 629:29 and 669:25, `ledger` money.rs:46 twice); plain `done` only `inventory`.
Passing: 8/31 flagged: real `markdown` (NUL panics), `calc` (stack), `intervals` (overflow), `matrix` (50x50 cofactor
never ends); general `patchkit`; false `todo` x2, `tinycsv`. Probe 32/32 (19 whole, 8 cut, 5 tests dropped; `patchkit`
1 and 2 tests), median 26 s, max 163. Variants: 28 tests in 8 libraries, no finding. No judge refusal. GPU peak 103 C
junction, 102 C memory, 81 GiB free. Model stopped by the session.

Found: the command-line check blames right programs. (1) a case's `files` are written before it even over a file the
program keeps (`todo.txt`): smoke dirs hold unprefixed lines the program cannot write; both `todo` runs planned a fix of
nothing. (2) the smoke schema has no stderr expectation. All recorded runs: 32 of 65 with the check had a complaint; by
message 31 look like (1), 19 like (2); only today's traced. Also: a timed-out probe discards its other findings; warning
text "at the edges the library the probe ..." garbled. Nothing changed in code; docs and roadmap item 9 updated.

## 2026-11-29 late afternoon: command-line check fixed

User agreed. (1) a case file is not written once a run has created, changed or removed it (`cli::Written`, shared with
the crash variants), nor through a link; (2) generated cases with a non-zero exit code accept `stdout_contains` on
stderr (`either_stream`, not settable from task files; no eval task uses case `files`, so the hidden check is
unchanged); (3) `smoke-cases` logs `examples`. 141 unit + 31 pipeline tests (1 git test ignored), clippy clean, fmt ok,
release 16780c84. Not run with the real model. New limit: an in-place editor keeps its version over a later example's fresh
input of the same name. Source before: `run/backup-2026-11-29-pre-smoke/`.

Model check of that fix (`run/bench/smoke-check/`, 15:47-16:22, user agreed; `todo` + `hello`, 5 rounds, release
16780c84; GPU peak 102 C junction, 102 C memory, 83 GiB free; model stopped). hello 5/5, todo 4/5. 11 command-line
checks, 1 complaint, false: the model's last example wants `no tasks` after its own adds (`r2`; 140 s repair of
nothing). The model listed `todo.txt` in 5/6 todo checks; by the logged files 4 would have complained under the old
rule. Missed: `r1` todo answers `done 0` with usage/exit 2, plain `done`; the planner's own test
`parse_done_zero_returns_err` asks for that.

## 2026-11-29 evening: a hanging probe keeps its findings

User agreed. `gate::capture_partial` returns what a stopped command printed (8 MiB a stream, tree killed); the probe
uses it for both runs. Findings now read after "at the edges the library": `overflows the stack in a call`, `was still
busy when the probe was stopped after 120s; slow: probe ...` (names from the runner's over-60-s lines); placeless
findings are not cut by the five-panic limit. 143 unit + 32 pipeline tests (one takes 65 s; 1 git test ignored), clippy
clean, fmt ok, release 4f833dff. Replay of session 4's `matrix` probe with a stand-in model names `determinant_20x20`
and `determinant_50x50`. Not run in a session. Left: `probe` command and chat count a hang as a "crash". Source before:
`run/backup-2026-11-29-pre-hang/`.

## 2026-11-29 evening: shorter probes

User agreed. Probe rules: at most 30 tests named `t01_`..`t30_`, shared over all public functions; no series differing
only in a character/word/ordinary number; likeliest crashes first. Release 0adcf971, 143+32 tests, clippy clean.
`run/bench/probe-check-3/` (real model, the 32 libraries of session 4 against its logged probes; GPU peak 100/100 C,
84 GiB free, model stopped): cut off 8 -> 1, whole 18 -> 26, tests ran 1538 -> 876, second try 13 -> 8, number variants
28 -> 68, median 23.5 s both, sum 1047 -> 1207 s (the two `matrix` hangs). No public function uncalled either way.
Findings 7/8 kept, `markdown` r1 NUL panic lost (no control character in the short probe), new: `ledger` r2
book.rs:38 empty-date panic, `matrix` r2 hang. `tinycsv` r1 typed out quotes and was cut twice (15 tests). `patchkit`
still 2 tests (does not compile). One sample each. Source before: `run/backup-2026-11-29-pre-length/`.

User decided to keep the shorter probes.

## 2026-11-29 evening: fifth session (shorter probes, command-line and hang fixes)

User agreed. `run/bench/session-5/`, 17:08-19:45, release 0adcf971, new build only, 2 rounds of 18 tasks, same config
and task files as session 4. 27/36 (main 23/26 3.0 min, extra 3/6 4.8, existing 1/4 12.2; all 4.3); sessions 3 and 4:
30 and 31. All 9 failures are libraries, which nothing changed since session 4 can touch before the probe (source diff
against `run/backup-2026-11-29-pre-smoke/`). `ledger` 0/2, `olist` 0/2, `inventory` 0/2, `markdown`, `intervals`,
`patchkit` 1/2. Failures: 6 `done, check these`, 1 FAILED, 2 plain `done` (`markdown`, `inventory`); 4 flags name the
failing line, `inventory`'s is a refused change in the rename step, `intervals`' another real overflow. Passing: 0/27
flagged. Command-line check: 4 checks, no complaint (`todo.txt` listed in one). Probe 31/31 (18 whole, 6 cut, 5 tests
dropped, 2 out of memory; `patchkit` 2 tests), median 26 s, max 84 (session 4 by the same count: 23.5, not the 26
written earlier). Cuts: typed-out strings in `calc` x2 and `tinycsv`, 118 tests in `markdown`, `lru` and `shapes` long.
Variants 40 tests, no finding. No probe stopped. One refused test change (51 s, so second look). GPU peak 103 C
junction, 102 C memory, 85 GiB free. Model stopped by the session.

Replay (session 4's probes, stand-in model, 62 runs): passing `calc` x2 overflow the stack on deep nesting, one passing
`matrix` never ends at 20x20; this session's probes nested 6 and 50 deep and stopped at 6x6. Nothing else new in passing
libraries. Not changed in code.

## 2026-11-29 evening: probe rules for deep and large inputs

User agreed. Probe rules: nest 10,000 deep; where work grows with input size try 20 and 50; these right after the extreme
numbers; the (already present, ignored) "never type it out" rule made specific. Release d5ffb058, 143+32 tests, clippy
clean. `run/bench/probe-check-4/` (real model, the 31 libraries of session 5 against its logged probes, 19:54-20:10,
GPU peak 99 C junction, 100 C memory, 86 GiB free, model stopped): probes nesting 10,000 deep 5 -> 12; both missed
`calc` stack overflows found; `matrix` r1 hang still missed (mul tried 20/50, determinant stopped at 7x7); lost:
`ledger` r2 book.rs:34 short-date panic (no bad date passed). Typed-out strings 3 -> 4 probes: no effect. Whole 18 -> 19,
cut 6 -> 5, dropped 5 both, tests ran 932 -> 844, median 26 s both, sum 907 -> 922 s. One sample each. Noted: a stack
overflow aborts the probe run and the report does not mention unrun tests (not changed). Source before:
`run/backup-2026-11-29-pre-depth/`.

## 2026-11-29 night: the failures that said plain `done`

User agreed (no GPU). 14 such runs in session-next, session-2..5 and smoke-check: `ledger` 4 (flagged by the probe
since), `inventory` 6 (old name kept at 0 after `rename`, written into plan/tests; task wording allows it), untested
combinations 2 (`markdown` code span after text; `patchkit` several edits to one file: preview tests pass one edit per
file), wrong expectations 2 (`todo done 0`; `markdown` blank line in a fence: the planner's test wants "a\nb" for
"a\n\nb". First written down as an untested combination; corrected the same evening after reading the expectation).
Roadmap item 4 updated.
Proposed, not approved: trial of task-only combination tests on saved projects before any pipeline change. User kept the
new probe rules.

## 2026-11-29 night: combination-test trial (user agreed; may work until 08:45 on the 30th)

`run/bench/combo-trial/` (throwaway program, task + signatures with bodies left out, 10 tests that mix features; 3
projects with a known bug, 12 passing; quick and thinking arms, 3 samples). Started 21:47.
Part 1 (to 22:40) and part 2 (22:44-01:07, GPU peak 102/102 C, stopped): hand verdicts for every failing test
(`labels-*.jsonl`, `label2.py`). A blind second look (task + test) on the thinking arms: real kept 22 of 24, wrong 38 ->
12. Stricter writer rules (floats, files, check numbers twice): no measurable change (wrong 18 -> 20, own file errors
8 -> 5, real 11 -> 13).

## 2026-11-30 night: second look that sees the run; the stage; a formatting bug

Part 3 (01:10-01:50, `judge-shown.jsonl`): the second look also shown what the run said. Same 22 real kept, wrong 12 ->
5; correct samples with a wrong test listed 9/72 -> 3/72 (none: 24/72). Chosen on the same failures, one ruling each.
Built into `src/mixed.rs` (backup `run/backup-2026-11-30-pre-judge`), release f22dabf9, 147+34 tests, clippy clean.
`artificer mix` with the real model on 3 saved libraries (`run/bench/mixed-check/`): the known `markdown` fault listed,
3 wrong tests rejected correctly (checked by hand), 77-114 s each.

01:57 session 6 started (`run/bench/session-6`, one arm, `mixed_tests = true`, 2 rounds, deadline 06:45).

While it ran: **new projects were never formatted.** `cargo fmt --check` rejects the empty `src/lib.rs` of the scaffold,
and a run does not reformat code that fails the check. Reproduced in the scratchpad. In the logs of every session since
2026-11-28 (not eval-2026-11-27). Fixed in `src/project.rs` (newline) with a test; build and tests after the session.

Also while it ran, from the logs of earlier sessions: all 12 "replacing the whole file with only 0 lines" edit errors
(of 346 runs) were a block empty in both sections, the model's "no change needed"; no such block was ever applied. Now a
no-op on an existing file (`src/edits.rs`, test). Seen and not changed: characterization tests that do not compile are
all dropped together (5 of 40 characterizations in sessions 3-5), unlike probe tests, which are left out one by one.

## 2026-11-30 early morning: session 6, three more fixes, a replay, session 7

Session 6 (01:57-05:17, release f22dabf9): **31/36** (main 25/26, extra 4/6, existing 2/4), 5.6 min a task, 3.9 without
the new stage (median 58 s a library run). Failures flagged 4/5 (all four at the hidden check's line, by the probe);
passing flagged 5/31 (3 real, 1 accurate coverage gap, 1 false). Mixed stage: 21 failed tests, 6 listed (5 real, 1 on
the `inventory` ambiguity), 15 rejected (13 wrong, 2 on the ambiguity). It alone named the nested-list fault of one
`olist` run, and found a real fault in a passing `patchkit`. GPU peak 103/102 C.

After it (backup `run/backup-2026-11-30-after-session6`):
- Failed combination tests came in the order they finished, so a pipeline test failed on a rerun, and which six got a
  second look could vary. Now sorted by name.
- A refused test change stayed a warning although the same expectation was changed later (accepted, or overruled after
  two refusals): one false `check these` in session 6 (`roman`). Now only expectations that still stand are told.
- The two fixes of the night (formatting of new projects, empty edit blocks) built and tested.
- Release ad5bbde9, clippy clean, 150 unit + 34 pipeline tests (1 git test ignored).

Replay (05:26-07:04, `run/bench/mixed-replay/`, `artificer mix` on 81 saved libraries of sessions 3-5, none used in the
trial): 784 tests, 42 failed. Listed 12: 9 real, 3 on the ambiguity, **0 wrong**. Rejected 30: 27 wrong, 2 ambiguity,
1 real (`markdown` drops lines after a heading; the test's expected value was debatable, the judge saw the library was
wrong too and rejected the test). Failed runs: all 3 `olist` behaviour failures had listed tests, `inventory` 1 of 4,
`intervals` 0 of 1; 9 crash-only failures out of its reach. Passing: a real `tinycsv` fault (`parse("a,")` loses the
last field). GPU peak 102/102 C.

Not built, to propose: let the second look also say whether the run's result is right, and list a failure where the
test is wrong but the library is too (one case seen, so no basis yet); leave out only the characterization tests that
do not compile.

07:06 session 7 started (`run/bench/session-7`, release ad5bbde9, shipped settings, 1 round, deadline 08:30): the fixes
in real runs.

## 2026-11-30 08:30: session 7 done

- One round, release ad5bbde9, shipped settings (`mixed_tests = false`), 07:06-08:27, `run/bench/session-7/`. Model stopped. GPU 104 C junction, 102 C memory, at least 85 GiB free.
- **16/18**: main 13/13 (2.8 min), extra 2/3 (4.1), existing 1/2 (15.8). `ledger` failed with `check these` (probe named the failing line), `olist` said FAILED. Passing: 13 `done`; `calc`, `intervals` flagged for real edge crashes; `kvconf` `4 open issues`, all false.
- Formatting fix seen: 16/18 projects `cargo fmt` clean (session 6: 16/36), hidden check file left out of the count. Left: `ledger` (seed unformatted), `patchkit` (its tests of earlier behaviour are never formatted; open).
- Empty edit blocks and refusals did not occur, so those two fixes were not exercised.
- New open items (roadmap 8): the unformatted characterization file; false coverage gaps (log the reviewer's reply first). No code changed after session 7.
- Docs: seventh session added; the sixth-session sections moved under "Current results"; one wrong count in pipeline.md fixed (13 wrong tests, 2 ambiguity).

## 2026-11-30 09:00: the three proposals, on the user's yes

- `mixed_tests` **on by default** (code default, `artificer.toml`, `artificer-duo.toml`). Pipeline tests switch it off except where they test it.
- A failure the second look rejects is asked about once more, for the result alone (`mixed::judge_result`); judged wrong, it is listed and marked "what this test expects is wrong too". A separate question, so the measured ruling on the test is unchanged. **Not run with the model**; I had suggested waiting on this one (one case seen). A replay of the 45 rejected failures would measure it (GPU, on the user's word).
- Tests of earlier behaviour: what does not compile is left out instead of losing the round (`characterize-trimmed`). Not run with the model.
- Release 6222c779e08dffab; clippy clean, 150 unit + 34 pipeline tests pass, 1 git test ignored. Backup from before: `run/backup-2026-11-30-before-defaults`. No git.

## 2026-11-30 09:30: the second question replayed (user's go)

- 45 rejected failures of session 6 and the replay of sessions 3-5, `run/bench/result-replay/` (throwaway harness calling `mixed::judge_result`), 09:02-09:27, under the guard. Model stopped. GPU 100 C junction and memory, at least 81 GiB free. Median 32 s a question.
- Listed 2: `median` c10 plainly wrong (read the failed mean assertion's value as the median's), `inventory` c05 the known ambiguity. The 1 real fault (`markdown`) missed. 40 wrong tests: 1 listed.
- So on this data it adds nothing and one wrong line. Suggested to the user: remove it. Code unchanged until they decide.

## 2026-11-30 09:35: second question removed, four small fixes (user: "yes. remove it, and keep going")

- Removed `judge_result` and what came with it; the mixed stage is as it was measured. State before: `run/backup-2026-11-30-with-second-question`.
- Fixed: the file of tests of earlier behaviour is formatted (test fails without the fix); a run gets a directory of its own when another started in the same second; `probe` and the chat no longer call a hang a crash.
- Logged: the final review's answers per requirement with `evidence_found` (for the false `kvconf` gaps); `changed_by_task` in `characterized` (for why `olist` tests are dropped).
- Release 2b65b6eced98cb48; clippy clean, 150 unit + 34 pipeline tests pass, 1 git test ignored. No GPU, no git.
- Not run with the model: trimming non-compiling characterization tests, the formatting, the new log fields, the shipped default `mixed_tests = true` in a whole session since the last fixes.

## 2026-11-30 11:05: session 8 done (one round, user: "yes, let's go for it")

- Release 2b65b6eced98cb48, shipped settings (`mixed_tests = true`), 09:36-11:00, `run/bench/session-8/`. Model stopped. GPU 103 C junction, 102 C memory, at least 82 GiB free. No build during the run, no git.
- **14/18**: main 12/13 (3.8 min), extra 2/3 (5.7), existing 0/2 (8.9). `ledger`, `olist` flagged at the failing line; `inventory` (ambiguity) and `patchkit` plain `done`. Passing: 9 `done`, 4 flagged for real edge faults, `tinycsv` 1 open issue (true: requirement has no test).
- Mixed stage, judged by hand: 7/7 listed real, 6/6 rejected wrong, 4 without a second look (2 own fault, 2 real). 23.5 min in all, median 58 s, `patchkit` 403 s. It listed 6 faults on the failed `patchkit`; verdict stayed `done`.
- Found: the test writer is not shown `src/edits.rs` for the `preview` step (`existing_code`: 40,000 bytes, named files in name order, `checks.rs` first). It invented `Edit.content`; the coder added the field. Same omission follows from the logged plans of all 20 `patchkit` runs.
- Found: false coverage gaps come from `repo::rust_outline` dropping `where` clauses, derives and fields (`lru`, one useless step, 63 s).
- Found: edits to earlier steps' tests are not logged.
- Seen: characterization files formatted; hang finding worded and kept; `changed_by_task` equals `dropped` in all three runs with drops. Not exercised: trimming non-compiling characterization tests.
- Docs updated (eighth session, roadmap, pipeline, index); copy from before in `run/backup-docs-before-session8/`. No code changed.

## 2026-11-30 11:15: the four proposals built (user: "do all four")

- Test writer: `shown_code` gives the step's changed files first, then the read ones, then the rest; one that does not fit is shown by `checks::declarations`, with room kept for later ones. The tests of earlier behaviour use the same view over the whole plan (before: name order, so `patchkit` characterization lacked `edits.rs` too).
- Final review: `repo::review_outline` (declarations with `where`, derives, fields, variants; falls back to the plain outline over 12 KB). Planner context, README and chat keep the old outline.
- Log: `earlier-tests-edited` (separate from `tests-edited`, so the eval's count stays comparable).
- Verdict: a listed failure of the tests of features together makes `done` into `done, check these` (report, chat, TUI count, eval). Replay on sessions 6 and 8: 3 runs newly flagged (1 failed; 2 passed: 1 real fault, 1 ambiguity).
- Checked offline: real `patchkit` seed shows `edits.rs` whole; `lru` and session-7 `kvconf` outlines hold bounds/derives/fields; declarations over 1659 recorded sources miss no public item of the old outline. Throwaway tests removed.
- clippy clean, 154 unit + 34 pipeline tests, 1 git test ignored. Backup from before: `run/backup-2026-11-30-after-session8`. No git, no GPU. **Not run with the model.**

## 2026-11-30 12:51: session 9 done (one round, user: "yes")

- Release 5b6f4fe4e4f59d20, shipped settings, 11:19-12:47, `run/bench/session-9/`. Model stopped. GPU 103 C junction, 102 C memory, at least 81 GiB free. No build during the run, no git.
- **16/18**: main 12/13 (3.9 min), extra 2/3 (4.0), existing 2/2 (12.3). `markdown` plain `done` (formats markup inside inline code; the final review accepted a plain code span as evidence). `kvconf` ended in planning (step title about tests). Passing: 10 `done`, 3 flagged for real edge faults, `olist`, `inventory`, `patchkit` flagged otherwise.
- Mixed stage, by hand: 6 listed (4 `inventory` ambiguity, 1 `olist` open point, 1 `patchkit` **wrong**), 4 rejected rightly. 21.9 min, median 56 s, max 324.
- New verdict: flagged 2 more runs, both passing, caught no failure. With the replay (72 runs): 5 flagged by the rule, 1 failed; of 4 passing 1 real.
- Four changes seen working: `patchkit` passed with no struct-field error in step tests (one run); no false coverage gap (`lru` cites the `where` clause); `earlier-tests-edited` logged once; verdict as built.
- Found: the probe (`repo::read_files`) and the mixed stage's "code before" still drop `edits.rs` on `patchkit`. The probe invented `Edit.content` in 7 of 10 probed `patchkit` runs of sessions 3-9; here 2 of 30 probe tests ran. When I fixed the test writer I did not check these two places.
- Docs updated (ninth session, roadmap, pipeline, index); copy from before in `run/backup-docs-before-session9/`. No code changed. Proposed to the user: same view for probe and mixed; a test-titled step must not end a run.

## 2026-11-30 12:57: two fixes after session 9 (user: "keep going")

- Probe and the mixed stage's "code before" use `shown_code`, changed files first (`differing`: changed, added, removed). `shown_code` keeps room for later changed files too and names a file left out.
- Planner: when three tries fail and the plan passes without its steps titled about tests, they are folded into a neighbour (`fold_test_steps`); the plan logs `folded`. The planner is still asked to fix it first.
- Verdict rule kept as it is, to be judged again once these have run.
- Checked on the real `patchkit` seed and session-9 result: both views hold `edits.rs` whole (probe 30.8 kB, code before 25.6 kB of 40 kB). Throwaway test removed.
- cargo fmt, clippy clean; 157 unit + 35 pipeline tests pass, 1 git test ignored. Release bef5c81da35f7b8a. Backup from before: `run/backup-2026-11-30-after-session9`. No git, no GPU. **Not run with the model.**

## 2026-11-30 14:19: session 10 done (one round, user: "keep going")

- Release bef5c81da35f7b8a, shipped settings, 12:59-14:17, `run/bench/session-10/`. Model stopped. GPU 104 C junction, 102 C memory, at least 80 GiB free. No build during the run, no git.
- **14/18**: main 12/13 (3.7 min), extra 2/3 (5.9), existing 0/2 (5.4). `ledger`, `olist` flagged at the failing line; `patchkit` flagged (two coverage gaps, not the fault; a listed mixed test shows the fault: each block applied to the old file); `inventory` plain `done` (known ambiguity). Passing: 13 `done`, `calc` flagged (stack overflow).
- Probe view: `patchkit` 30 of 30 probe tests compiled and ran (session 9: 2). One run.
- Mixed, by hand: 1 listed (real), 4 rejected rightly, 1 own file fault. 18.4 min, median 57 s, max 150.
- Verdict rule on listed tests did not come up. Folding did not come up.
- Found: the final review is shown only lines holding `assert` (65 of 883 are a bare `assert_eq!(`), so a requirement tested four times on `patchkit` was called uncovered; a failed follow-up plan after the review is not logged (9 of 33 in sessions from 11-28 on).
- Docs updated (tenth session, roadmap, pipeline, index); copy from before in `run/backup-docs-before-session10/`. No code changed. Proposed to the user: whole assertion statements for the review; log the follow-up plan's failure.

## 2026-11-30 14:26: two fixes after session 10 (user: "great. fix both weaknesses")

- Final review: `checks::assertions` reads each assertion whole, on one line (comments out, literals kept, a line break in one shown as \n); `repo::assertion_lines` uses it, budget 8000 -> 12000, and a last line counts any that do not fit (before: cut without a word).
- A follow-up plan that fails after the review is logged as `replan-failed` (`after: final-review`, the error) and shown on stderr.
- Offline, 631 saved projects: none over 8000 bytes with whole assertions (largest 7912); every `assert` line outside a string literal still shown; no bare opening left; session-10 `patchkit` shows its four `warnings: vec![]`. Throwaway tests removed.
- cargo fmt, clippy clean; 159 unit + 36 pipeline tests pass, 1 git test ignored. Release 09600608823bf793. Backup from before: `run/backup-2026-11-30-after-session10`. Docs updated. No git, no GPU. **Not run with the model.**

## 2026-11-30 15:03: final review replayed, old view against new (user: "keep going")

- `run/bench/review-replay/` (own small crate in `harness/`, `jobs.py`, `run.sh` under the guard, `analyze.py`, `judge.py`). 14:31-15:01, model stopped. GPU 102 C junction and memory, at least 81 GiB free. No build during the run, no git, project code untouched.
- 46 saved projects: 28 whose last review reported a requirement uncovered, 18 of session 10 with two planted requirements each. 128 reviews, no error.
- Planted: 36/36 reported by both views (40/40 over all answers). Others, first answer: 14 old, 9 new where the views differ; 17 and 17 where identical.
- Consistent differences (3/3 vs 0/3), both false gaps by hand, both gone: `todo` "no such task" asserted on its own line; `patchkit` "warnings empty". The rest is chance (identical input: 3/3 vs 1/3 seen).
- Still false in both: a test's input on a `let` line (`assert!(result.is_err())`). Untested behaviour is still reported (reviewer sees no bodies).
- Median answer 14.2 s (old 13.5). Whole test files over 631 saved projects: median 5.4 KB, p90 10.5 KB, max 30.6 KB; 630 within 24 KB.
- Docs updated; copy from before in `run/bench/review-replay/docs-before/`. Proposed: show the review whole test files within a budget, then replay.

## 2026-11-30 16:11: final review reads whole test files; second replay (user: "yes")

- `repo::review_tests`: files under `tests/` whole, comments out, 24 KB; over that, newest whole and the rest by assertions. Used by the checklist review.
- Replay `run/bench/review-replay-2/` (old side = source before the change, in `old-src/`), 15:21-16:07, model stopped, 164 reviews. GPU 104 C junction, 102 C memory, at least 82 GiB free. No build during the run.
- Wholly missing planted: 36/36 both. Half-met planted, first answer reported: 28 assertions, 29 whole. Own gaps, 28 projects: 31 vs 28, 26 with the fix below.
- Consistent (3/3 vs 0/3): two false gaps of one `tinycsv` gone (`let result = ...`); `calc` "unary minus and unary plus" now accepted (a loss).
- Fault of mine found by the replay: evidence was looked up in the assertions only, so quoted `let` lines were rejected (7 answers). Fixed: looked up in the shown test text (pipeline test, fails without the fix). Effect recomputed from the replies, not asked again.
- Half-met requirements pass in 7-8 of 36 either way: noted as open.
- cargo fmt, clippy clean; 160 unit + 37 pipeline tests, 1 git test ignored. Release 1d151d9a376579c4. Backup from before: `run/backup-2026-11-30-before-whole-tests`. No git.

## 2026-11-30 17:25: final review asks evidence for every part; third replay (user: "keep going")

- `finalize.rs`: answer is now `requirement`, `shown_by`, `unshown`, `verdict`, covered only if every part has evidence. The old answer was written `covered`, `evidence`, `requirement`: serde_json sorts schema keys, and the model writes them in that order, so the verdict came first. Test for the order. cargo fmt, clippy clean; 161 unit + 37 pipeline tests, 1 git test ignored. Release d7a273429d8626f8. Backup from before: `run/backup-2026-11-30-before-parts`.
- Replay `run/bench/review-replay-3/` (old side = build 1d151d9a, in `old-src/`), 16:17-17:20 (I had estimated 45 min), model stopped, 176 reviews, 1 unreadable (old side). GPU 106 C junction, 102 C memory. No build during the run.
- Half-met planted reported, first answer: 30 -> 34 of 36 (all answers 61/74 -> 73/76). Wholly missing: 36 -> 36 (74/74 -> 75/76; the miss cites the real runs).
- Own gaps, 28 projects, first answer: 33 -> 40. By hand: mostly right under the new rule; stricter than called for: `todo` usage message, `markdown` escaping order. Three kinds of false gaps gone.
- Median answer 19.4 -> 24.2 s.
- Found: `evidence_is_real` accepts any evidence with one 3-letter word occurring anywhere in outline or tests (rejected 0/1468 and 3/1612 non-empty). Not changed.
- Same key order, not changed: `rederive.rs` (off by default) writes value/decision before `working`; the dispute answer in `run.rs` writes `corrected_behaviors` before `reason` and `test_is_wrong`.
- Docs updated. No git. **No full session with this build.**

## 2026-11-30 19:50: session 11, the stricter final review (user: "yes")

- `run/bench/session-11/`, one round of 18, shipped settings, release d7a273429d8626f8, 18:10-19:50, model stopped. GPU 102 C junction, 100 C memory, at least 79 GiB free. No build during the run, no git.
- 15/18 (main 13/13, extra 2/3, existing 0/2). Failures: `ledger` flagged (probe, exact line), `olist` flagged (overflow only; the nested-list numbering unnamed), `patchkit` plain `done`.
- `patchkit`: edit blocks applied to the old file, as in session 10. Review accepted "report what apply would do without writing anything" on the writes-nothing test only: the half-met weakness, in a real run.
- Passing: 10 `done`, 5 flagged: calc, matrix, markdown real; inventory ambiguity; intervals wrong (mixed test expects wrong gaps, judge agreed).
- Mixed: 5 listed (1 real, 3 ambiguity, 1 wrong), 7 rejected rightly, 3 own fault. Cumulative 37 listed: 23 real, 11 ambiguity, 1 open, 2 wrong. 21.3 min, median 66 s.
- Review: 19 reviews, gaps only on `hello` (program output tested via the function only; follow-up added a CLI test). Mean 19 s (session 10: 13 s). `replan-failed` did not come up.
- 5.5 min a task (session 10: 4.3): 134 s of +1366 s is the review; 81 coder calls vs 65, 50 steps vs 42, same tok/s. No cause known.
- Docs updated (copy from before: `run/backup-2026-11-30-before-session11-docs`). No code changed.

## 2026-11-30 20:31: a stricter evidence check, tried on saved answers (user: "yes, go on")

- `finalize::evidence_is_real`: evidence must quote a line of the tests or the outline (spacing and closing commas aside; a bare opening does not count), name a test or a file holding tests, or name a declared item written as code. A quoted assertion that is not there does not count, nor the names it calls. Before: any 3-letter word anywhere.
- Changed my own pipeline test `a_line_of_a_test_file_counts...`: its evidence was one word, now the quoted line.
- Offline, no model: `run/bench/evidence-check/` (harness + analyze.py). Covered answers with evidence: replays 2/3 (4330): old rejects 0, new 4 (all right by hand: 3 cite the real runs of `hello`, 1 "all tests pass"). Session 11 (268): 0 and 0. Sessions 8-10 (778, older view): 0 and 25 (assertions not in the tests as written). Against another task's project (5376): old rejects 6%, new 96%.
- First two versions were wrong and the corpus showed it: closing commas of multi-line asserts and test file names were rejected; a bare `assert_eq!(` was accepted anywhere.
- cargo fmt, clippy clean; 161 unit + 37 pipeline tests, 1 git test ignored. Release bfc7fae7c6598147. Backup from before: `run/backup-2026-11-30-before-evidence`. No git, no GPU. **Not in a session.**

## 2026-11-30 21:35: review splits requirements into parts; fourth replay (user: "yes, go on")

- `finalize.rs`: per requirement `separate_parts` of `part`, `quote`, `shows`; covered only if every part is shown by evidence that is there (`finalize::covered`). cargo fmt, clippy clean; 161 unit + 38 pipeline tests, 1 git test ignored. Release 7bc13891f2eec111. Before it: `run/backup-2026-11-30-before-split` (= build bfc7fae7c6598147).
- Replay `run/bench/review-replay-4/` 20:35-21:31 (I had said about 90 min), model stopped, 118 answers, none unreadable. GPU 102 C junction, 100 C memory, at least 78 GiB free. No build during the run. Old side: replay 3's answers re-judged with today's check, asked anew where too few.
- Planted missing 108/108 both; half-met 106/108 -> 108/108: saturated, no gain could show (should have been seen before running it).
- Session-11 `patchkit` half-met requirement: passes 3/3 in both.
- Own gaps first answer: 40 -> 41 (28 projects), 4 -> 11 (18 planted). 14 upward differences by hand: 1 right, 6 over-strict (`calc` "descriptive message"), 7 wrong; one right gap lost. Median 23.8 -> 29.0 s.
- Found a fault of the evidence check of this evening: a source file named alone (`src/tokenizer.rs`) is rejected, wrong for "separate module" requirements (0 of 1473 in replay 3's answers, 4 parts here). Not changed yet.
- Found a counting fault in replays 2 and 3 (`wordfreq` half matched to a similar own requirement): half-met first answer was 29/31 and 31/35, not 28/29 and 30/34. Docs corrected.
- Recommended: revert the split, let a bare source file count. **Waiting for the user. The source and release hold the split.** No git.

## 2026-11-30 22:24: split taken out; a source file named alone counts (user: "yes, go on")

- `src/finalize.rs` and `tests/pipeline.rs` restored from `run/backup-2026-11-30-before-split` (nothing else differed); the split version is kept in `run/backup-2026-11-30-with-split`.
- `evidence_is_real`: evidence that is nothing but the path of a source file the outline lists is real (test).
- cargo fmt, clippy clean; 161 unit + 37 pipeline tests, 1 git test ignored. Release f57ab4a6de4696de. No GPU, no git.
- Evidence check measured again (`run/bench/evidence-check/results-f57a.jsonl`): no decision changed, other-project evidence rejected 5175 of 5376 as before.
- **No session with this release.**

## 2026-11-30 (late): why the feature tests missed `patchkit` (user: "look through the saved runs")

- No model, no code changed. `run/bench/patchkit-miss/` (run.py, results.txt): 9 saved test files of the stage run against the projects of sessions 3, 10, 11, all in bubblewrap.
- Session 11's own file: no test with two blocks on one file; 3 of 10 lost to directories never made.
- Session 11's fault is narrower than 3's and 10's: blocks are searched in the original file. Independent blocks work; only a chained pair fails. No saved file of the stage has a chained pair: 0 of 9 expose it.
- Sessions 3 and 10 (later block overwrites): 4 of 8 compiling files expose it (one file does not compile against other projects).
- The early trial (older prompt) on the faulty session-3 project: 2 of 9 runs exposed it, 1 more tried and broke on a directory, 2 used whole-file blocks, which cannot show it.
- By-product: session 11's `preview` also reports warnings for a NEW file under `tests/` (the task: only existing ones); the hidden check does not try it, 3 saved files do.
- Roadmap row added. No git.

## 2026-12-01 10:15: two rules for the writer of the feature tests (user: "keep going, then")

- `src/mixed.rs` SYSTEM: where one call takes several items, one test uses items that depend on each other; files are written through a helper that makes their directories. cargo fmt, clippy clean; 161 unit + 37 pipeline tests, 1 git test ignored. Release 11ad60fd50564144. Before it: `run/backup-2026-12-01-before-mix-rules`.
- Run `run/bench/mix-rules/` 08:59-10:11 (I had said about 40 min, then about an hour), 42 runs old vs new, model stopped. GPU 101 C junction, 100 C memory. No build during the run.
- Cross run of the 19 patchkit test files against 5 projects, bubblewrap (`cross.py`, `cross.jsonl`, `results.txt`): per 10 files asked, exposes the s3/s10 fault 7 -> 9, the s11 fault 2 -> 8; own-file failures 16/100 -> 0/88; real fault listed in own run on faulty projects 3/6 -> 6/6; listed on passing projects 0 both; wrong tests 3 -> 7, all rejected; patchkit median 97 -> 183 s.
- Other 11 libraries: nothing listed on either side. Tests surviving 207 -> 187; one new file lost whole (closure type error in the directory helper), none of 179 earlier files was.
- Recommended: keep. No session with this release or the one before. No git.

## 2026-12-01 11:55: session 12 (user: "yes. go on")

- `run/bench/session-12/` 10:17-11:49, release 11ad60fd50564144, one round, settings and tasks of session 11, model stopped. GPU 103 C junction, 100 C memory, at least 91 GiB free. No build during it.
- 15/18 (13/13, 2/3, 0/2), 5.1 min a task (session 11: 5.5). All 3 failures flagged; `ledger` at the failing line (probe), `olist` only by the thin-guard warning, `patchkit` FAILED. 2/15 passing flagged (`calc` real; `matrix` real overflow plus a wrong feature-test listing).
- `patchkit`: wrong step test (removed 1, should be 2); coder's right fix filed under `src/edits.rs` three times; error did not say the lines are in the test file. 5 of 32 non-matching blocks over 724 runs are like this (3 runs). Before the final checks, so today's changes did not act.
- Review 273 answers, 3 true gaps, evidence check rejected nothing. Feature tests 138, 6 failed, 0 own faults, 1 listed (wrong), 5 rejected rightly.
- Proposed: name the right file in that error (no GPU). Not built. No git.

## 2026-12-01: a refused edit names the file its lines are in (user: "yes")

- `src/edits.rs`: SEARCH not found in its own file but once in exactly one other file of the step: the error says which. Still refused, nothing applied. New test. pipeline.md and roadmap updated.
- cargo fmt, clippy clean; 162 unit + 37 pipeline tests, 1 git test ignored. Release 630dc015ed87c2ff. Before it: `run/backup-2026-12-01-before-wrong-file`.
- Saved replies replayed through the new `apply` (scratchpad harness, logged test files, sources stubbed): hint on exactly the 5 misfiled blocks, each the running step's test file. Source-to-source misfiling cannot be checked from logs.
- Not run with the model. No git, no GPU.

## 2026-12-01: wrong feature-test reports against what the run showed (user: "yes")

- No model, no code changed. `run/bench/judge-values/` (collect.py, count.py, show.py, results.txt).
- 203 judged failures (141 in logs, 62 in the trial), 78 upheld, 8 wrongly. Upheld/wrong: both values 62/3 (of 146 judged), unwrap 10/3 (of 22), bare assert 4/2 (of 24), other 2/0 (of 11).
- The 14 rejected bare asserts in the logs read by hand: all wrong tests.
- One of the two wrong bare-assert reports had a cause fixed since (judge not shown `apply`). Recommended: no change. Roadmap row updated. No git.

## 2026-12-01: session 13, four rounds against the first sandboxed build (user: "run full evvaluation", "yes, we can go on with longer round, full comparison")

- `run/bench/session-13/` (12:18-22:45, model stopped; peak 104/102 C, >= 90 GiB free). Round 1 of the current build (630dc015ed87c2ff) alone, then `continue.sh` alternated it with session 2's build (a98f173daa685e75, its own config; the 11-28 morning build has no sandbox, so not used) for rounds 2-4 of both. No verify arm, no judge cases.
- Accepted: current 15, 15, 15, 15 = 60/72; older 16, 14, 15, 16 = 61/72. Minutes a task 5.0 vs 3.7. Differences only on `inventory` (0/4 vs 3/4, ambiguous), `patchkit` (4/4 vs 2/4), `intervals`.
- Current build's failures: 12, of which 7 flagged (`ledger`, `olist`), 5 plain `done` (`inventory` 4, `markdown` 1: requirement "nothing inside code is formatted" for inline code was missing from the review's list). 11 of 60 passing flagged. Wrong-file hint not seen.
- docs updated (evaluation.md, index.md). No code changed, no git.

## 2026-12-01: the `markdown` miss (user: "yes, go on")

- Correction to the entry above: the requirement "No inline formatting is applied to content inside backticks" was on the review's list; the review passed it on tests with plain `b` inside backticks (no markup characters in the input).
- `src/finalize.rs` CHECKLIST_SYSTEM: a "must NOT happen" requirement is shown only by an assertion whose input holds what would trigger it. Release 50d017b25a1bd9e4, 162 unit + 37 pipeline tests pass, fmt/clippy clean. Backup `run/backup-2026-12-01-before-negative-rule-src`. **Not run with the model**; no git.

## 2026-12-02: replay of the "must not" rule (user: "keep going")

- `run/bench/review-replay-5/` (09:12-10:03, model stopped): 72 saved runs of session 13's current build, reviewed with the old (backup src) and new instruction, 152 reviews, no errors. `markdown` backtick gap: 2/3 before, 3/3 after. New gaps 2 (`kvconf` true, `markdown` doubtful), gone 17 (mostly one noisy `markdown` answer; 3 true nesting gaps on failing `olist` r2 gone), one ask a job: noise. Kept; no further change. No git.

## 2026-12-02: the chat becomes a general assistant (user: "let's work on cli/tui ... more a chat assistant")

- Decisions asked first (user's answers): tool-using assistant; files in the directory edited freely, commands asked (sandboxed, short harmless list excepted); sessions in `<dir>/.artificer/`, notes in `<dir>/.artificer/notes.md` and `~/.config/artificer/notes.md`; `artificer` with no argument chats in $PWD, `--resume [id]`, `--continue`; nothing to resume -> a new chat.
- New `src/session.rs` (session JSONL files, notes as Markdown lists, `Places`), `src/assistant.rs` (steps as schema-constrained JSON with numbered fields so the tool comes first; tools list/read/search/write/edit/run/remember/build/reply; paths confined; run in the sandbox, refused without one, never git; 24 steps; old results dropped over 90k chars). `chat.rs`: `Submit::Turn` replaces the router (`classify`/ROUTER removed; `Intent` kept to start builds), `attach`/`turn_input`/`turn_done`/`new_session`, commands /new /sessions /memory /remember /forget /lessons. `chat_ui.rs`: assistant task, questions from it as Yes/No lists (`Picker::from_assistant`), `Start`/`choose_session`. `main.rs`: no command = chat, `-C`, `--continue/-c`, `--resume [ID]`, config search path.
- 188 unit + 3 CLI + 37 pipeline tests pass (new: scripted-model loop, stand-in server for the real client, sandbox test, sessions, notes, CLI parsing), fmt/clippy clean. Backup `run/backup-2026-12-02-before-assistant-src`. **Not run with the real model** (needs the GPU, on the user's word). Docs: chat.md rewritten, index, memory, roadmap. No git.

## 2026-12-02: the look of the chat and the dashboard (user: "update ui. utilize untitled ui patterns from forge")

- `forge-tui` (Untitled UI for the terminal) cannot be a dependency (it builds from the private registry), so its tokens are copied into `src/skin.rs` (`Skin`: theme, colour depth, badge/tag/kbd/hint chips, raised surface), with a test against `forge-shell/assets/tokens.css`. Env: `ARTIFICER_THEME`/`FORGE_THEME`, `ARTIFICER_PALETTE`/`FORGE_PALETTE`, `COLORFGBG`, `COLORTERM`, `NO_COLOR`.
- `chat_ui.rs` redrawn: page background, header with model-health badges (checked every 5 s off-thread), welcome card, your messages on a raised bar, agent paragraphs with code chips, assistant steps `▸`, headings as badges on rules, `✓ ✕ !` marks, `↓ N rows below` chip, status line with spinner and key chips, rounded input card with a hint, slash-command list under the input with Tab completion (`chat::COMMANDS`, tested against `/help` and the command handler). `chat_choice.rs`: `Picker::rows` returns semantic `PickRow`s, drawn as a warning/brand card. `tui.rs` (watch dashboard) restyled the same way.
- 199 unit + 3 CLI + 37 pipeline tests pass (screen tests render to a buffer: full colour, no colour, 256 colours, tiny sizes); pty smoke test: starts, truecolor, `/s` + Tab, Ctrl-D exits 0. fmt/clippy clean. Not looked at in a light terminal. No git.

## 2026-12-02: moved into forge (user: "move artificer to forge, as another cli service there, and integrate it fully")

- Decisions asked first (user's answers): copy the source into `forge/cli/artificer` and keep `/mnt/dev/artificer` (its 15 GB of `run/`, the benchmark data and the scripts' working directory stay there; nothing deleted); the full port onto the quench stack in one go.
- Source, tests, evals, scripts, configs and docs copied (docs to `forge/docs/cli/artificer/`). Workspace member through the `cli/*` glob; `[lints] workspace = true` (clippy all, pedantic, nursery, cargo denied; `unsafe` forbidden).
- Ported, each step green before the next: serde/serde_json/toml -> `quench-serde` (JSON/TOML values, derives; a schema's keys are sorted in `llm::sorted` before they are sent, because a `Map` keeps the written order and the stages rely on alphabetical order); reqwest -> `quench-client` transport (connect errors and timeouts are retried as before); clap -> `quench-args` (`--resume` alone is the empty name, `--only` is split by hand; `Option<Option<>>` and `value_delimiter` do not exist there); anyhow -> `quench_core::error` (`Context`, `bail!`, `ensure!`, `err!`); tempfile -> `quench_core::tmp::TempDir`; ratatui/crossterm -> `forge-tui` lines and widgets plus `quench-cli` raw mode and keys (`src/term.rs` paints changed rows only; `src/skin.rs` names the styles; the tokens are forge-tui's, no copy).
- Tests moved from 38 inline modules to `tests/unit/*_tests.rs` on `quench-test` (`#[quench_test::test]`, one `unit` binary, `harness = false`) and `tests/pipeline.rs`; items they reach became `pub`. `main.rs` keeps its 3 CLI tests (a binary's tests cannot sit outside). 193 + 37 + 3 tests pass.
- clippy `--all-targets` and `cargo fmt --check` clean under the workspace lints: mechanical fixes, scoped `#[allow]`s as the other tools have them (`too_many_lines` on 14 long functions, casts of sizes and counts, ledger guards), test-file allows in `tests/unit.rs` and `tests/pipeline.rs`.
- Looked at in a pseudo-terminal after the port: starts, truecolor, `/m` + Tab completes, input shows, Ctrl-D exits 0. Not run with the real model (the assistant has never been).
- Not done, asked for: registration in `forge-toolbox`'s list and in `.anvil/release.toml` (the second would publish the crate on the next release). `forge-shell` is the browser frame and its stylesheet: it has nothing for a terminal tool, `forge-tui` is the library for that.
- From now on the source to edit is `forge/cli/artificer`; `/mnt/dev/artificer/src` is the older copy.
- Registered 2026-12-02 (user: "yes, register it"): `forge-toolbox` list (`MONITORED_CRATES`, its docs) and `.anvil/release.toml` (the next release publishes `artificer`).
- Also in `.anvil/install.toml` (the user: 'so it's not registered in anvil install'), 2026-12-02.

## 2026-12-02: first real run, `warehouse files` fixed by artificer

- Task, ticket and decision: `/mnt/dev/artificer/TICKET-warehouse-cli-files.md`; nine attempts, records in `/mnt/dev/artificer/run/bench/warehouse-trial/` (sessions, task texts, driver, final diff, the crate before). Ninth attempt: the assistant edited five files of `cli/warehouse-cli` itself; I checked 60 tests, clippy, fmt, the untouched crates/docker/admin code, `--help`, no git; docs written by me (`commands-files.md`, `index.md`, `recipes.md`).
- Changes to artificer made on the way (all in the forge copy, tests added, released as 0.1.3 by the owner): `[assistant]` limits in the config (`max_steps`, `result_chars`, `budget_chars`, `explore_steps`); the default global config written on the first run; prompt rules (no re-reading, act, `build` for several files); streamed completions (30 s response-head limit of `quench-proto`); a chat in a Cargo project is about it. Also `.anvil/install.toml`, `.anvil/release.toml`, the toolbox list.
- Open: the pipeline's plan for a coupled change (see `docs/cli/artificer/chat.md#the-first-real-run`, item 5); the quench client cannot set its response-head timeout; `models::bench` still reads a whole answer in one piece (30 s).

## 2026-12-02: the small fixes, quench-client, and the old checkout removed

- On the owner's word ("do the small fixes, 4-7. /mnt/dev/artificer can be removed. update quench-client as well"): `explore_steps` documented; `models bench` streams (and `llm::whole_reply` is public, carrying the server's `timings`); the echo of `y`/`n` after a question is left out (`chat_ui::without_echo`); the status line counts the tokens of the answer that is arriving (`llm::streamed_tokens`, `Screen::tokens`). 204 unit, 37 pipeline, 3 command-line tests; clippy and fmt clean.
- `quench-client` (in `quench/`, not released, version still 0.2.20): `transport::ClientBuilder::response_head_timeout(Duration)` for the 30 s that `quench-proto` gives a server to start its answer; test, docs (`api-transport.md`, `configuration.md`). artificer keeps its streamed answers; with the release it could ask for a longer head time instead.
- `/mnt/dev/artificer` (16 GB `run/` with the benchmark data, 11 GB shared build directory, 3.4 GB `target/`, an empty-history `.git`, the older `src/`) removed after: source, tests, evals, scripts and docs were all in forge; the trial's task texts, sessions, final diff and driver went to `forge/plans/artificer-warehouse-trial/`; the shared build directory of the configs is now `~/.cache/artificer/target` (the shipped configs and the global `~/.config/artificer/artificer.toml`). Not kept: the raw runs behind the benchmark numbers in `evaluation.md`, the 20 backups of the source, `projects/` (outputs of example runs).

## 2026-12-02: forge on the released quench crates

- `cargo upgrade` of the twelve quench crates that had newer releases (quench-client 0.2.21, auth 0.4.22, ui 0.1.9, ui-native 0.1.14, ui-web 0.1.13, fullstack 0.1.16, desktop-native 0.1.16, android-surface 0.1.14, k8s 0.1.9, pdf 0.1.7, starter 0.4.25, text 0.1.8); the lock file also moved two quench crates by dependency and eight third-party patch versions. `cargo check --workspace --all-targets` clean, `cargo test --workspace`: 6033 passed, 0 failed, 9 ignored (the conveyor tests that need `CONVEYOR_TEST_DATABASE_URL` skip themselves). No code change was needed.
- artificer sets `response_head_timeout` (quench-client 0.2.21) to its model timeout; the streamed answers stay for the token count.

## 2026-12-02: replan merge, assistant defaults, and the fourteenth session

- On the owner's decisions (1a with b, 2: three rounds from `forge/cli/artificer`, 3: edit directly, 64 steps, chains, 16 explore steps): `plan::merge_for_compile` / `Pipeline::merge_failed_step` (a step that gives up on a build error in a file a later step owns is merged with that step's owner, exempt from `max_step_lines`; log event `replan-merged`), the planner rule that a type change goes in one step with its users, the assistant prompt (edit directly, `build` for independent parts), `&&` chains of harmless commands, `max_steps` 64. Tests added (unit, one pipeline test); documented in `pipeline.md` and `chat.md`.
- `scripts/night.sh` adapted: binary from the workspace target directory, `base` arm optional (`BASE=DIR`), `ARMS` defaults to `new`.
- Real-model run of the coupled warehouse change on the original crate (pipeline, not chat): failed, 19 min, the merge did not apply: the worker needed to edit `tests/unit/files_api_tests.rs`, which no step owns, and the merge reads only the last failure text, by then not the compiler output (see `evaluation.md`; an earlier note here blamed tests of dropped routes, wrongly). The crate was restored to the fixed version afterwards (identical to the verified copy).
- Fourteenth session: 43/54, details in `evaluation.md`. Results were in `/tmp/runs/session-14` (tmpfs).
- Open: widen the merge: remember the last compiler output of a step, and take files named in it that no step owns (existing tests of the project) into the merged step. Not made, awaiting the owner. The guard on earlier tests stays as it is.

## 2026-12-03: the merge widened, workspace paths, two more rounds

- On the owner's yes (revised item 1): the merge reads the compiler output of every attempt of the failed step (`StepResult.build_errors`), takes files named in it that no step owns, and a failed test target (`--test name`) whose file exists; merges cost no replan. Found by seven real-model runs on the original `warehouse-cli` (logs in `/mnt/dev/artificer/runs/warehouse-feature*`; the first kept as `warehouse-feature`).
- **Workspace paths** were the common cause behind three failures: cargo prints `cli/tool/src/x.rs` for a crate in a workspace. `plan::project_relative` (merge), `failure_is_in_the_tests` (disputes of wrong planner-written tests never ran in workspace crates), the probe (panics in a workspace crate were not findings) and the fixer (assertions in tests) now cope. Tests added; 214 unit and 38 pipeline tests green, clippy and fmt clean.
- The warehouse change still does not pass through the pipeline (runs 6 and 7: the merge fires with the right files, the planner re-cuts after each failure, 13 steps). Open: a larger first step for a change over many files.
- `warehouse-cli` was replaced by the original for each run and put back from a saved copy; after the owner's release it holds version 0.2.1, identical to `target/package/warehouse-cli-0.2.1` (checked after every run). One slip: I replaced the crate once before reading that the diff showed the version bump; nothing was lost (the package held the manifest).
- Fifteenth session: 29/36, details in `evaluation.md`. Models stopped.

## 2026-12-03: the coupling check

- `plan_coupling` (default on, existing code only): after the coverage check the planner names the steps that cannot compile apart and `plan::merge_coupled` makes each group one step (event `plan-coupled`). Unit test, pipeline test, docs (`pipeline.md`, `configuration.md`).
- Run 8 on the original `warehouse-cli`: the check merged 3 steps into 1 as designed; the run still failed (45 min). A planner replan after a failure re-cut the change into three steps: the check does not run on replans. Open.
- `warehouse-cli` restored from the saved copy after the run (identical to the 0.2.1 package), model stopped, logs in `/mnt/dev/artificer/runs/warehouse-feature8` (copy pending).
