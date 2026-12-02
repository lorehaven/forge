---
title: Memory
parent: artificer
grand_parent: Command-line tools
nav_order: 5
---

Memory keeps short lessons between runs so that a mistake that cost retries once is shown to the model the next time a similar failure comes up. Source: `src/memory.rs`; the hooks are in `src/run.rs` (`learn`, the retry prompt, the planner's notes). Verified: the store, recall and removal by unit tests (five tests in `memory::tests`), the CLI by hand. *Unverified*: whether memory improves results. The eval runs without it by default so that runs stay comparable, and no run with `--memory-dir` was scored against one without.

Not to be confused with the **notes** of the [chat](chat.md#sessions-and-notes) (`notes.md`, per directory and global), which are for you to write and which the assistant reads at every message.

## What is stored

JSON lines, one entry each: `{at, kind, text, tags}`.

| Kind | Written by | Stored in |
|---|---|---|
| `lesson` | the pipeline, when a step needed more than one attempt and then passed | `<run-dir>/memory/_global.jsonl`, shared by every project |
| `note` | `artificer memory add` | `<run-dir>/memory/<project>.jsonl`, for that crate only |

A **lesson** is written by the worker model right after the step passes: it is given the last failure (compiler or test output, trimmed) and the diff that fixed it, and asked for one general sentence of at most 30 words that names the API or rule involved and no project-specific names. Sentences shorter than 20 characters are discarded, duplicates are not stored twice, and the error codes found in the failure (`E0499`) become the entry's tags.

## What is recalled

* For the **planner**, at the start and at every replan: up to 5 entries matching the task (and, when replanning, the progress text).
* For the **worker and the escalated planner**, on every retry of a step: up to 3 entries matching the failure that is being fixed.

Matching is word overlap, not embeddings: an entry's words (three or more letters, common words removed) are intersected with the query's words, and an error-code tag found in the query counts triple. An entry is shown when its tag matches or it shares at least two words, best score first, newest first on ties; project notes come before global lessons. Nothing else is ever put in a prompt.

## Commands

```text
artificer memory --project calc list
artificer memory --project calc add "The parser must treat unary minus as binding tighter than * and /."
artificer memory --project _global forget 3
```

`list` numbers the entries; `forget N` removes entry N. The files are plain text and can be edited by hand. `[pipeline] memory = false` turns the whole feature off; `eval` has no memory directory unless `--memory-dir` is given.
