---
title: Terminal UI
parent: artificer
grand_parent: Command-line tools
nav_order: 7
---

A terminal *dashboard* for one run (not a conversation: for that see [Chat](chat.md)), built on `forge-tui` (the styled lines and widgets) and `quench-cli` (raw mode, keys, the alternate screen), like the full-screen views of the other tools. Source: `src/tui.rs`. The view is a pure function of the run's [log events](pipeline.md#the-log): `App::apply` turns one event into a state change and `draw` renders the state, so a live run and a finished log file look the same. Verified: the state machine and a rendered frame by unit tests (`tui::tests`, using ratatui's test backend); the whole event loop under a pseudo-terminal (`script`) following a finished log, switching panes with Tab and quitting with `q` (exit code 0); and a live `tui new` with the real models in a pseudo-terminal, cancelled with `q` mid-run. *Unverified*: a long live run watched by a person, and terminals narrower than 100 columns.

```text
┌ artificer · A library crate named `roman` with two public functions ... ─────────────────────────┐
│ DONE · 24 tests pass   01:04   3012 tokens generated                                             │
└──────────────────────────────────────────────────────────────────────────────────────────────────┘
┌ steps ───────────────────────┐┌ gate / checks (tab: next) ──────────────────────────────────────┐
│ ✔ 1. Implement to_roman      ││ build and tests passed                                          │
│ ✔ 2. Implement from_roman  (2││                                                                 │
└──────────────────────────────┘└─────────────────────────────────────────────────────────────────┘
┌ log ─────────────────────────────────────────────────────────────────────────────────────────────┐
│ [step] 2/2: Implement from_roman                                                                 │
│ gate: passed                                                                                     │
└──────────────────────────────────────────────────────────────────────────────────────────────────┘
 q quit · tab switch pane · ↑/↓ scroll
```

(Layout sketch; the glyphs and panes are the real ones. Since 2026-12-02 the dashboard has the same look as the [chat](chat.md#a-conversation): the forge colours on a page background, rounded cards, the stage as a soft badge, `✓`/`✕` marks, and the keys as chips in the footer; `ARTIFICER_THEME` and `NO_COLOR` apply here too.)

* **Header**: the task, the current stage and its detail (`work · attempt 2/4 by planner`), or `DONE`/`FAILED` with the number of passing tests and open gaps; elapsed time (from the log's timestamps) and the tokens the models have generated so far.
* **Steps**: the plan, one line per step: `·` pending, `▶` running, `✓` done, `✕` failed, with the attempts used. A replan keeps the finished steps and replaces the rest.
* **Detail pane** (Tab cycles): the latest *gate or check output* or edit errors; the worker's last reply; the planner's tests for the current step. ↑/↓ scroll it.
* **Log**: the last five stage lines, and the latest lesson that was written to [memory](memory.md).

## Commands

```text
artificer tui new DIR TASK       # like `new`, with the view
artificer tui feature DIR TASK   # like `feature`
artificer tui run --repo REPO TASK
artificer tui watch RUN/log.jsonl   # follow a log written by another process, or a finished one
```

The first three run the pipeline in a background task and stream its events to the view. After the run ends the view stays open until `q`; the usual summary is printed afterwards. Pressing `q` (or Esc) while the run is still going stops it the way Ctrl-C does: the step in progress is reverted, the report is written and the summary shows an `(interrupted)` step (verified in a real run: `q` pressed during the final review's follow-up steps; exit code `1`). `watch` re-reads the file every 400 ms.
