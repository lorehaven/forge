---
title: Roadmap
parent: artificer
grand_parent: Command-line tools
nav_order: 10
---

The weak parts of artificer, in order of importance, and where each stands. Code for all of them was written on 2026-11-28 and measured with the models in two sessions that night and the next ([Evaluation](evaluation.md#current-results-2026-11-29)). The defaults and probe rules changed on 2026-11-29 ran in a [third session](evaluation.md#third-session-the-new-defaults) that day, the probe repair and number filling in a [fourth](evaluation.md#fourth-session-probe-repair-and-number-filling), shorter probes and the command-line fix in a [fifth](evaluation.md#fifth-session-shorter-probes-and-the-command-line-fix), the rules for deep input, the overflow rerun and the tests of features together in a [sixth](evaluation.md#sixth-session-tests-of-features-together); the fixes made after that in a [seventh](evaluation.md#seventh-session-the-fixes-of-2026-11-30) of one round, the next ones in an [eighth](evaluation.md#eighth-session-the-new-default-stage), a [ninth](evaluation.md#ninth-session-the-test-writers-view-and-the-new-verdict) and a [tenth](evaluation.md#tenth-session-the-view-of-the-probe), one round each.

| # | Weak part | State |
|---|---|---|
| 1 | [Your files during a run](#1-your-files-during-a-run) | Fixed and tested. |
| 2 | [`done` on broken code](#2-done-on-broken-code) | Better. In the latest session (one round) of 3 failed runs one said plain `done`; 5 of 15 passing runs were flagged: 3 for real faults, 1 for an ambiguous task, 1 wrongly. |
| 3 | [The judge of changed tests is often wrong](#3-the-judge-of-changed-tests-is-often-wrong) | Better with a second look (now on); target not met. |
| 4 | [Wrong tests and misread tasks](#4-wrong-tests-and-misread-tasks) | **Open.** The option tried showed no gain; tests of features together find some of these faults (on by default). |
| 5 | [Generated code and your machine](#5-generated-code-and-your-machine) | Done: sandbox on in every run of both sessions. |
| 6 | [Measurements are too thin](#6-measurements-are-too-thin) | Five-round baseline recorded. |
| 7 | [Existing and larger projects](#7-existing-and-larger-projects) | Measured on two tasks: weak. A file being changed could be left out of what the model sees: fixed. |
| 8 | [Smaller defects and unverified paths](#8-smaller-defects-and-unverified-paths) | Some fixed. |
| 9 | [The command-line check raises false alarms](#9-the-command-line-check-raises-false-alarms) | The two causes found are fixed: 1 false complaint in 15 checks with the model afterwards, from a wrong example. |

## 1. Your files during a run

**Was.** A run in a plain directory put the whole directory back to a snapshot before each step, after a failed one and when stopped. Files you edited meanwhile were reverted and files you created were deleted, the run's own log too when the run directory was inside the project.

**Now.** A run keeps a record of the files it writes and reverts only those, and only while they still hold what it left there. A file that changes between the moment the run reads it and the moment it writes it stops the run, which leaves your version alone and keeps the earlier one under the run directory. Formatting cannot touch files the run did not write. Run directories are not part of the project. [Pipeline](pipeline.md#your-files).

**Shown by.** Pipeline tests in which "a person" writes files while the scripted model answers.

**Left.** Files that tests create inside the project are no longer removed. The `run` command (git worktrees) is unchanged and still [unverified](#8-smaller-defects-and-unverified-paths).

## 2. `done` on broken code

**Was.** `done` meant that the build and the run's own tests passed. On a copy of a real crate, a feature reported `done` on tries 2 and 3 of 5 while probing showed wrong output.

**Now.** The report, the chat and `eval` say **`done, check these`** and list the reasons: refused test changes, steps built without tests, thin protection of earlier behaviour, a project that failed its tests before the run, code that ran without a sandbox, crashes found at the edges of a library, failed tests of features together (since 2026-11-30) ([Pipeline](pipeline.md#what-done-means)). Approved test changes are listed without changing the verdict.

**Measured** (90 runs of the fixed build, [Evaluation](evaluation.md#current-results-2026-11-29)). With approved changes raising the flag, 38 of 79 passing runs were flagged and 6 of 11 failing ones said plain `done`: the flag carried no information. Under today's rule, replayed on the same runs, 4 passing and 3 failing runs are flagged and 7 failing ones say plain `done`. The earlier goal (no failing `olist` run reports plain `done`) held in 3 of 3 failures, but through a general warning; the probe ran on those and did not find the crash.

**Probe measured 2026-11-29.** The failures of `ledger` (4 of 5 runs, each plain `done`) and `olist` are crashes on extreme numbers that the probe never passed. It is now told to pass them, and crashes in lines the run did not change are listed without flagging. On the saved projects the model's own probe flagged all 7 failed runs of the two tasks and none of the 3 passed ones (2 unprobed), and 2 of 13 other passing libraries, both for real crashes. On all 90 recorded runs that would leave 3 failures at plain `done` (`inventory`, an ambiguous task). Both tasks led to these rules, so they are no test of other kinds of fault.

**Whole session** ([third](evaluation.md#third-session-the-new-defaults), 36 runs): 4 of 6 failed runs flagged, 5 of 30 passing ones. Only the 2 `ledger` flags named the fault; `olist` was flagged by the general warning again. 4 of the 5 flags on passing runs were real crashes on extreme input, 1 was a wrong case of the final review (usage expected on stdout, the task says stderr).

**Whole session** ([fourth](evaluation.md#fourth-session-probe-repair-and-number-filling), 36 runs, with broken tests left out and numbers filled in): 4 of 5 failed runs flagged, each by the probe naming the line the hidden check failed on; the fifth is `inventory`. The probe ran in all 32 library runs, 13 of them in part. Of 8 flagged passing runs 4 had real faults, 3 were [false alarms of the final review](#9-the-command-line-check-raises-false-alarms) and 1 a general warning.

**Whole session** ([fifth](evaluation.md#fifth-session-shorter-probes-and-the-command-line-fix), 36 runs, shorter probes): 7 of 9 failed runs flagged, 4 at the line the hidden check failed on, 1 `FAILED`, 2 for something else (one of them in the step at fault). No passing run was flagged, yet 3 of the 27 had a crash or hang that the previous session's probes find.

**Whole session** ([sixth](evaluation.md#sixth-session-tests-of-features-together), 36 runs): 4 of 5 failed runs flagged, each at the line the hidden check failed on; the fifth is `inventory`. Of 5 flagged passing runs 3 had real faults, 1 untested requirements, and 1 flag was false (a refusal that no longer stood, [fixed](#8-smaller-defects-and-unverified-paths)).

**One round** ([eighth](evaluation.md#eighth-session-the-new-default-stage), 18 runs): 2 of 4 failed runs flagged, both at the line the hidden check failed on. The others are `inventory` and a `patchkit` for which [tests of features together](pipeline.md#tests-of-features-together) listed six real faults: that stage did not change the verdict then. **Changed since** (2026-11-30, decided by the user): a listed failure makes it `done, check these` (test). Replayed on this round and the sixth (54 runs), it newly flags 3: this `patchkit`, and two runs of the sixth that passed their hidden check, one with a real fault and one on the `inventory` ambiguity. In the [ninth session](evaluation.md#ninth-session-the-test-writers-view-and-the-new-verdict) it flagged 2 runs more, both passing (one on the ambiguity, one on a wrong test). With the replay, 72 runs: 5 flagged by the rule, 1 of them failed; of the 4 passing 1 had a real fault.

**One round** ([tenth](evaluation.md#tenth-session-the-view-of-the-probe), 18 runs): 3 of 4 failed runs flagged, two by the probe at the line the hidden check failed on, a `patchkit` for two [coverage gaps](#8-smaller-defects-and-unverified-paths) that were not its fault, with a listed test of features together that was. The fourth is `inventory`. 1 of 14 passing runs flagged, for a real fault. The rule on listed tests changed no verdict (90 runs: still 5).

**Open.**

* **Probes were much longer than asked for** (over 100 tests against a limit of 30, most of the surplus near copies): 8 of 32 were cut off. **Changed since** (2026-11-29): tests are numbered up to `t30`, near copies belong in one test, the likeliest crashes come first. With the real model on that session's 32 libraries (`run/bench/probe-check-3/`) 1 probe was cut off (a string typed out in full), 26 ran whole against 18, every public function was still called, and the median time was the same, 23.5 s. Of the session's 8 findings 7 came back; the lost one, a `markdown` panic on a NUL character, had stood about a hundred tests down a long probe, and the short one passes no control character. Two findings were new (a `book.rs` panic on an empty date in `ledger`, the `matrix` hang in the other round). One probe a library each time, so single findings are chance. The two `patchkit` libraries still ran only 2 tests: the rest did not compile ([cause](#7-existing-and-larger-projects), found and fixed 2026-11-30; in the one run of the tenth session since, all 30 ran). In the fifth session 6 of 31 probes were cut off, fewer than the 8 before but far from the 1 of the check: three typed out a string thousands of characters long (the rules do not forbid that), one ignored the limit.
* **What a probe passes varies from try to try.** An `olist` crash on `u64::MAX` was in one probe of a project and missing from the next, although the instructions name the number. The program now fills in the other large numbers where a test passes one in text; that finds this crash on saved probes, and found nothing in the whole session. Other gaps of this kind (integer arguments, shapes of input) still depend on the model. In the fifth session this cost three findings: nesting 6 and 50 deep where `calc` overflows at thousands, and no determinant above 6×6 where one `matrix` never finishes 20×20.
* **Deeper and larger inputs** (changed 2026-11-29 evening): the rules ask for nesting 10,000 deep and for sizes of 20 and 50, put these right after the extreme numbers, and say more exactly not to type out long strings. With the real model on the fifth session's 31 libraries (`run/bench/probe-check-4/`, against that session's probes, one probe each): 12 probes nested 10,000 deep against 5, and **both missed `calc` overflows were found**. The `matrix` hang was still missed: the probe tried 20 and 50 for multiplying and stopped at 7×7 for the determinant. One finding was lost (the `ledger` panic on a short date in one project: that probe passed no bad date). **Typing out did not stop** (4 probes against 3, mostly a huge number): a rule in the instructions does not hold the model back. 19 probes ran whole (18), 5 were cut off (6), 844 tests ran (932), median time 26 s both.
* **A stack overflow ended the whole probe run**: tests that had not run yet were lost and the report did not say so; deeper nesting makes this likelier. **Changed since** (2026-11-29, late): the probe is run again without the test that overflowed, up to 8 times, the finding names those tests, and **Not checked** says when an overflow still ended it. In the sixth session 1 test of one `calc` probe overflowed, and the rest ran.
* **A probe that hung reported only the hang**, in a garbled sentence, and lost what its other tests had found. **Fixed since** (2026-11-29): what was printed before the stop counts, and the slow tests are named. Shown by tests and by replaying the hanging `matrix` probe of that session; no probe was stopped in the session after it. Since 2026-11-30 the `probe` command and the chat no longer call such a finding a crash. In the eighth session one probe was stopped and kept its findings.
* Faults that are not crashes (`patchkit`, `inventory`) are out of the probe's reach.
* A timeout of the probe can be its own fault in the way the memory findings were. Two runs started within one second in one run directory shared it; since 2026-11-30 the second gets a directory of its own (test).

**Done when** most failed runs of a session are flagged and few passing ones are. Both held in the fifth session; the first in the fourth too.

## 3. The judge of changed tests is often wrong

**Wrong.** When the coder changes an expected value, the planner model judges the change from the task ([Pipeline](pipeline.md#tests-first-tdd--true)). It is the same model that wrote the expectation, so it can share the misreading. After two refusals in a step the next change goes through.

**Measured** on the 23 fixed cases (`artificer judge-eval`), three rounds: one ruling 44 of 69 right, majority of three 47, a second look with thinking **57** (38 of 39 changes to accept, 19 of 30 to refuse). The second look is on since 2026-11-29; it trades refused right changes for more wrong ones let through (11 of 30 against 8). Refusals are rare in whole runs (about one run in ten), and its effect on them is not measured: of the sessions of 2026-11-29 with it on, the third had 14 changes, all approved at once, and the fifth one refusal in 28, which the second look (judging by its 51 s) upheld.

**Not built.** Settling a question by running code (for behaviour that should not change, the code from before the task could answer). A model of its own for the judge (`[models.judge]`) has no candidate. `judge_excerpts` cannot be measured on these cases.

**Done when** a change is right on at least 21 of the 23 cases in each of three rounds (reached so far: 19, 18, 20).

## 4. Wrong tests and misread tasks

**Wrong.** The planner writes the tests before the code, and some expectations are wrong (hand arithmetic, traced behaviour, a rule read differently from the task). A wrong test costs attempts, and the code may be bent to it.

**Shown by.** In the sessions the judge approved changes to expected values about once in two runs.

**Measured.** `verify_tests = true` (a second, blind working-out of literal expected values): tests were changed less often, 47 of 52 main tasks passed against 62 of 65 without it, no time saved. Stays off.

**Failures that said plain `done`** (the logs of the sessions of 2026-11-28 and 29, read 2026-11-29; verdicts as recorded then). 14 runs: 4 are the `ledger` overflow, which the probe has flagged since. The other 10:

* **6 are `inventory`.** In all of them `rename` keeps the old name at 0, applying the task's "items whose quantity drops to 0 must stay" to a renamed item; the plan or its tests say so. The hidden check wants the name gone. The wording allows both readings.
* **2 are inputs no test combined.** `markdown` loses the text before a code span (no test has text before one). `patchkit`'s `preview` goes wrong with several edits to one file (no test passed two).
* **2 are wrong expectations:** a planner's test wants the usage message for `todo done 0`, where the task asks for "no such task" for any invalid number; another wants a blank line inside a `markdown` code block dropped, where the task says blank lines there do not end it.

**Combinations no test tries** (trial and stage, 2026-11-29 and 30): [tests of features together](pipeline.md#tests-of-features-together) list the faults of this kind in the trial, 14 of 18 samples of faulty projects against 3 of 72 samples of correct ones with a wrong test listed. Built as `mixed_tests`, report-only, because 5 of 27 listed tests were wrong in the trial. In the [sixth session](evaluation.md#sixth-session-tests-of-features-together), switched on, it listed 6 tests in 32 library runs: 5 showed real faults (nested lists of one failed `olist`, which nothing else had named, and a wrong warning in a `patchkit` that passed) and 1 rested on the `inventory` ambiguity. It cost a median 58 s a library run. On [81 saved libraries](evaluation.md#tests-of-features-together-on-saved-projects) it listed 12 tests, none plainly wrong: 9 real faults (one in a library that had passed its hidden check) and 3 on the ambiguity. **On by default** since 2026-11-30, and a listed failure asks for a check in the verdict since later that day (both decided by the user). A wrong expectation can sit on a real fault (one case seen, `markdown`); asking about the result of a rejected test was [tried and removed](evaluation.md#the-second-question-on-rejected-failures). In the [eighth session](evaluation.md#eighth-session-the-new-default-stage) all 7 listed tests showed real faults; in the [ninth](evaluation.md#ninth-session-the-test-writers-view-and-the-new-verdict) none of 6 clearly did (4 on the `inventory` ambiguity, 1 open, 1 wrong); in the [tenth](evaluation.md#tenth-session-the-view-of-the-probe) the one listed test showed the fault of a failed `patchkit`.

**Weak evidence** (ninth session, `markdown`): the final review accepted an assertion with a plain code span as covering "nothing inside code is formatted". No test tried it, the code formats it, and the run said plain `done`. Not addressed.

**Done when** the share of steps whose tests had to be changed drops over at least three rounds of the eval, with no loss of accepted tasks.

## 5. Generated code and your machine

**Was.** Builds, tests and the built program ran as you, with your files and the network. On 2026-11-28 a generated test used about 112 GB of RAM three times before the kernel killed it.

**Now.** They run in a bubblewrap sandbox with a memory limit for the whole process tree ([Pipeline](pipeline.md#the-sandbox)).

**Shown by.** Tests: code in the sandbox cannot read or write files beside the project, has an empty home directory and only a loopback interface, and children that together exceed the limit are killed. The finished projects of six earlier eval runs, the extra tasks and a workspace with private-registry dependencies gave the same results inside and outside it.

**Limits.** It is not a boundary against a determined attacker: the system directories and the toolchain are readable, the shared build directory is writable (one project could poison another's cached build), and dependencies a plan adds are downloaded outside it (their code runs only inside). An existing project whose tests need the network or files elsewhere fails under it (`sandbox_read`, `sandbox = "off"`).

**Reached** (2026-11-28 and 29): it was on in every run of the fixed build, 62 of 65 main tasks passed, and no log shows it refusing something a task needed.

## 6. Measurements are too thin

**Wrong.** A few rounds of small tasks cannot separate builds whose results are this close ([Evaluation](evaluation.md#variance)). Whether [memory](memory.md) helps was never measured.

**Now.** `scripts/night.sh` runs the previous build against the current one in alternation under a guard ([Evaluation](evaluation.md#the-testing-session)). The two sessions give a five-round baseline: 12 or 13 of 13 main tasks per round on both builds, 75 and 79 of 90 over all 18 tasks.

**Left.** Telling apart differences of a few percent needs many more runs or harder tasks: the main tasks are nearly all passed.

## 7. Existing and larger projects

**Wrong.** The main eval is mostly new projects of 50 to 400 lines. The test writer sees whole source files only up to half of `context_bytes`; large projects reach the planner as an outline; tests of earlier behaviour are often wrong and dropped.

**Measured** on the two tasks of `evals/tasks-existing` (five runs each, fixed build): `olist` 2 of 5 (a crash on extreme start numbers; 3 or 4 of 12 recorded tests of old behaviour survived), `patchkit` 4 of 5 (usually 22 to 37 tests recorded, once none). Times varied from 2 to 21 minutes.

**The test writer could miss the file a step changes** (found and fixed 2026-11-30). It was shown the old code up to half of `context_bytes`, the files a step names first, but among those in order of file name. In `patchkit` a 29 kB file that is only read came before the 15 kB file being changed, which was then left out. In the [eighth session](evaluation.md#eighth-session-the-new-default-stage) the tests invented a field of a public struct, the code gained it, and the run said `done`. Applying today's rule to the logged plans of all 20 `patchkit` runs, each has a step about the new function whose test writer would not get that file; in 6 of the 20 tests or code used fields the struct does not have or lacked ones it has, and 3 of those 6 failed the hidden check (3 of the other 14). **Now** the changed files come first and a file that does not fit is shown by its declarations (test; on the real `patchkit` sources the changed file is shown whole). It passed in the one run of the [ninth session](evaluation.md#ninth-session-the-test-writers-view-and-the-new-verdict), with no error about a struct's fields in its step tests; whether it passes more often is not known.

**The probe and the tests of features together missed the same file** (found in the ninth session, fixed 2026-11-30). The probe was shown the sources in order of name up to half of `context_bytes` and left out whole what did not fit; the tests of features together were shown the code from before the run the same way, stopping at the first file that did not fit. In `patchkit` that left the probe without `edits.rs`, the file the task changes, and the tests of features together without its old code (they saw its present interface). In 7 of the 10 probed `patchkit` runs of sessions 3 to 9 the probe used a field `content` that `Edit` does not have; in the ninth session 2 of 30 probe tests ran. The one wrong listed test of that session expects behaviour the unseen `apply` does not have. **Now** both get the view the test writer gets, the changed files first (tests; on the real `patchkit` sources both hold `edits.rs` whole). In the one run of the [tenth session](evaluation.md#tenth-session-the-view-of-the-probe) all 30 probe tests ran and the listed test was right; whether that holds over more runs is not known.

**Left.** Nothing was changed in how large projects are shown to the models. Of `olist`'s recorded tests the planner named all 9 removed ones as changed by the task (one run, 2026-11-30); the log does not hold them, so whether rightly is not known.

## 8. Smaller defects and unverified paths

| What | State |
|---|---|
| The chat was a router for the pipeline (new project, change, question) | Rebuilt 2026-12-02 as a tool-using assistant with saved conversations (`--continue`, `--resume`) and notes. **Not yet run with the real model**: whether the 27B model follows the step format, and how long a message takes. The old `clarify` questions (arrow-key lists) are no longer asked; the picker is still there. |
| `/models up` in the chat stated a fixed amount of memory | Fixed: computed from the configured servers. |
| `models fit` / `status` estimate below the measured use of the shipped server | `status` and `up` now count the drafter (1.5 GiB). `fit` on a bare file does not know about one. |
| New projects were never formatted: `rustfmt` rejects the empty `src/lib.rs` they started with, so the run took them for a code base to leave alone. Every session from 2026-11-28 on ran so. | Fixed 2026-11-30, after the sixth session (the file holds a newline; test). In the [seventh session](evaluation.md#seventh-session-the-fixes-of-2026-11-30) 16 of 18 projects came out formatted. |
| An empty edit block, the model's way of saying a file needs no change, was refused as a truncation and cost an attempt (12 of 346 earlier runs). | Fixed 2026-11-30, after the sixth session: it does nothing (test). The seventh session had no such block, so not seen in a real run. |
| A refused change of an expected value stayed a warning ("the code had to meet the original") after the same expectation was changed anyway, by a later accepted change or the override after two refusals (one run of the sixth session said `check these` for it). | Fixed 2026-11-30: only expectations that still stand are reported (tests). An overridden change remains an open issue. The seventh session had no refusal, so not seen in a real run. |
| The file of tests of earlier behaviour is not formatted: it is written without a `cargo fmt` pass, and the later passes put back files the step did not touch. `cargo fmt --check` then fails on a project that passed it before (`patchkit` in one of two sixth-session runs and in the seventh). | Fixed 2026-11-30: formatted when it is written (test). Formatted in the [eighth session](evaluation.md#eighth-session-the-new-default-stage). |
| A compile error in the tests of earlier behaviour lost the whole round (5 of 40 rounds in sessions 3 to 5). | Fixed 2026-11-30: the tests the compiler points at are left out (test). No such error in the eighth session or the tenth. In the ninth one file did not compile (calls of a function the task was yet to add) and nothing of it was kept, so keeping a part is still not seen in a real run. |
| The final review can report requirements as uncovered that are covered: `kvconf` in the seventh session passed its hidden check and said `finished with 4 open issues`; one had a test named for it, three are derives and a public field no assertion line shows. | Cause seen in the eighth session (`lru`): the outline shown to the reviewer left out `where` clauses, derives and fields, and the run added a step that left the code as it was. Fixed 2026-11-30: the review's outline holds them (test; on that `lru` and the `kvconf` code they are there). The [ninth session](evaluation.md#ninth-session-the-test-writers-view-and-the-new-verdict) had no false gap. **A second cause** ([tenth](evaluation.md#tenth-session-the-view-of-the-probe), `patchkit`): of the tests the reviewer was shown only the lines that hold the word `assert`, so an assertion written over several lines shows as a bare `assert_eq!(` (65 of 883 such lines in that session, 11 of 35 in that run). A requirement tested four times that way was called uncovered. The other gap of the run was for behaviour that no test tries and that only a function body shows. Fixed 2026-11-30: each assertion is shown whole, up to 12 KB (tests; on 631 saved projects every assertion outside a string is shown, the most 7.9 KB, and on that `patchkit` the four are there). [Replayed with the model](evaluation.md#replay-of-the-final-review): two false gaps gone, none of 36 planted requirements accepted. The input of a test could still stand on a `let` line not shown: since later that day the test files are shown whole up to 24 KB ([second replay](evaluation.md#second-replay-the-test-files-whole): one project's two such false gaps gone). **Open:** the reviewer sees no function bodies, so behaviour that no test tries can be called uncovered. |
| The final review accepts a requirement of which only a part is met, on evidence for that part (5 or 7 of 36 planted ones in the [second replay](evaluation.md#second-replay-the-test-files-whole)). | Improved 2026-11-30: evidence is asked for every part, and the verdict is written after it instead of first ([third replay](evaluation.md#third-replay-every-part-of-a-requirement): 35 of 36 reported on the first answer against 31, wholly missing ones unchanged). The price: 40 of the projects' own requirements reported against 33, most of them rightly by the stricter rule, a few stricter than called for. In one [session](evaluation.md#eleventh-session-the-stricter-final-review) 1 of 18 runs got gaps (a program whose tests did not run it), and one failed run's requirement still passed on evidence for half of it. Listing the evidence part by part [did not change that](evaluation.md#fourth-replay-evidence-listed-part-by-part). |
| The tests of features together rarely try the second thing that goes wrong on `patchkit`: two edit blocks for one file. Of 9 saved test files, 5 hold two such blocks that do not depend on each other, none two where the second searches for what the first wrote. Run against the project of the [eleventh session](evaluation.md#eleventh-session-the-stricter-final-review), whose fault shows only in that second form, none exposes it; against those of sessions 3 and 10, where later blocks overwrite earlier ones, 4 of the 8 that compile do (2026-11-30, `run/bench/patchkit-miss/`). 3 tests of that session also failed over directories they never made (6 of 54 on `patchkit` in sessions 6 to 11, none elsewhere). | Fixed 2026-12-01 for these two: a rule for items that depend on each other and one for writing files. [Measured](evaluation.md#feature-tests-dependent-items-and-made-directories): files exposing the fault of the eleventh session 2 of 10 before, 8 of 10 after; own-file failures 16 of 100 tests before, 0 of 88 after. More wrong tests (7 against 3, all rejected) and twice the time on `patchkit`; no gain measurable on other libraries. In the [twelfth session](evaluation.md#twelfth-session-both-changes-after-the-eleventh) `patchkit` failed before this stage. |
| The final review's evidence lookup accepted any evidence with one word of three letters or more that occurs in the code outline or the tests, so it rejected little but empty evidence (3 of 3080 non-empty pieces in the third replay, all saying there was none). | Fixed 2026-11-30: a quoted line, a test or a declared item is asked for ([measured on saved answers](evaluation.md#the-evidence-check-on-saved-answers); in the [twelfth session](evaluation.md#twelfth-session-both-changes-after-the-eleventh) it rejected none of 273 answers). Whether the thing covers the requirement is still the reviewer's word alone. |
| An edit block that names the wrong file is refused as not matching it, without saying that its lines stand in another file the step may edit. In the [twelfth session](evaluation.md#twelfth-session-both-changes-after-the-eleventh) this lost `patchkit`: the coder's correction of a wrong test went under the source file three times. 5 of 32 non-matching blocks in 724 saved runs, in 3 runs. | Fixed 2026-12-01: the error names the file (test; replayed on the saved replies, the five blocks filed under the wrong name get the right file and no other refusal gets a hint, where the logs let that be checked). Not yet seen in a real run, so whether the model then corrects the path is not known. |
| A failed feature test that compares through a function of its own (floating-point values) shows no values in the run's output, and the second look can uphold a wrong one (one `matrix` listing in the [twelfth session](evaluation.md#twelfth-session-both-changes-after-the-eleventh)). | **Left as it is** (2026-12-01, saved runs, no model, `run/bench/judge-values/`). Of 203 judged failures in the trial, the sessions and the replays, 78 were upheld, 8 of them wrongly. 24 showed only the failed condition: 4 upheld, 2 wrongly (this one, and one whose judge was not shown the changed function, fixed since); the other 20 were wrong tests, rightly rejected. With expected and actual value: 146, 62 upheld, 3 wrongly. After an `unwrap`: 22, 10 upheld, 3 wrongly. Too few cases to say that missing values make a wrong ruling likelier. |
| When the final review found gaps and no plan for them could be made, the run went on to report the gaps and the log did not say why the plan failed (9 of 33 follow-up plans in the sessions from 2026-11-28 on). | Fixed 2026-11-30: `replan-failed` with the planner's last refusal (test); not yet seen in a real run. |
| An edit to an earlier step's test file that passed the checks was not logged (only edits of the current step's file were). | Fixed 2026-11-30: `earlier-tests-edited` (test; logged once in the ninth session). |
| Overflow when negating the smallest integer | A line in the coder's instructions did not help: `ledger` passed 1 of 5. |
| `artificer run --repo` (git worktrees) | Never run: its test makes commits and is `#[ignore]`d. `cargo test -- --ignored`. |
| Chat | Narrow terminals, long sessions, resizing, a several-choice question and the free-text answer with real output: not verified. |
| Real-command tasks | A full `wc` equivalent did not finish within the chat's time budget on these models. |
| Planning | `markdown` and `calc` runs of 2026-11-27 ended in planning; the two rules behind it were relaxed. A third rule, no step about tests, ended a `kvconf` run in the [ninth session](evaluation.md#ninth-session-the-test-writers-view-and-the-new-verdict) and one `patchkit` run of the second, there on a step about warnings for test files, which was real work. Fixed 2026-11-30: after three tries such a step is folded into its neighbour (test); no plan of the tenth session came to that. A follow-up plan made of that one step has no neighbour and still fails. |

## 9. The command-line check raises false alarms

**Was.** For a program, the final review has the model write example runs and compares them with the built program ([Pipeline](pipeline.md#what-done-means)). Two faults of artificer made it blame correct programs:

* An example run may list input files, which are written before it. When the model listed a file the program keeps itself (`todo.txt`), the stored state was replaced and the next output looked wrong.
* An example could only expect text on stdout, so an expected error or usage message failed although the program printed it on stderr as the task says.

**Cost.** The run then planned repairs of faults that did not exist, which takes time and can change right code, and could end with an open issue. In the recorded runs 32 of 65 with this check had a complaint; 31 messages look like the first fault and 19 like the second (only those of the fourth session were traced).

**Now** (2026-11-29). A file the program has created, changed or removed is not written again, a generated run that expects a failure accepts its text on stderr, and the log holds each example's files and expected text.

**Shown by.** Tests with stand-in programs, and a pipeline test in which a scripted model writes examples of both kinds for a correct program.

**Measured** with the real model (2026-11-29, `run/bench/smoke-check/`, `todo` and `hello` five rounds each, 35 min): 9 of 10 runs passed the hidden check. Of 11 command-line checks one complained, falsely: its last example expected `no tasks` in a directory where the earlier ones had added two, and the run spent 140 s repairing nothing. In 5 of the 6 `todo` checks the model again listed `todo.txt`; going by the logged files, 4 of those would have complained under the old rule. Two checks expected text from a failing run and passed.

**Left.** A program that rewrites its input file in place keeps its own version when a later example lists new content under the same name, which would be a false gap of a new kind. An error text expected from a run that should succeed is still looked for on stdout only. Examples that are wrong in themselves (the order of the runs ignored) and the third false alarm of the fourth session (a tested rule called untested) are different faults. In the same runs one `todo` failed its hidden check and said plain `done`: it answers `done 0` with the usage message and status 2, as a test written by the planner demands; the examples tried 99, and the edge runs, which do try 0, count crashes only ([item 4](#4-wrong-tests-and-misread-tasks)).

**Done when** a session shows no complaint about a program that passes the hidden check. The [fifth session](evaluation.md#fifth-session-shorter-probes-and-the-command-line-fix) did, in 4 checks.

## Tried and not kept

| Idea | Result |
|---|---|
| A model as reviewer (`reviewer = "model"`) | Rejected correct attempts; off. |
| Tests read-only and disputed with the planner (`coder_owns_tests = false`) | Same acceptance (8 of 9), 6.4 against 3.7 minutes a task. |
| Two models (27B planner, 9B coder) | 35 of 39 against 34 of 39, at 6.9 against 2.9 minutes a task; kept as `artificer-duo.toml`. |
| Test names shown to the judge | No gain on the replay. |
| A test-writer rule to feed 0 and too-large numbers everywhere | Wrong expectations, slower runs and the memory incident; narrowed to numbers parsed from text. |
| Several different models cooperating | Set aside by decision before any measurement. |
| A majority of three rulings (`judge_votes = 3`) | 47 of 69 against 44, twice the time. |
| A second working-out of expected values (`verify_tests`) | No gain; fewer tasks passed. |
| Approved test changes raising `check these` | Flagged half of the passing runs. |
| A second question about the result of a rejected test of features together | [45 saved failures](evaluation.md#the-second-question-on-rejected-failures): 2 listed, one plainly wrong, one on an ambiguous task; the one real fault missed. |
