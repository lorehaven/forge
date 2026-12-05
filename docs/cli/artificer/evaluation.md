---
title: Evaluation
parent: artificer
grand_parent: Command-line tools
nav_order: 8
---

The eval set measures whether the pipeline, with a given pair of models and configuration, produces projects that do what the task says. Source: `src/eval.rs`, `src/cli.rs`, `evals/tasks/`. Every number on this page comes from runs on the dev host (one RX 7900 XTX, the models of [Models](models.md)) and is quoted from `run/eval/<label>/results.json`.

## Current results (2026-12-01)

Thirteen sessions; the first two compare builds, the [third](#third-session-the-new-defaults), [fourth](#fourth-session-probe-repair-and-number-filling), [fifth](#fifth-session-shorter-probes-and-the-command-line-fix), [sixth](#sixth-session-tests-of-features-together), [seventh](#seventh-session-the-fixes-of-2026-11-30), [eighth](#eighth-session-the-new-default-stage), [ninth](#ninth-session-the-test-writers-view-and-the-new-verdict), [tenth](#tenth-session-the-view-of-the-probe), [eleventh](#eleventh-session-the-stricter-final-review) and [twelfth](#twelfth-session-both-changes-after-the-eleventh) measure the changes made after them. The first two: on the single-model setup at 339 W, 2400 s per task, with the old and the new build in alternation. `base` is the build of 2026-11-28 morning; `new` has the fixes of the [Roadmap](roadmap.md) (sandbox on, library probe, fuller reports); `verify` is `new` with `verify_tests = true`. Between the sessions two faults of `new` were fixed: a probe that ran to the model's token limit, and added `&` counted as a changed expectation.

| Task set (accepted, mean minutes per task) | `base` | `new` | `verify` |
|---|---|---|---|
| main (13), first session, 2 rounds | 24/26, 3.7 | 24/26, 4.0 | 23/26, 4.5 |
| main, second session, 3 rounds (`verify` 2) | 37/39, 3.2 | 38/39, 3.5 | 24/26, 3.6 |
| extra (3), both sessions, 5 rounds | 9/15, 3.1 | 11/15, 5.0 | not run |
| existing code (2), both sessions, 5 rounds | 5/10, 7.0 | 6/10, 10.4 | not run |
| **all, both sessions** | **75/90, 3.7** | **79/90, 4.7** | 47/52, 4.1 (main only) |

* **Acceptance: `new` is no worse; the lead of four runs could be chance.** Per round of the main tasks `base` passed 12 or 13, `new` 12 or 13, `verify` 11 or 12.
* **`new` is slower**, on the extra tasks in both sessions (about 3 against 5 minutes). In the second session the probe is about half a minute of that per task; the rest goes with more coding attempts, for an unexplained reason. On the existing-code tasks the two were equal in the second session (7.5 minutes) and far apart in the first (6.3 and 14.8).
* **`verify_tests` bought nothing**: tests were changed less often (0.38 against 0.68 accepted changes per run of a main task) and fewer tasks passed. It stays off.
* **Often failing, on both builds:** `ledger` (`new` 1 of 5; the negation overflow of the smallest integer), `inventory` (2 of 5; the task is ambiguous), `olist` (2 of 5; a crash on extreme start numbers).
* **The sandbox** was on in every `new` and `verify` run; no log shows it refusing anything the task needed, and no run stopped over changed files.

What the runs said about themselves (`new`, both sessions, 90 runs): of 11 that failed the hidden check, 6 said plain `done`, 4 `done, check these` and 1 `FAILED`; of the 79 that passed, 38 said `done, check these`. The flag did not separate good from bad, mostly because every approved test change raised it. Replaying the rule adopted on 2026-11-29 (approved changes listed only, no memory findings) over the same runs gives: passing runs flagged 4 of 79, failing runs flagged 3 of 11 (all three on `olist`, by a general warning about thinly recorded old behaviour), plain `done` on 7 of the 11. The rule was chosen on this data, so these figures need a fresh session.

**Library probe.** First session: no probe in 11 of 53 library runs, up to 326 s. Second session: 65 of 70 probed, 4 probes did not compile and 1 was cut off, median about 10 s, longest 83 s. Four runs had findings: one stack overflow in `calc` (3000 chained minus signs or deep parentheses), three memory findings from the probe's own `fizzbuzz_up_to(u32::MAX)`, no longer reported.

**Judge on the 23 fixed cases**, three rounds each:

| Variant | Right per round | To accept | To refuse | Seconds per case |
|---|---|---|---|---|
| one ruling | 16, 14, 14 | 22/39 | 22/30 | 7.7 |
| majority of three | 17, 16, 14 | 24/39 | 23/30 | 14.8 |
| second look with thinking (default since 2026-11-29) | 19, 18, 20 | 38/39 | 19/30 | 21.6 |

Results are in `run/bench/session-next/` and `run/bench/session-2/` (each with `SUMMARY.md`).

### Third session: the new defaults

2026-11-29, 09:39 to 12:15, the build with the second look on, approved test changes no longer flagging, and the probe's rules on extreme values and old lines; two rounds of all 18 tasks, no old build beside it (`run/bench/session-3/`).

| Task set | Accepted | Mean minutes per task | The same build line in the first two sessions |
|---|---|---|---|
| main (13) | 25/26 | 3.4 | 62/65 |
| extra (3) | 4/6 | 5.0 | 11/15, 5.0 |
| existing code (2) | 1/4 | 9.4 | 6/10, 10.4 |
| **all** | **30/36** | **4.3** | 79/90, 4.7 |

No old build ran that day, and differences of this size are within chance.

* **Verdicts.** Of the 6 runs that failed the hidden check, 4 said `done, check these` and 2 plain `done`. Of the 30 that passed, 25 said plain `done`, 4 `done, check these` and 1 `finished with 3 open issues`.
* **Flags on failures.** Both `ledger` runs: the probe found the very line the hidden check failed on. Both `olist` runs: only the general warning about thinly recorded old behaviour; in one the probe could not run, in the other it found nothing (that run's faults were not crashes).
* **Plain `done` on failures.** `inventory` (the ambiguous task) and `patchkit` (wrong behaviour, not a crash; its probe did not compile).
* **Flags on passing runs.** Four are crashes the probe found, all on extreme input: `matrix` (`new(usize::MAX, 2, ..)` overflows `rows * cols`), `calc` (stack overflow), `intervals` twice (the largest number plus one). The fifth, `todo`, is false: a case of the final review expected the usage message on stdout, the task says stderr.
* **The probe got worse at running.** 22 of 32 library runs probed, against 44 of 48 for this build line in the second session. Of the 20 rejected tries, 9 ran into the 4096-token limit and 11 did not compile: 7 wrong types or missing items, 1 integer literal out of range, 1 test name used twice, 2 files that stop inside a string (`roman`, no length limit reported; cause not known). Probes grew from a median of about 74 lines to 183, past the 180 they are told to keep to in 12 of 22, and the step took a median 57 s against about 12 s.
* **The second look never ran**, judging by the times: all 14 changes of expected values were approved in 3 to 6 s each. Its effect on whole tasks is still unmeasured.
* GPU peak 103 °C junction, 102 °C memory; at least 81 GiB of memory free.

### Fourth session: probe repair and number filling

2026-11-29, 12:49 to 15:29, the third session's build plus leaving broken tests out of the probe and filling in the other large numbers; again two rounds of all 18 tasks without an old build (`run/bench/session-4/`).

| Task set | Accepted | Mean minutes per task | Third session |
|---|---|---|---|
| main (13) | 25/26 | 3.7 | 25/26, 3.4 |
| extra (3) | 4/6 | 3.7 | 4/6, 5.0 |
| existing code (2) | 2/4 | 10.2 | 1/4, 9.4 |
| **all** | **31/36** | **4.4** | 30/36, 4.3 |

* **Verdicts.** Of the 5 runs that failed the hidden check, 4 said `done, check these` and 1 plain `done` (`inventory`, the ambiguous task). Of the 31 that passed, 23 said plain `done`, 5 `done, check these` and 3 `finished with 1 open issue`.
* **Flags on failures.** In all four the probe named the very line the hidden check failed on: both `ledger` runs and both `olist` runs.
* **Flags on passing runs: 4 real, 3 false, 1 general.** Real: `markdown` panics on input with a NUL character, `calc` overflows the stack on 5000 nested parentheses (on a test thread), `intervals` overflows on the largest number, `matrix` never finishes the determinant of a 50×50 matrix (it expands by cofactors, which the task names as one way). False: all from the final review (below). General: a `patchkit` run could record no test of earlier behaviour.
* **The command-line check is at fault in the false flags.** Two complaints on `todo` said a finished task or an added task was lost between runs. The program was right: an example run lists input files, these are written before it, and the model listed the program's own `todo.txt`, replacing what earlier runs had stored (the file left behind has lines the program cannot write). Both runs then planned a repair of a fault that did not exist. A third expected the usage message on stdout where the task says stderr: an example could only expect text on stdout. Both causes were [fixed after the session](roadmap.md#9-the-command-line-check-raises-false-alarms). The remaining false flag called a rule of `tinycsv` untested that a test covers.
* **It is not new.** Of 65 recorded runs with this check, 32 had a complaint. Among the messages, 31 look like state lost between runs and 19 expect on stdout what belongs on stderr; only those of this session were traced to the cause.
* **The probe ran in all 32 library runs** (third session 22), 19 whole and 13 in part: 8 were cut off at the length limit, 5 lost broken tests. The two `patchkit` probes ran only 1 and 2 tests. The step took a median 23.5 s (third session 57), at most 163 s.
* **Filling in numbers added 28 tests in 8 libraries and found nothing**: both `olist` crashes were found with numbers the model had chosen itself.
* **A probe that hangs reports only the hang** (`matrix`): crashes its other tests ran into are discarded with the output.
* **The second look was not needed**: no change of expected values was refused.
* GPU peak 103 °C junction, 102 °C memory; at least 81 GiB of memory free.

### Fifth session: shorter probes and the command-line fix

2026-11-29, 17:08 to 19:45, the fourth session's build plus the [fix of the command-line check](roadmap.md#9-the-command-line-check-raises-false-alarms), a probe that keeps its findings when it is stopped, and rules for shorter probes; the same two rounds of 18 tasks, settings and task files (`run/bench/session-5/`).

| Task set | Accepted | Mean minutes per task | Fourth session |
|---|---|---|---|
| main (13) | 23/26 | 3.0 | 25/26, 3.7 |
| extra (3) | 3/6 | 4.8 | 4/6, 3.7 |
| existing code (2) | 1/4 | 12.2 | 2/4, 10.2 |
| **all** | **27/36** | **4.3** | 31/36, 4.4 |

* **Fewest accepted of any session, and not by the changes.** All 9 failures are libraries, and what changed since the fourth session acts after a library's code is written or on programs only. `ledger` and `olist` failed twice each, as usual; `inventory` twice (once in the fourth); `markdown` (inline formatting loses text), `intervals` (a parsed list comes back unsorted) and `patchkit` (a step never passed) once each.
* **Verdicts.** Of the 9 failed runs 6 said `done, check these`, 1 `FAILED` and 2 plain `done` (`markdown`, and one `inventory`). All 27 passing runs said plain `done`.
* **Flags on failures.** Four (`ledger`, `olist`) name the line the hidden check failed on. One `inventory` warning is about a refused test change in the step at fault, without naming the fault; the `intervals` one is a real overflow, not what the hidden check found.
* **Command-line check:** 4 checks, no complaint, no repair. In one `todo` run the model again listed `todo.txt` as an input file of five examples.
* **Probe** in all 31 library runs that reached it: 18 whole (fourth session: 18 of 32), 6 cut off (8), 5 with broken tests left out (5), 2 ended early on a failed allocation (1). Of the 6 cut off, 3 typed out a string thousands of characters long (a huge number in `calc` twice, quotes in `tinycsv`), 1 wrote 118 near-identical tests against the limit of 30, 2 were only long. Both `patchkit` figures stayed thin (2 tests ran). Median 26 s, longest 84 s (fourth, counted the same way: 23.5 and 163). Filled-in numbers added 40 tests in 8 libraries and found nothing. No probe had to be stopped.
* **Three real faults in passing runs went unflagged.** The fourth session's probes, offered through a stand-in model to this session's libraries (62 runs), found in passing ones a stack overflow on deeply nested input in both `calc` projects and a determinant that never finishes at 20×20 in one `matrix` project. The session's own probes nested 6 and 50 deep and stopped at a 6×6 determinant. The replay found no other new place in a passing library. How deep and how large is the model's choice, and in earlier checks it differed from try to try.
* **The second look** ran for what seems to be the first time in a session: 1 of 28 changes of expected values was refused, after 51 s against a median 5, and stayed refused.
* GPU peak 103 °C junction, 102 °C memory; at least 85 GiB of memory free.

### Sixth session: tests of features together

2026-11-30, 01:57 to 05:17, the fifth session's build plus the probe's rules for deep and large input, the rerun after a stack overflow, and [tests of features together](pipeline.md#tests-of-features-together) switched on (`mixed_tests = true`, off by default at the time); the same two rounds of 18 tasks (`run/bench/session-6/`).

| Task set | Accepted | Mean minutes per task | Fifth session |
|---|---|---|---|
| main (13) | 25/26 | 4.5 | 23/26, 3.0 |
| extra (3) | 4/6 | 4.4 | 3/6, 4.8 |
| existing code (2) | 2/4 | 14.2 | 1/4, 12.2 |
| **all** | **31/36** | **5.6** | 27/36, 4.3 |

* **Acceptance is within the range of earlier sessions** (30, 31 and 27); the new stage cannot change it, as it only reports.
* **The new stage** ran in all 32 library runs, and each time the tests that compiled ran to the end. It took a median 58 s, at most 261, 44 minutes in all: without it the mean task would have taken 3.9 minutes.
* **21 of its tests failed.** The second look listed 6 and rejected 15. Each was then read by hand against the task and, where there is one for the case, the hidden check:

| | Listed | Rejected |
|---|---|---|
| the library is at fault | 5 | 0 |
| the test is wrong | 0 | 13 |
| the task allows both | 1 | 2 |

* **It named a major fault that nothing else had.** In one `olist` run, items of a nested list carried two markers (`1. 1. b`). The run's own tests passed, the probe looks for crashes only, and the run was flagged for something else. All 4 listed tests show the fault, and the hidden check fails on it too.
* **It found a fault in a run that passed the hidden check:** a `patchkit` gives warnings for a new file under `tests/`, which the task rules out (confirmed in the code: the file is struck off the list of new files before the list is consulted).
* **The `inventory` task allows two readings** (a renamed item leaves its old name behind at 0, or not at all), and the second look takes the first. It listed a test in a run that passed, and in the run that failed it rejected the one test that agreed with the hidden check.
* **Verdicts.** Of the 5 runs that failed the hidden check, 4 said `done, check these` and 1 plain `done` (that `inventory`). Of the 31 that passed, 26 said plain `done`, 4 `done, check these` and 1 `finished with 6 open issues`.
* **Flags on failures.** Both `ledger` and both `olist` runs: the probe named the line the hidden check failed on.
* **Flags on passing runs.** Three real faults found by the probe: `calc` overflows the stack on nested parentheses, `matrix` never finishes a 12×12 determinant, `intervals` overflows on the largest number. One accurate: six rules of `kvconf` have no test. One false: a `roman` run said the code had to meet an expected value that had in fact been changed later; [fixed afterwards](roadmap.md#8-smaller-defects-and-unverified-paths).
* **Probe** in 31 of 32 library runs (one did not compile): 5 cut off at the length limit, 1 test overflowed the stack and the rest ran. Median 24 s, longest 147.
* **Formatting was off in 26 of the 36 runs**, as in every session since 2026-11-28: the scaffold of a new project did not pass `cargo fmt --check`, so the run took the project for unformatted (`ledger` starts from unformatted code of its own). [Fixed afterwards](roadmap.md#8-smaller-defects-and-unverified-paths).
* GPU peak 103 °C junction, 102 °C memory; at least 86 GiB of memory free.

### Tests of features together on saved projects

2026-11-30, 05:26 to 07:04: [`artificer mix`](commands.md#mix) with the real model on **81 finished libraries of the third to fifth sessions** (`run/bench/mixed-replay/`): all 17 that had failed their hidden check and 64 that had passed it, one try each. None of these projects was used to choose the stage's prompts, but they are solutions of the same tasks as the trial's. A project took a median 56 s, at most 274. Of 784 tests that ran, 42 failed; each was judged by hand.

| | Listed | Rejected |
|---|---|---|
| the library is at fault | 9 | 1 |
| the test is wrong | 0 | 27 |
| the task allows both | 3 | 2 |

* **No plainly wrong test was listed**, here or in the sixth session (0 of 18 listed tests over 113 library runs); the 4 listed beside the 14 real faults all rest on the two readings of `inventory`. The trial had expected a wrong test in about 3 of 72 correct libraries.
* **Failed runs.** In 8 of the 17 the hidden check failed on behaviour. All 3 such `olist` runs had tests listed that show the fault (items losing their number or carrying two), 1 of 4 `inventory` runs had (the ambiguity), and an unsorted `intervals` list went unseen. The other 9 failed only on a crash on an extreme number (`ledger`, `olist`), which these tests do not look for; the probe does.
* **Passing runs.** Tests were listed in 2 of 64: an `inventory` (the ambiguity) and a `tinycsv` with a real fault that its hidden check misses: a comma at the very end of the input loses the last, empty field (`parse("a,")` gives one field).
* **One real fault was rejected**: a `markdown` that drops every line after a heading unless a blank line follows. The test that showed it expected something the second look read differently from the task; it noted that the library was wrong too, and rejected the test.
* GPU peak 102 °C junction and memory.

### The second question on rejected failures

A failure the second look rejects can still sit on a fault. A separate question about the library's result alone (is it wrong although the test is too?) was built, put to all 45 rejected failures of the sixth session and the replay above, with the real model, once each (2026-11-30, `run/bench/result-replay/`; median 32 s a question), and **removed** after this result.

| The 45 rejected failures, judged by hand | Listed by the question |
|---|---|
| test wrong, library right (40) | 1 |
| the task allows both, `inventory` (4) | 1 |
| real fault of the library (1) | 0 |

* The wrong listing is a `median` test with three assertions: the first expected a wrong mean and failed, and the question took the returned value for the median's.
* The real fault (`markdown` drops every line after a heading) was not listed: the answer held that the task leaves the input open.
* One pass, so a second could differ. GPU junction and memory temperature peaked at 100 C.

### Seventh session: the fixes of 2026-11-30

One round (18 runs) on the shipped settings, tests of features together off, on the build with the fixes made after the sixth session (2026-11-30 07:06 to 08:27, `run/bench/session-7/`). It was run to see those fixes in real runs; one round says nothing about the acceptance rate.

| | main | extra | existing | all |
|---|---|---|---|---|
| accepted | 13/13 | 2/3 | 1/2 | **16/18** |
| minutes a task | 2.8 | 4.1 | 15.8 | 4.5 |

* **Failures**: `ledger` said `done, check these`, the probe naming the line the hidden check failed on; `olist` said `FAILED`. No failed run reported plain `done`.
* **Passing runs**: 13 plain `done`; `calc` and `intervals` flagged for real crashes at the edges; `kvconf` said `finished with 4 open issues`, all four **false**: one requirement had a test of its own (`split_at_first_equals`), the other three are derives and a public field that the code has and the tests use without an assertion. The reviewer's reply is not logged, so why it said so is not known.
* **Formatting**: 16 of 18 projects are `cargo fmt` clean (sixth session: 16 of 36). The two others are `ledger`, whose starting code is not formatted so nothing is, and `patchkit`, where the file of [tests of earlier behaviour](pipeline.md) was left unformatted ([Roadmap](roadmap.md#8-smaller-defects-and-unverified-paths)). No new-project run had an edit that did not apply.
* **Not exercised**: the model sent no empty edit block and the judge refused no change, so the other two fixes did not come up.

GPU junction temperature peaked at 104 C, memory at 102 C; at least 85 GiB of memory stayed free.

### Eighth session: the new default stage

One round (18 runs) on the shipped settings, tests of features together now on by default, on the build with the fixes made after the seventh session (2026-11-30 09:36 to 11:00, `run/bench/session-8/`). One round says nothing about the acceptance rate.

| | main | extra | existing | all |
|---|---|---|---|---|
| accepted | 12/13 | 2/3 | 0/2 | **14/18** |
| minutes a task | 3.8 | 5.7 | 8.9 | 4.7 |

* **Failures**: `ledger` and `olist` said `done, check these`, the probe naming the line the hidden check failed on in both. `inventory` (the ambiguity) and `patchkit` said plain `done`.
* **Passing runs**: 9 plain `done`; 4 flagged for real faults at the edges (`calc` overflows the stack, `wordfreq` panics on a non-ASCII character, which its hidden check misses, `matrix` is still busy with a 13×13 determinant after a minute, `intervals` overflows); `tinycsv` said `finished with 1 open issue`, rightly in that no test has text after a closing quote (the code handles it).
* **Tests of features together**: 17 failed in 16 library runs. The second look listed 7 (`wordfreq` 1, `patchkit` 6) and rejected 6; read by hand, **all 7 listed show real faults and all 6 rejected are wrong tests**. The other 4, all `patchkit`, got no second look: 2 broke on their own file handling, 2 show real faults. With the [sixth session](#sixth-session-tests-of-features-together) and the [saved projects](#tests-of-features-together-on-saved-projects) that makes 25 listed tests: 21 real faults, 4 on the `inventory` ambiguity, none plainly wrong. The stage took a median 58 s, at most 403 (`patchkit`), 23.5 minutes in all: without it the mean task would have taken 3.3 minutes.
* **`patchkit` failed with six listed tests and a plain `done`.** The test writer was shown the project's old code only up to half of `context_bytes`, and for the step that adds `preview` the file that step changes did not fit: another named file came first. Its tests built the public struct `Edit` with a field that does not exist; the coder added the field, made `preview` take the new content from that field alone and adapted an earlier step's test. The build and the run's own tests passed ([Roadmap](roadmap.md#7-existing-and-larger-projects)). The listed tests show the broken `preview`; the stage reports only, so the verdict stayed.
* **A false coverage gap, with its cause.** In `lru` the final review called the bounds of the key type uncovered. They stood in a `where` clause, which the code outline shown to the reviewer leaves out. The run added a step that left the code as it was (63 s) and then passed the review.
* **Formatting**: 17 of 18 projects are `cargo fmt` clean, the other being `ledger`, whose starting code is not formatted. Of the six files of tests of earlier behaviour five are formatted; the sixth is `ledger`'s.
* **Tests of earlier behaviour**: every one removed (4 of 12 in `median`, 9 of 12 in `olist`, 2 of 10 in `ledger`) was named by the planner as changed by the task. No such file failed to compile, so leaving out broken tests was not exercised.
* A probe was stopped at its time limit (`matrix`); it kept its findings and named the slow tests.

GPU junction temperature peaked at 103 C, memory at 102 C; at least 82 GiB of memory stayed free.

### Ninth session: the test writer's view and the new verdict

One round (18 runs) on the shipped settings, on the build with the four changes made after the eighth session (2026-11-30 11:19 to 12:47, `run/bench/session-9/`). One round says nothing about the acceptance rate.

| | main | extra | existing | all |
|---|---|---|---|---|
| accepted | 12/13 | 2/3 | 2/2 | **16/18** |
| minutes a task | 3.9 | 4.0 | 12.3 | 4.8 |

* **Failures**: `markdown` said plain `done`: it formats `*text*` inside inline code. No test put markup inside a code span, and the final review named a heading with a plain code span as evidence that nothing inside code is formatted. `kvconf` ended in planning, nothing built: no usable plan in three attempts, the last one refused for a step titled "Add error handling and edge case tests" ([Roadmap](roadmap.md#8-smaller-defects-and-unverified-paths)).
* **Passing runs**: 10 plain `done`; 3 flagged for real faults at the edges (`calc` overflows the stack, `matrix` is still busy with a 15×15 determinant after a minute, `intervals` overflows); 3 flagged otherwise: `olist` for thin protection of old behaviour (3 tests kept) and one listed test of features together, `inventory` and `patchkit` as below.
* **The new verdict**: `inventory` and `patchkit` were flagged by listed tests of features together alone. Both had passed their hidden check, one list resting on the task's ambiguity, the other wrong. Neither failed run listed a test.
* **Tests of features together**: 10 failed in 15 library runs, 6 listed and 4 rejected, read by hand. Listed: 4 on the `inventory` ambiguity; 1 on a point the task leaves open (`olist`: is `start="0"` invalid?); **1 wrong** (`patchkit`: it expects an error for a block naming a missing file, which `apply` creates). All 4 rejections were right. With the sessions before, 31 listed tests: 21 real faults, 8 on the `inventory` ambiguity, 1 open, 1 wrong. The stage took a median 56 s, at most 324 (`inventory`), 21.9 minutes in all.
* **`patchkit` passed** (15.8 min). No step test and no build failed on a field of a struct; one run, so the effect of the [test writer's new view](roadmap.md#7-existing-and-larger-projects) on how often it passes is not known. An earlier step's expected path was corrected by a later step and logged as `earlier-tests-edited`.
* **The same omission in two other places.** On `patchkit` the probe was still not shown `src/edits.rs`, nor the tests of features together its old code: it comes after a 29 kB file and does not fit. The probe invented a field, and 2 of its 30 tests ran; the wrong listed test argued from the module's description, not from `apply` ([Roadmap](roadmap.md#7-existing-and-larger-projects), fixed after this session).
* **Final review**: its one gap was real (`todo add` exited with an error; a repair step fixed it). No requirement was falsely called uncovered; in `lru` the evidence cited the `where` clause.
* **Formatting**: every built project is `cargo fmt` clean except `ledger`, whose starting code is not formatted.
* **Tests of earlier behaviour**: every one removed (`median` 5 of 12, `olist` 9 of 12, `ledger` 2 of 12) was named as changed by the task. The first `patchkit` file called a function the task had yet to add; the second attempt gave 10 tests.

GPU junction temperature peaked at 103 C, memory at 102 C; at least 81 GiB of memory stayed free.

### Tenth session: the view of the probe

One round (18 runs) on the shipped settings, on the build with the two changes made after the ninth session (2026-11-30 12:59 to 14:17, `run/bench/session-10/`). One round says nothing about the acceptance rate.

| | main | extra | existing | all |
|---|---|---|---|---|
| accepted | 12/13 | 2/3 | 0/2 | **14/18** |
| minutes a task | 3.7 | 5.9 | 5.4 | 4.3 |

* **Failures**, 3 of 4 flagged: `ledger` and `olist` crash on extreme numbers, each named by the probe at the line the hidden check failed on. `patchkit` applies each edit block to the old file, so two blocks for one file lose the first: a [listed test of features together](pipeline.md#tests-of-features-together) shows exactly that; the verdict, `finished with 2 open issues`, came from two coverage gaps that were not the fault. `inventory` said plain `done` (the known ambiguity). None of the four can come from the two changes: one acts after the code is built, the other did not come up.
* **Passing runs**: 13 plain `done`; `calc` flagged for a real fault (the stack overflows on deep nesting).
* **The probe's view** ([Roadmap](roadmap.md#7-existing-and-larger-projects)): on `patchkit` all 30 probe tests compiled and ran, 2 in the ninth session. One run.
* **Tests of features together**: 5 failed on their own expectation in 16 library runs: 1 listed (the `patchkit` fault) and 4 rejected, all four rightly (read by hand); a sixth failed over its own file handling. With the sessions before, 32 listed tests: 22 real faults, 8 on the `inventory` ambiguity, 1 open, 1 wrong. Median 57 s, at most 150, 18.4 minutes in all.
* **The verdict on listed tests** did not come up: the one run with a listed test had open issues already.
* **Folding of plan steps about tests** did not come up: no plan was refused to the end.
* **Final review**: two gaps, both on `patchkit` and both about `warnings`, which the code fills as the task says and the hidden check accepted. One requirement ("empty for every other file") was tested, four times, on lines the review is not shown; the other was tried by no test, and the review sees no function bodies. The follow-up plan for the gaps failed, without a word in the log ([Roadmap](roadmap.md#8-smaller-defects-and-unverified-paths)).
* **Formatting**: every built project is `cargo fmt` clean except `ledger`, whose starting code is not formatted.

GPU junction temperature peaked at 104 C, memory at 102 C; at least 80 GiB of memory stayed free.

### Replay of the final review

The [final review](pipeline.md#final-review) alone, on 46 saved projects, with what it was shown of the tests before 2026-11-30 (the lines holding `assert`) and since (every assertion whole); everything else equal (2026-11-30 14:31 to 15:01, `run/bench/review-replay/`). The projects: the 28 saved runs whose last review had called a requirement uncovered, and the 18 of the tenth session, each given two requirements that nothing implements. Where the two answers differed, both were asked twice more.

| requirements reported uncovered, first answer | old view | new view |
|---|---|---|
| planted ones (36) | 36 | 36 |
| others, 23 projects where the two views differ | 14 | 9 |
| others, 23 projects where they are the same text | 17 | 17 |

* **Nothing planted was accepted** in any of 40 answers a view. The plants were whole features or rules that no code has; a requirement that is half met was not tried.
* **Two false gaps are gone**, each reported 3 of 3 times before and 0 of 3 since, and read by hand: a test of `todo` that holds `err.contains("no such task")` on a line of its own, and the four `warnings: vec![]` of the tenth session's `patchkit` (counted twice in the table, as it is in both groups of projects). No requirement was reported more often with the new view.
* **The rest of the difference is chance.** On identical input one requirement was reported 3 of 3 times by one side and 1 of 3 by the other, so a single differing answer means nothing.
* **False gaps remain, in both views**: a `tinycsv` has both reported behaviours tested, as `let result = parse(...)` followed by `assert!(result.is_err())`, and the assertion alone does not show what was parsed. Others read by hand are behaviour that no test tries and that only a function body shows (`kvconf` comments and `\r\n`, `patchkit` warnings for test files).

An answer took a median 14.2 s, 13.5 before. GPU junction and memory temperature peaked at 102 C.

### Second replay: the test files whole

The same 46 projects, the review shown every assertion (the build of the first replay) or the test files whole (2026-11-30 15:21 to 16:07, `run/bench/review-replay-2/`). Each of the 18 planted projects got two half-met requirements besides the two wholly missing ones, such as "`total_items` must return the sum of all quantities as a `u64`" of a method that returns a `u32`. Evidence was then looked up in the assertions alone, which rejected 7 answers of the new view that quoted another line of a test (`let _ = format!("{:?}", s);` for a derived `Debug`); since fixed, and the table counts them as covered (recomputed from the replies, not asked again).

| reported uncovered, first answer | assertions | whole files |
|---|---|---|
| wholly missing, planted (36) | 36 | 36 |
| half-met, planted (36) | 29 | 31 |
| the projects' own, 28 projects with an earlier gap | 31 | 26 |

* **Gained**: two behaviours of one `tinycsv`, tested through `let result = parse(...)`, went from reported 3 of 3 times to 0 of 3.
* **Lost**: two half-met requirements of `calc` were reported less often, one from 3 of 3 times to never: "unary minus and unary plus" was covered by an assertion on the minus. Over all answers for the half-met ones, where views differed and were asked again, 53 and 51 of 68 were reported: no clear difference beyond that project.
* **Half-met requirements often pass, in either view**: 7 and 5 of 36 first answers called one covered, on evidence for one half. This is the larger weakness.
* One answer of each view for one project called all 20 requirements uncovered, the planted ones contradicting its task; none of the 661 reviews recorded in real runs did so. One answer could not be read and counted as complete.

An answer took a median 18.9 s against 15.4. GPU junction temperature peaked at 104 C, memory at 102 C.

### Third replay: every part of a requirement

The same 46 projects and planted requirements, both sides shown the test files whole (2026-11-30 16:17 to 17:20, `run/bench/review-replay-3/`, 176 reviews). One side is the build of the second replay with its evidence lookup fixed. The other asks for evidence for every part of a requirement and has the answer written in a different order. Until then the model wrote `covered` first, then the evidence, then the requirement: the keys of an answer come in the order the schema sends them, which is that of their names. Now it writes the requirement, the evidence (`shown_by`), the parts it has none for (`unshown`) and then the `verdict`. Both changes were made at once, so the replay does not tell them apart.

| reported uncovered | before, first answer | now, first answer | before, all answers | now, all answers |
|---|---|---|---|---|
| wholly missing, planted (36) | 36 | 36 | 74 of 74 | 75 of 76 |
| half-met, planted (36) | 31 | 35 | 62 of 74 | 74 of 76 |
| the projects' own, 28 projects with an earlier gap | 33 | 40 | | |

* **Half-met requirements are reported more often.** Three went from at most once in three to three in three (`calc`: the position in an error message; `median`: `None` for an empty or all-NaN slice; `patchkit`: counting a repeated line). One was reported less often (`ledger`'s format of negative amounts, 3 of 3 to 1 of 3).
* **More of the projects' own gaps**, read by hand where the sides differ in two of three answers or more. Right by the new rule: inline formatting never tried in a list item (`markdown`), a section list never taken after a key outside any section (`kvconf`), and six requirements of one `todo` about what the program prints and how it exits, no test of which runs the program. Stricter than called for: a usage message tested as "something on stderr" (`todo`), and an order of two steps that the tests of both show together (`markdown`). One more was provoked by a planted requirement that contradicts the task.
* **False gaps gone**: a usage message tested for the word `usage`, a trimmed value that a test asserts (`kvconf`), and derives that the outline shows (`patchkit`).
* **The verdict follows the evidence**: of 1716 answers, none said uncovered without naming a missing part, and two said covered while naming one. In two replies the model wrote `,verdict true` into `unshown` before the verdict; harmless.
* **One miss**: a planted missing requirement of `hello` was accepted once, citing the real runs of the program, which had not tried it.
* **The evidence lookup rejects almost nothing** ([replaced since](#the-evidence-check-on-saved-answers)): any word of three letters or more that occurs in the outline, the test names or the tests will do. It refused 0 of 1468 non-empty pieces of evidence on one side and 3 of 1612 on the other, each a sentence saying there was none. In effect it catches only empty evidence.

An answer took a median 24.2 s against 19.4. GPU junction temperature peaked at 106 C, memory at 102 C. One answer of the older side could not be read, and one called all 20 requirements of a project uncovered.

### Eleventh session: the stricter final review

One round (18 runs) on the shipped settings, the first with the final review that reads the test files whole and asks evidence for every part of a requirement (2026-11-30 18:10 to 19:50, `run/bench/session-11/`). One round says nothing about the acceptance rate.

| | main | extra | existing | all |
|---|---|---|---|---|
| accepted | 13/13 | 2/3 | 0/2 | **15/18** |
| minutes a task | 4.7 | 5.9 | 10.2 | 5.5 |

* **Failures**, 2 of 3 flagged. `ledger` crashes on the smallest integer, named by the probe at the line the hidden check failed on. `olist` has two faults: the overflow, named the same way, and the numbering after a nested list, named by nothing. `patchkit` said plain `done` with the fault of the tenth session (each edit block applied to the old file). The review accepted "report what `apply` would do without writing anything" on a test that shows only that nothing is written; the tests of features together did not show the fault this time (three of them failed over their own file handling).
* **Passing runs**: 10 plain `done`, 5 flagged. Three for real faults (`calc` overflows the stack on deep nesting, `matrix` is still busy on a 15x15 determinant after two minutes, a `markdown` code fence after a paragraph line is not taken as one), `inventory` for the known ambiguity, and `intervals` **wrongly**: a test of features together expects the gaps of a set where the set has none, and the judge agreed.
* **Tests of features together**: 12 failed on their own expectation in 16 library runs: 5 listed (1 real, 3 on the `inventory` ambiguity, 1 wrong) and 7 rejected, all rightly (read by hand). With the sessions before, 37 listed tests: 23 real faults, 11 on the `inventory` ambiguity, 1 open, 2 wrong. Median 66 s, at most 182, 21.3 minutes in all.
* **Final review**: 19 reviews, gaps in one run. On `hello` the two outputs of the program were called uncovered because its tests called only the function behind them; the real runs had shown both. The follow-up added a test that runs the program (53 s for the task, 37 in the tenth session). A review took a mean 19 s, 13 s in the tenth session.
* **Slower**: 5.5 minutes a task against 4.5 to 4.9 in sessions 7 to 9 and 4.3 in the tenth. The review is 134 s of the 1366 s more than the tenth; the plans had more steps (50 against 42) and the coder more calls (81 against 65) at the same speed. Plans are made before any review, so the change to it cannot have caused that; no cause is known.
* **Formatting**: as in the tenth session, every built project is `cargo fmt` clean except `ledger`, whose starting code is not.

GPU junction temperature peaked at 102 C, memory at 100 C; at least 79 GiB of memory stayed free.

### Twelfth session: both changes after the eleventh

One round (18 runs) on the shipped settings with the [stricter evidence check](#the-evidence-check-on-saved-answers) and the [two rules for the feature tests](#feature-tests-dependent-items-and-made-directories) (2026-12-01 10:17 to 11:49, `run/bench/session-12/`, release `11ad60fd50564144`). One round says nothing about the acceptance rate.

| | main | extra | existing | all |
|---|---|---|---|---|
| accepted | 13/13 | 2/3 | 0/2 | **15/18** |
| minutes a task | 4.0 | 6.2 | 10.4 | 5.1 |

* **Failures**, all 3 reported as not plain `done`. `ledger` crashes on the smallest integer, named by the probe at the line the hidden check failed on. `olist` crashes on an extreme start number; the probe found nothing and the run was flagged only because few tests of earlier behaviour were kept. `patchkit` said `FAILED`.
* **Why `patchkit` failed** (neither change is involved: it ended before the final checks). A step's test expected one removed line where two are removed. The coder saw it and wrote the right correction, but under `src/edits.rs` instead of the test file, once in one step and twice in the next. Each time the edit was refused as not matching that file, with no word that the lines stand in another, and the step ran out of attempts. 5 of 32 such refusals in the 724 saved runs are of this kind, in 3 runs.
* **Passing runs**: 13 plain `done`, 2 flagged. `calc` for a real stack overflow on deep nesting; `matrix` for a real overflow on huge dimensions and for a feature test that is **wrong** (it expects 10 where the product holds 11). The second look upheld it: the test compares through its own `close` function, so the run's output showed no values.
* **Tests of features together**: 15 libraries, 138 tests, 6 failed on their own expectation, none over file handling: 1 listed (the wrong one) and 5 rejected, all rightly (read by hand). `patchkit` did not reach this stage.
* **Final review**: 273 answers, 3 gaps, each for a case no test held (`calc` `-(1 + 2)`, two on non-ASCII text in `wordfreq`), closed by a follow-up. No answer was turned into a gap by the evidence check.

GPU junction temperature peaked at 103 C, memory at 100 C; at least 91 GiB of memory stayed free.

### The evidence check on saved answers

The check that a review's evidence is there, old and new, applied again to saved answers, without a model (2026-11-30, `run/bench/evidence-check/`, release `bfc7fae7c6598147`). Only answers that called a requirement covered and named evidence matter: the rest are gaps already or have none.

| answers | rejected by the old check | by the new |
|---|---|---|
| second and third replay, shown what is shown today (4330) | 0 | 4 |
| session 11 (268) | 0 | 0 |
| sessions 8 to 10, shown less of the tests (778) | 0 | 25 |
| 5376 of these, each against the project of another task, where all should be rejected | 321 (6%) | 5175 (96%) |

* **The 4 of today's view are right to reject** (read by hand): three cite the real runs of `hello`, among them the one planted missing requirement the third replay accepted, and one says "all existing tests pass". The two of `hello` that the program does meet become gaps, as one did in session 11.
* **The 25 of sessions 8 to 10 quote assertions that are not in the tests as written**: the reviewer then saw only the lines holding `assert` and filled in the rest, some of it close to a real line, some not.
* **What still passes against another project** is mostly a name both have, such as `parse`.
* It says nothing about whether the evidence covers the requirement: the `patchkit` answer of session 11 that passed on half the evidence passes still.

### Fourth replay: evidence listed part by part

The review made to split each requirement into up to five parts, each with its own quoted evidence, covered only if every part has evidence that is there; no verdict of the model's own (2026-11-30 20:35 to 21:31, `run/bench/review-replay-4/`, release `7bc13891f2eec111`). The other side is the review of the third replay with the check on saved answers above; its answers there were judged again and asked anew only where they were too few. The same 46 projects, and the `patchkit` of the eleventh session.

| reported uncovered | one answer a requirement | part by part |
|---|---|---|
| wholly missing, planted, all answers | 108 of 108 | 108 of 108 |
| half-met, planted, all answers | 106 of 108 | 108 of 108 |
| half-met, planted (36), first answer | 35 | 36 |
| the projects' own, 28 projects with an earlier gap, first answer | 40 | 41 |
| the projects' own, 18 planted projects, first answer | 4 | 11 |

* **No measurable gain.** The planted half-met requirements were already nearly all reported, so they could show none; this should have been seen before the replay was run.
* **The real case passes still**: the `patchkit` requirement that passed on half the evidence was split in two, and the signature, or a count of one changed file, was taken to show the reporting, in 3 of 3 answers.
* **More gaps, mostly not wanted** (14 of the projects' own differ upwards, read by hand): 1 right (`kvconf` leading whitespace, untried); 6 stricter than called for (`calc`: nothing checks that an error message is "descriptive"); 7 wrong: two heading rules that a test covers, quoted inexactly; a trimmed value that is asserted; two usage messages that are asserted; and **two that the new evidence check rejected wrongly**, a source file named as evidence that a module is separate. One right gap of the older review was lost (`kvconf`, 2 of 3 to 0).
* **Made-up quotes are caught**: the check refused assertions that are in no test.

An answer took a median 29.0 s against 23.8. GPU junction temperature peaked at 102 C, memory at 100 C.

**Taken out** the same evening: the review answers once a requirement again, and a source file named on its own counts as evidence (release `f57ab4a6de4696de`). On the saved answers of the check above that changes no decision.

**A counting fault, corrected on this page**: in the second and third replay one planted half-met requirement (`wordfreq`) was matched to a similar requirement of the project, so one report too few was counted per side and answer. The figures above for those replays are recounted; the differences between their sides are as before.

### Feature tests: dependent items and made directories

Two rules added to the writer of the [tests of features together](pipeline.md#tests-of-features-together): where one call takes several items, at least one test gives it items that act on the same thing, each later one depending on an earlier one; and files are written through a helper that first creates their directories. 2026-12-01, 08:59 to 10:11, `run/bench/mix-rules/`, [`artificer mix`](commands.md#mix) with the release before (`f57ab4a6de4696de`) and with the rules (`11ad60fd50564144`): `patchkit` as finished in sessions 3, 10 and 11 (each with a fault in how two blocks for one file are applied) and 7 and 9 (passed), two samples each, and 11 other libraries of the eleventh session, one each. Every `patchkit` test file was then run against all five projects without the model; every failure was read by hand.

| `patchkit`, 10 test files asked for a side | without | with the rules |
|---|---|---|
| files that compiled | 10 | 9 |
| tests, of them failed over their own file handling | 100, 16 | 88, 0 |
| files exposing the fault of sessions 3 and 10 (a later block overwrites) | 7 | 9 |
| files exposing the fault of session 11 (every block searched in the original file) | 2 | 8 |
| own runs on a faulty project that listed a real fault (6 a side) | 3 | 6 |
| failures on all five projects (all wrong tests), all rejected by the second look | 3 | 7 |
| listed on a passing project (4 runs a side) | 0 | 0 |
| median seconds a run | 97 | 183 |

* **Both rules did what they were for** on `patchkit`. The first was written for this fault, so the figure says little about faults of other shapes: on the 11 other libraries neither side listed anything (6 failed tests, all wrong and all rejected), and a run took a median 56 s against 61.
* **More wrong tests reached the second look** (7 against 3). Most write files, which the other side often failed to do; it rejected all of them. It listed 12 failures, all real.
* **Longer on `patchkit`**, with 16 failures to judge against 6.
* **Fewer tests survived**: 187 against 207 in all. One file did not compile (a type error in its own directory helper; none of 179 files of earlier runs was lost whole), and 4 files lost tests to compile errors against 2 (about 1 in 8 did before). The log does not hold the errors of tests left out, so whether the rules play a part is not known.

GPU junction temperature peaked at 101 C, memory at 100 C. Both builds' changes then ran in the [twelfth session](#twelfth-session-both-changes-after-the-eleventh).

### Thirteenth session: four rounds against the first sandboxed build

Four rounds of 18 runs of the current build (`630dc015ed87c2ff`, the shipped settings) and of the first build with the sandbox (session 2's, `a98f173daa685e75`, with its own settings), in turns, one round of the current build having been run first on its own (2026-12-01 12:18 to 22:45, `run/bench/session-13/`; the usual older build, from the morning of 2026-11-28, was not used: it runs generated code without the sandbox). The tests-verification variant and the judge cases were left out, as measured before.

| | current | older |
|---|---|---|
| accepted, rounds 1 to 4 | 15, 15, 15, 15 | 16, 14, 15, 16 |
| accepted, all | **60/72** | **61/72** |
| minutes a task | 5.0 | 3.7 |

* **No difference in accepted runs**, in either direction; the rounds of the older build vary by 2, those of the current one not at all. By task they differ only on `inventory` (the ambiguous one; current 0 of 4, older 3 of 4; without it 60 of 68 against 58 of 68), `patchkit` (4 of 4 against 2 of 4) and `intervals` (4 of 4 against 3 of 4). `ledger` (0 of 4 on both) and `olist` (1 of 4 on both) fail as in every session.
* **Slower by a third**: the stages added since take 1.3 minutes a task (4.1 against 3.0 on the main tasks, 5.4 against 4.0, 9.9 against 7.6).
* **What the current build adds is the report.** Of its 12 failed runs 7 were flagged (`ledger` and `olist`, all 7) and 5 said plain `done` (`inventory` 4, `markdown` 1); 11 of the 60 passing ones were flagged. The older build writes no verdict. Warnings per run: 0.53 against 0.24.
* **The one `markdown` failure** (inline code that gets italics inside it): the requirement was on the final review's list ("No inline formatting is applied to content inside backticks") and was passed as covered, on tests whose code held plain text (`b`) and so show nothing about it. An earlier version of this note said the requirement had been dropped; that was wrong. The reviewer's instruction now says that a "must not" requirement is shown only by an assertion whose input holds what would trigger it (release `50d017b25a1bd9e4`, 162 + 37 tests pass). Replayed on the 72 saved runs of the current build (`run/bench/review-replay-5/`, 2026-12-02 09:12 to 10:03, model stopped, 152 reviews, median 20 s before and 18 s after): the `markdown` backtick gap was reported in 2 of 3 asks without the rule and 3 of 3 with it (so the live run's miss was partly chance). On the other runs 2 gaps were new (`kvconf`: no test of a split at the first `=`, true; `markdown`: no newline inside a block, doubtful) and 17 gone, most of them 10 in one `markdown` answer and 3 true nesting gaps on a failing `olist`: with one ask a job, that is noise as much as an effect. Kept; the gain is small and the evidence thin.
* **The wrong-file hint** did not come up in 72 runs.
* **Open gaps on passing runs** (`calc`, `kvconf`, `hello`) in round 1, read by hand, were points the run's own tests did not assert (error wording, trimmed names), none a fault.

GPU junction temperature peaked at 104 C, memory at 102 C; at least 90 GiB of memory stayed free. Model stopped.

## Results of 2026-11-28, before the fixes

The 13 tasks on the single-model setup at a 339 W power cap, 2400 s per task. "Day before" is the build of 2026-11-27; "evening build" added the test writer's view of existing code, tests of today's behaviour and a rule to feed 0 and too-large numbers; "current" is what the night ended with.

| Build | Rounds | Accepted | Without `tinycsv`, `markdown` | Min per task | Attempts per task |
|---|---|---|---|---|---|
| day before | 3 | 34/39 | 31/33 | 2.9 | 3.8 |
| evening build | 1 | 11/13 | 9/11 | 4.7 | 6.0 |
| current | 2 | 25/26 | 21/22 | 2.6 | 3.8 |

* **Current against the day before: no measured difference in acceptance.** The files of `tinycsv` and `markdown` were broken on the day before (see [The tasks](#the-tasks)), and they account for three of its five failures. On the other eleven tasks it is 31 of 33 against 21 of 22. Time per task on those is 2.5 against 2.2 minutes, which two rounds cannot separate from [variance](#variance).
* **The evening build was worse**, and one rule caused much of it: the test writer asserted things about `fizzbuzz(0)` and called `fizzbuzz_up_to(u32::MAX)`. That test allocated about 112 GB three times before the kernel killed it, because generated code ran without a memory limit (`[gate] memory_mb` now). The rule now covers only numbers parsed from text, asserts nothing, and tests must stay cheap.
* The one failure of the current build, `inventory`, was the model misreading the task (which is ambiguous on that point); the judge refused a correct fix and later approved a wrong expectation.

Per task, accepted runs and mean minutes:

| Task | day before | current |
|---|---|---|
| `calc` | 2/3, 3.8 | 2/2, 3.8 |
| `fizzbuzz` | 3/3, 1.7 | 2/2, 0.8 |
| `hello` | 3/3, 1.1 | 2/2, 0.7 |
| `inventory` | 2/3, 3.1 | 1/2, 2.2 |
| `lru` | 3/3, 2.2 | 2/2, 1.8 |
| `markdown` (file fixed in between) | 2/3, 4.1 | 2/2, 5.8 |
| `matrix` | 3/3, 3.0 | 2/2, 3.2 |
| `median` | 3/3, 1.1 | 2/2, 1.2 |
| `roman` | 3/3, 2.1 | 2/2, 1.0 |
| `shapes` | 3/3, 2.1 | 2/2, 1.8 |
| `tinycsv` (file fixed in between) | 1/3, 6.8 | 2/2, 3.7 |
| `todo` | 3/3, 5.8 | 2/2, 6.5 |
| `wordfreq` | 3/3, 1.3 | 2/2, 1.0 |

Results are in `run/bench/eval-2026-11-27/` and `run/bench/night-2026-11-28/` (the current build in its `final/`).

### Fourteenth session: the build in forge, three rounds (2026-12-02)

The port into forge (quench stack, streamed answers), the replan merge, and the new assistant defaults, one arm (`new`), three rounds from `forge/cli/artificer` with `scripts/night.sh` (`ARMS=new ROUNDS=3 JUDGE=""`), the run directory in `/tmp/runs/session-14`. 5 h 04 min, no run timed out; junction peaked at 94 C, memory at 100 C.

| | round 1 | round 2 | round 3 | all |
|---|---|---|---|---|
| accepted | 15/18 | 13/18 | 15/18 | **43/54** (80 %) |

(Thirteenth session: 60/72, 83 %; recorded range 14-16 of 18 a round, round 2 is one below it.) Core 36/39 in 4.3 min a run, extra 5/9 in 6.6, existing 2/6 in 12.5 (`patchkit` 19 min).

* **Failures (11)**: `ledger` 3 (all `done, check these`; the known negation overflow, 1 of 5 before), `olist` 2 (`done, check these`), `patchkit` 2 (`FAILED`), `inventory` 2 (plain `done`, the ambiguous task), `calc` 1 (`done, check these`, a unary minus test), `kvconf` 1 (plain `done`). The weak tasks are the ones of the earlier sessions; nothing new broke except `kvconf` (once).
* **Plain `done` on failures**: 3 of 11 (`inventory` twice, `kvconf`); 8 said `done, check these` or `FAILED`. Passing runs: 31 plain `done`, 12 asking to check. Test files edited by the coder 0.67 a run, expectation changes accepted 0.54, refused 0.04, warnings 0.31.
* **Replans**: 7 runs. In `hello` (twice) and `markdown` they came after a finished plan, from the coverage check, and passed. `patchkit` replanned in all three runs and failed two of them; `kvconf` twice. None of them was the `replan-merged` event: no run had a step fail on a build error in a file of a later step, so the merge was not exercised by this session.
* **The merge on the real case** (outside the rounds): the original `warehouse-cli` and the coupled task through `artificer feature`: three steps planned, the first failed after 19 minutes with 0 tests passing, the merge did not apply. Cause, read from the log: step 1 changes the signatures in `files_api.rs`, so `application.rs` (owned by step 3) and `tests/unit/files_api_tests.rs` (the project's own test file, owned by **no** step) no longer compile; the worker was refused an edit of the latter ("not part of the step"), then rewrote `tests/s01_existing_behaviour.rs` whole and dropped five tests of helpers that stay (`filename_from_content_disposition`, `remote_path_for_upload`), which the guard rightly undid. The merge missed it for two reasons: it reads the *last* failure text (by then the undone-test message, not the compiler output), and a file that no step owns is not merged into anything. (An earlier version of this entry blamed tests of dropped routes; that was wrong.)

### Fifteenth session: after the merge and path fixes (2026-12-03)

The build with the widened merge, the workspace-path fixes and `failure_is_in_the_tests` for workspace crates; two rounds, `ARMS=new ROUNDS=2`, `/tmp/runs/session-15` (copied to `/mnt/dev/artificer/runs`). 3 h 15 min, no run timed out.

| | round 1 | round 2 | all |
|---|---|---|---|
| accepted | 15/18 | 14/18 | **29/36** (81 %) |

Fourteenth session: 43/54 (80 %), thirteenth 60/72 (83 %). Failures (7): `ledger` 2 and `olist` 2 (`done, check these`), `inventory` 2 (plain `done`, the ambiguous task), `patchkit` 1 (`finished with 1 open issue`). Of the 7, 2 said plain `done`. No new failing task, none timed out. 6 runs replanned and **none merged**: the rounds' tasks are single projects that never trip over a coupled change, so the merge is exercised only by the warehouse runs above. The change touches steps that fail, so the unchanged result is the expected one.

### Sixteenth session: bellows as the engine (2026-12-05)

The same pipeline with the planner served by bellows 0.3.0 instead of llama-server (`mtp = true`, `gpu_memory_utilization = 0.85`; the shipped `artificer.toml` of that day), one round, `ARMS=new ROUNDS=1 JUDGE=""`, `/tmp/runs/session-16`. 14:06 to 15:40 (1 h 33 min), no run timed out. Started from an agent's shell, so without the sleep inhibitor (`night.sh` now goes on without it and logs a warning); the machine did not suspend.

| | core (13) | extra (3) | existing (2) | all |
|---|---|---|---|---|
| accepted | 12/13, 4.6 min a task | 2/3, 4.8 min | 1/2, 9.3 min | **15/18** (83 %) |

The failures are the usual three: `inventory` (the ambiguous task), `ledger` and `olist`; `patchkit` passed (14 min). Fifteenth session on llama-server: 29/36 (81 %) at about 98 minutes a round; this round took 93. So no change in acceptance, as expected of an engine change with the same model, and little in wall time: most of a run is building and testing the generated code, not generating. One round is not a rate; it shows nothing broke. The GPU junction peaked at 103 C (llama-server's sessions: 94), under the guard's 109.

### The warehouse change through the pipeline, seven runs (2026-12-02/03)

The original `warehouse-cli` (before the `files` fix) with the coupled task, `artificer feature`, planner and worker the same model, each run 12-100 minutes; the fixed crate was put back after every run. None passed. What each run showed, and what was changed because of it:

1. Step 1 changed signatures that `application.rs` (step 3) and the crate's own `tests/unit/files_api_tests.rs` (no step) use; the merge did not apply (it read the last failure text, and a file no step owns was no reason to merge). **Fixed:** the merge reads the compiler output of all attempts, and takes files named in it that no step owns into the failed step.
2. **Workspace paths.** Cargo prints `cli/warehouse-cli/src/application.rs`, a plan names `src/application.rs`: no owner matched, and the bogus paths were added as files. **Fixed:** `plan::project_relative` makes the paths relative to the project and drops the others. The same assumption was in `failure_is_in_the_tests` (the dispute of a wrong planner-written test never ran in a workspace crate: `panicked at cli/warehouse-cli/tests/...`), in the probe (a panic in a workspace crate was not a finding) and in the fixer (assertions in tests). All four fixed, with tests.
3. A failing *test target* of the crate (`tests/cli_network_tests.rs`, a fake server for the old routes) was owned by nobody and could not be edited. **Fixed:** a failed `--test name` whose file exists is taken into the failed step.
4. A merge used up the replan budget, so a second one was impossible. **Fixed:** merges cost no replan (they only add files, so they end by themselves).
5. Runs 6 and 7: the merge fired 5 and 7 times with the right files; in run 6 everything but one wrong test of the planner's passed, in run 7 two merged steps were finished. The planner still re-cuts the change after each failure (13 steps in run 7), the model does not finish a change over six files in one step, and the runs stay open. The chat assistant did the same change with `edit` (see the first real run in `chat.md`), which is why the assistant's prompt now says to edit directly.

6. **Run 8, the coupling check** (`plan_coupling`): the planner named all three steps as one group, the plan had one step (`src/cli.rs`, `src/api/files_api.rs`, `src/application.rs`) from the start, and the run still failed after 45 minutes: 6 attempts at the big step, then the run-time merge added the crate's own tests (`tests/s01_existing_behaviour.rs`, `tests/unit/files_api_tests.rs`, `tests/cli_network_tests.rs`), then the planner's replan after the next failure cut the change into three steps again (the coupling check runs on the first plan only), then merged again. The larger first step works as designed, the model does not finish the change in the pipeline.

Open: the pipeline for a coupled change over many files: the coupling check for a replan too; a model that holds this many files at once.

### Other comparisons

| Question | Arms and result | Note |
|---|---|---|
| One model or two? (2026-11-27, 3 rounds, 13 tasks) | solo 34/39, 2.9 min a task; 27B + 9B 35/39, 6.9 min. Without `tinycsv` and `markdown`: 31/33 and 30/33 | Solo stays the default. |
| Judge and compiler suggestions off? (same runs, 6 hard tasks) | on 14/18, off 14/18, 4.2 min a task both | The hard tasks include the two broken files, in both arms. |
| Who fixes a wrong test? (2026-11-28, 3 rounds of `shapes`, `tinycsv`, `markdown`) | coder 8/9, 3.7 min, 42 coding calls; dispute with the planner 8/9, 6.4 min, 69 | Coder stays the default. |
| Extra tasks (evening build, 2 rounds) | 2/3 and 2/3; `ledger` failed both on an overflow when negating the smallest `i64` | Not run on the current build. |
| Escalate after two worker failures? (evening build, 1 round, 6 hard tasks) | two 6/6 at 4.9 min; one 6/6 at 5.6 min | One round; default (one) unchanged. |
| Judge replay, 23 hand-checked cases | 17, 16, 13 right; with a thinking second look 17; with test names 15, 16 | [Pipeline](pipeline.md#tests-first-tdd--true) |

### A feature on a real crate

Numbering ordered lists in a text converter, on a copy of a crate from another project, once per build:

| Try | Build had | Reported | What probing showed |
|---|---|---|---|
| 1 | no view of existing code | failed, 10 min | The test writer expected a newline the code never printed; the coder broke an old test. |
| 2 | test writer reads the code | `done` | Panics on `start="0"` and a huge start; a nested list changed its output. |
| 3 | + tests of today's behaviour | `done` | List items holding a list lost their number. |
| 4 | + a correction round for those tests | 1 open issue, 16.5 min | Every probe right. |
| 5 | + removal of tests the task changes | `done`, 3.5 min | Every probe right; 3 of 12 recorded tests survived. |

It was not rerun on the current build, and one run per build is not a success rate.

## The testing session

`scripts/night.sh` runs the comparison above; every step skips itself on a rerun once finished.

```bash
scripts/night.sh --check run/bench/NAME                 # freezes the builds, checks all that needs no model
scripts/night.sh run/bench/NAME "YYYY-MM-DD HH:MM"
```

| Arm | What it is |
|---|---|
| `base` | the build of 2026-11-28 morning (`run/bench/night-2026-11-28/final`) |
| `new` | the current build as shipped |
| `verify` | `new` with `verify_tests = true` |

`ARMS`, `ROUNDS` and `JUDGE` in the environment make a smaller session (`ARMS=new ROUNDS=2 JUDGE="" scripts/night.sh ...`). In full, in order: the judge on its fixed cases, three rounds each as shipped, without the second look and with `judge_votes = 3`; then, repeated up to four times: the 13 tasks on `new` and on `base`, the five other tasks on both, and the 13 on `verify`. One cycle took 3 to 4 hours, so a night gives two to three. The binary, the configurations and the tasks are copied into the session's directory first. The guard (`scripts/guard.sh`) ends the session, with every process of the running step, at the given time, when the GPU stays at memory 106 °C or junction 109 °C for three samples, or when less than 8 GiB of memory is free; the model server is stopped on exit. `scripts/night-summary.py` writes `SUMMARY.md` after each step. In the sessions so far the GPU peaked at 103 °C junction and 102 °C memory.

To end a session early without losing the summary: `kill -TERM` the process of `night.sh`, then that of its running `guard.sh`.

## How a task is scored

A task is **accepted** only if the loop finished **and** a hidden acceptance check passes. The check lives in the task directory, is never shown to the models and is applied to the finished project:

* **Library tasks** have `acceptance.rs`, copied to the project's `tests/acceptance.rs` and run with `cargo test --test acceptance`. It exercises the exact public API named in the prompt.
* **Program tasks** have `[[cli]]` cases in `task.toml`: arguments, stdin, expected stdout, exit code, expected stderr text. The project is built and the cases run in order in one fresh directory (`cli::run_cases`), so a later case can rely on files an earlier one wrote.

So the score does not depend on the agent's own tests, which in the first baseline passed for code that broke the specification. The loop's own verdict (all steps done) is reported separately as `loop`.

Each task is a directory under `evals/tasks/`:

```text
evals/tasks/roman/
  task.toml        id, kind (lib|bin), prompt, optional seed = true, optional [[cli]] cases
  acceptance.rs    hidden tests (library tasks)
  seed/            optional: the existing project the task starts from (Cargo.toml, src/, ...)
```

```toml
id = "inventory"
kind = "lib"
seed = true                         # start from seed/ instead of an empty crate
prompt = """Extend the existing `inventory` library crate with three methods ..."""
```

Without `seed`, the project starts from the scaffold of `artificer new` (a `bin` task gets a library plus a thin `main.rs`, so its logic can be tested).

## The tasks

| Task | Kind | What it asks | Hidden check |
|---|---|---|---|
| `hello` | program | Greeting with an optional name argument | 2 CLI cases |
| `fizzbuzz` | library | `fizzbuzz(n)`, `fizzbuzz_up_to(n)` | 3 tests, one a 300-value sweep (added after a run special-cased the examples) |
| `wordfreq` | library | Word counting: case folding, tie order, punctuation | 3 tests |
| `roman` | library | `to_roman` 1..=3999, canonical-only `from_roman` | 4 tests incl. a 3999-number round trip |
| `lru` | library | Generic LRU cache with eviction and recency rules | 4 tests |
| `matrix` | library | Construction, multiply, transpose, determinant of any size | 4 tests (determinants worked out by exact arithmetic) |
| `todo` | program | Add/list/done commands persisted in `todo.txt`, exit codes | 10 CLI cases in sequence |
| `calc` | library | Tokenizer and recursive-descent parser: precedence, unary minus, decimals, errors | 3 tests |
| `tinycsv` | library | CSV with quotes, escaped quotes, embedded newlines, errors; column statistics | 5 tests |
| `markdown` | library | A Markdown subset to HTML: headings, lists, code blocks, inline markup, escaping | 5 tests |
| `shapes` | feature on seed | Add a variant, `perimeter`, `scale` to an existing enum | 4 tests |
| `inventory` | feature on seed | Add `total_items`, `low_stock`, `rename` to an existing struct | 4 tests |
| `median` | bug fix on seed | Fix a wrong `median`, add `variance` | 4 tests |

The first eight were the original set. For the three seeded tasks and the two newest ones a **reference solution** was written and run against the hidden tests before the task was used (all pass), and each seed was run against its hidden tests to confirm it fails (so a task cannot be passed by doing nothing). The original eight were checked by reading their failures: in the first baseline every rejection was a defect in the generated code.

A second set lives in `evals/tasks-extra` (`--tasks evals/tasks-extra`), kept apart so that results on the 13 above stay comparable: `ledger` (an existing project with its own README and `autotests = false`: fix a sign bug and add monthly totals), `intervals` (a half-open interval set with many small rules) and `kvconf` (a configuration parser whose errors carry line numbers). Their hidden tests pass against reference solutions.

A third, `evals/tasks-existing`, is about code that is already there (added 2026-11-28, no model has run it): `olist` (number the items of ordered lists in a copy of a real crate's HTML-to-text conversion; it needs the private registry its dependencies come from) and `patchkit` (a new function in an existing crate of 53 KB, more than is shown to the models at once, that has to use a second module). Both starting points fail their hidden tests and a reference solution passes them (`run/bench/task-references/`).

The judge of changed test expectations has a set of its own, `evals/judge/cases.json` (23 logged changes, 13 to accept and 10 to refuse), run with `artificer judge-eval`.

Until 2026-11-28 the `tinycsv` and `markdown` task files were wrong: TOML turned `"\r\n"` and `"\n"` in the prompt into control characters, and 10 of 11 logged `tinycsv` runs never saw the carriage-return rule that the hidden test checks. Results of those two tasks before that date are not comparable with later ones.

## Running it

```bash
artificer eval --label mytry                  # all tasks, in order of id
artificer eval --label mytry --only roman,lru
```

Output: a table on stdout, the first line of each failure, `run/eval/<label>/results.json` (updated after each task), a `config.json` next to it with the exact configuration the run used, and for each task the project in `run/eval/<label>/<id>/` and the usual run log. Columns: accepted, loop, steps passed of total, replans, worker attempts, attempts by the planner model (escalations), seconds. The tables on this page are made from the `results.json` files by `scripts/update-docs-results.py`; `scripts/eval-table.py` prints the same kind of table for any runs. `results.json` also records the run's verdict and number of warnings, how often tests were edited, changed expectations accepted and refused, expectations corrected up front, and the tests of earlier behaviour kept and dropped. Generated code, the hidden checks included, runs in the configured [sandbox](pipeline.md#the-sandbox).

## Adding a task

1. Create `evals/tasks/<id>/task.toml` with `id`, `kind`, `prompt`. Name the crate and give the exact public signatures in the prompt, because the hidden tests are written against them.
2. Write `acceptance.rs` (library) or `[[cli]]` cases (program).
3. Write a reference solution in a scratch crate, put the hidden tests in its `tests/`, and make them pass. If the task has a seed, check that the seed alone fails them.
4. `cargo test` runs `the_shipped_tasks_parse_and_lib_tasks_have_acceptance_files`.

## First results (2026-11-13)

The first day's builds, with the two-model setup, kept as history. "Latest build" and "final build" in this section mean the builds of that day, and the `tinycsv` and `markdown` task files were still broken.

Each cell: accepted (`yes`/`**NO**`), seconds for the whole task including the acceptance build, and the attempts made by the worker model (`w`) and by the planner model taking over (`p`). A cell reads `NO` when the hidden check failed even if the loop finished; a task that hit the 25-minute limit can still read `yes` if the project as it stood passed the check. The runs are different builds of the pipeline, oldest first:

* `baseline`: the first version. The worker writes its own tests, a model reviews the diff, the planner model takes over only after two worker failures. 8 tasks, the three seeded and two newest ones did not exist yet.
* `p6`: planner-written tests, deterministic diff checks, final review. 13 tasks.
* `p7 (partial)`: escalation after one failed attempt. Stopped after 10 tasks.
* `p8`: the requirements checklist (capped at 16 items) and the dispute on test-located compile errors. Stopped after 10 tasks.
* `p9`: the final build (checklist of up to 24 items, replan budget that refills when a step passes), run on the four tasks p8 did not reach: `markdown`, `tinycsv`, `todo`, `wordfreq`.
* **latest build**: each task from the newest of p8 and p9. This is the headline: **12 of 13 tasks accepted**, the one failure `todo`.

Totals are over the tasks each run contains and are not comparable across runs of different size. The model files, ports and settings of every run are in its `config.json`, except `baseline`, `p6` and `p7`, which predate the snapshot (their settings are in the build descriptions above).

<!-- results:start -->
| Task | baseline | p6 | p7 (partial) | p8 | p9 | latest build |
|---|---|---|---|---|---|---|
| `calc` | **NO** 312s (6w+6p) | yes 693s (6w+3p) | yes 332s (2w+2p) | yes 310s (1w+2p) | not run | yes 310s (1w+2p) |
| `fizzbuzz` | yes 60s (2w+2p) | yes 57s (1w+0p) | yes 142s (1w+1p) | yes 238s (2w+2p) | not run | yes 238s (2w+2p) |
| `hello` | yes 9s (1w+0p) | yes 150s (3w+1p) | yes 161s (2w+2p) | yes 91s (2w+1p) | not run | yes 91s (2w+1p) |
| `inventory` | not run | yes 50s (1w+0p) | yes 40s (1w+0p) | yes 121s (3w+0p) | not run | yes 121s (3w+0p) |
| `lru` | yes 106s (2w+2p) | yes 443s (2w+4p) | yes 135s (1w+1p) | yes 163s (1w+1p) | not run | yes 163s (1w+1p) |
| `markdown` | not run | yes 801s (6w+3p) | **NO** 252s (1w+2p) | **NO** 1192s (4w+9p) | yes 1181s (6w+8p) | yes 1181s (6w+8p) |
| `matrix` | **NO** 305s (4w+4p) | yes 772s (4w+6p) | yes 183s (2w+1p) | yes 545s (4w+2p) | not run | yes 545s (4w+2p) |
| `median` | not run | yes 69s (3w+0p) | yes 71s (2w+0p) | yes 90s (2w+0p) | not run | yes 90s (2w+0p) |
| `roman` | **NO** 47s (2w+1p) | yes 198s (3w+1p) | yes 423s (1w+4p) | yes 291s (2w+2p) | not run | yes 291s (2w+2p) |
| `shapes` | not run | yes 670s (5w+6p) | yes 350s (1w+3p) | yes 678s (3w+5p) | not run | yes 678s (3w+5p) |
| `tinycsv` | not run | yes 1500s (0w+0p) | not run | not run | yes 1351s (4w+9p) | yes 1351s (4w+9p) |
| `todo` | **NO** 78s (2w+0p) | **NO** 809s (6w+9p) | not run | not run | **NO** 1217s (2w+10p) | **NO** 1217s (2w+10p) |
| `wordfreq` | yes 34s (2w+1p) | yes 46s (1w+0p) | not run | not run | yes 82s (1w+0p) | yes 82s (1w+0p) |
| accepted, total time | **4/8** in 15 min | **12/13** in 104 min | **9/10** in 34 min | **9/10** in 61 min | **3/4** in 63 min | **12/13** in 105 min |
<!-- results:end -->

### Reading the table

* **The big step is baseline to p6.** On the original eight tasks the baseline accepted 4 and p6 accepted 7 (all but `todo`); the latest build accepts the same 7. Planner-written tests, the escalation to the planner model and the final review are what turned `calc`, `matrix` and `roman` from rejections into passes.
* **After p6 the score did not move; the time and the failure modes did.** p6 and the latest build both accept 12 of 13 in about 105 minutes. Where they differ is per task: `calc` 693 s to 310 s, `lru` 443 s to 163 s, `matrix` 772 s to 545 s, and several defects found on the way that would have made other tasks fail on another day (a wrong test bent the code, a plan that dropped a requirement, a module nobody could export).
* **`markdown` shows the variance.** It was accepted by p6, rejected by p7 and p8 (a plan that covered only block syntax; a regression after the single replan), accepted by p9. One run per cell cannot tell whether the later builds raise the acceptance rate on such tasks; five runs of each would be needed, at about two hours per run of the set.
* **`todo` did not pass on any build of that day** (it was accepted 3 of 3 and 2 of 2 times in the current results). Its logic is split over a library and `main.rs`, and each build broke somewhere in that chain: first the plan forgot to list `src/lib.rs` (fixed); in p9 the failures in the log are a mixture, `E0255` (the name `tasks` defined twice in the crate root), `E0369` on `&std::io::Error` (a derived `PartialEq` over a field that has none) and, in the planner's test, `assert_eq!` on a `Result<_, Error>` that needs exactly that `PartialEq`, plus "type annotations needed". The test and the design pull against each other. The dispute did not fire because it only does when every error location is in `tests/` and, in the failures that matter, locations in `src/` were among them.
* **`tinycsv` was accepted although its loop reported a failure** in one run (a late step failed; the earlier product already passed the hidden check), and in p6 because the project passed the check when the 25-minute limit hit. `loop` and `accepted` are separate on purpose.

## What the runs taught

Every rule of the [pipeline](pipeline.md) that looks arbitrary traces back to a failure seen in these runs. In the order found:

1. **The agent's own tests are not a specification.** In the baseline, `roman` and `todo` finished with every self-written test green and then failed the hidden check (`from_roman("IV")` returned `None`; `todo list` printed each line number twice). Tests written by the model that wrote the code share its misreading. The planner now writes each step's tests from the plan, before the code, and the worker may not write tests.
2. **A small model as reviewer hurts.** The 9B worker rejected a correct first attempt of `fizzbuzz` over test coverage (four attempts for a trivial task), and in another run it described a real logic error that the "quote the diff" filter then discarded. The model reviewer is off by default; deterministic [diff checks](pipeline.md#diff-checks) replaced it.
3. **Gate output must show the error.** Compiler warnings come first and, trimmed to 4000 bytes, hid the actual error from the worker; warnings are now dropped from what it sees. Likewise a worker handed the files after a revert kept writing edit blocks against its own discarded text; a retry now starts from a fresh prompt with the current files and the failure.
4. **Escalation timing, measured** (p6, 90 attempts): the worker's first attempt passed 10 of 30 times, its second 1 of 20; the planner model's first attempt after that passed 12 of 19, its later ones 3 of 21. A second try by the same small model mostly repeats its mistake, so the planner takes over after one failed worker attempt (`escalate_after = 1`). `calc` fell from 693 s and 776 s to 332 s and 310 s. The planner's attempts are expensive: about 3600 tokens each (about 85 s) against 660 tokens (about 6 s) for the worker's.
5. **The planner's tests can be wrong, and a model will bend the code to a wrong test.** In one run the plan's own `behaviors` said `fizzbuzz(100)` is `"100"` (100 is a multiple of 5), the test copied it, and the escalated planner "passed" the step with `n != 100` and `n == 0` special cases. That run was scored accepted: the hidden test did not probe those values, so it was strengthened (a 300-value sweep). The remedies: the worker may answer `TEST-BUG: ...` instead of special-casing; a dispute asks the planner to re-derive the failing expectation from the *task statement* (the highest authority) and to correct the step's behaviours as well as the test; the dispute also fires on compile errors located only in `tests/`, which showed up as `assert_eq!(parse("").unwrap(), vec![])` failing with "type annotations needed" once `parse` existed.
6. **Test writers are slow and sloppy about size.** One test file for a parser step was 661 lines (about 66 tests) although the prompt asked for at most 150; files over 220 lines are now sent back. Numeric expectations (Heron's formula) were wrong twice in one step; the prompt now asks for inputs whose results can be verified exactly, or for properties.
7. **Plans forget wiring and requirements.** Plans listed `src/tasks.rs` but not `src/lib.rs`, so no step could export the new module and every attempt of two plans failed (`todo`); `src/lib.rs` and `src/main.rs` are always editable now. A plan for `markdown` covered only block-level syntax, the tests and the green build agreed with it, and the one-question final review said "complete"; the task is now turned into a requirements checklist that the plan must cover and that the final review checks item by item with real evidence. The checklist itself was first capped at 16 items and truncated the task's later rules; the cap is 24 with "merge, do not drop".
8. **A failed step's revert makes failure text misleading.** After a revert, the replan prompt used to quote the failure and the planner dutifully planned a step to "fix" code that no longer existed. The prompt now says the code is gone. A run's single replan was also spent on the first hiccup; the budget now refills when a step passes.
9. **Seeds need consistent checks.** On a seed with its own unit test, "no tests removed" and "no new tests" contradicted each other as soon as the worker rewrote the file (one removal plus one addition); the checks compare net counts now.
10. **The estimator's overhead is not a constant** (see [Models](models.md#fit)).
11. **A task file can be wrong too.** TOML turned `"\r\n"` in a prompt into control characters, so a rule the hidden test checked never reached the models.
12. **Without the existing code, the test writer guesses it** and the coder bends working code to the guess; and tests that exist do not cover everything a feature can break. Hence the test writer reads the sources, and today's behaviour is recorded first.
13. **Generated code needs limits.** A timeout killed only `cargo`, and nothing bounded memory, until a generated test took 112 GB.
14. **A prompt rule drawn from one case can make everything else worse.** The 0 and too-large rule came from one crate and cost both speed and acceptance on the eval. Run the whole set before keeping a change to a prompt.

## Thinking when the planner takes over (ablation)

`think_on_escalation` lets the planner model reason (capped at 3072 tokens by the server) before it answers when it takes over a failing step. The same three tasks were run once with it off (`run/eval/nothink1`) and compared with the p8 run, which had it on and is otherwise the same build:

| Task | thinking on | thinking off |
|---|---|---|
| `calc` | yes 310 s, planner attempts 2 (about 4200 tokens each) | yes 537 s, planner attempts 7 (about 1000 tokens each) |
| `lru` | yes 163 s, planner attempts 1 (about 2100 tokens) | yes 118 s, planner attempts 3 (about 190 tokens each) |
| `matrix` | yes 545 s, planner attempts 2 (about 3500 tokens each) | yes 532 s, planner attempts 7 (about 840 tokens each) |
| total | 1018 s, 5 planner attempts | 1187 s, 17 planner attempts |

All six runs were accepted. With thinking the planner makes fewer, much longer attempts; without it more, shorter ones, and the wall time is close. Three tasks and one run each cannot separate a real difference from variance, so the default stays on; switch it off if the planner's long attempts are the bottleneck on your tasks.

## Variance

One run of one task says little: the same task on the same code was accepted in 64 s with no escalation and rejected after 270 s in two runs an hour apart (the first attempt either had the right idea or did not). Sampling temperature rises on retries, models run at temperature 0.2 to 0.3, and llama-server batches nondeterministically. Compare configurations on the whole set, and prefer several runs of the same label prefix over one.
