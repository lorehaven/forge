---
title: Models
parent: artificer
grand_parent: Command-line tools
nav_order: 4
---

Which models artificer runs, what they cost in VRAM, and the `artificer models` commands that list, size, start and stop them. Source: `src/models.rs`, `scripts/serve-*.sh`, `foreman.toml`. Machine: the dev host `lorien`, one Radeon RX 7900 XTX (24 GB, `rocm-smi` reports 25.75 GB total of which about 2.35 GiB is the desktop's), 123 GB of RAM, bellows 0.3.0 (the default engine since 2026-12-05), llama.cpp from the Arch `llama-cpp` and `ggml-hip` packages.

## The model set

**Default: solo** (`artificer.toml`, since 2026-11-27). One model does everything:

| Roles | Model | File | Size | Served as |
|---|---|---|---|---|
| Planner and coder (first attempts without thinking, retries with it) | Qwen3.8-27B, byteshape `IQ3_S` 3.23 bpw, with the MTP drafter inside the file | `/mnt/dev/quantized/byteshape/Qwen3.8-27B-GGUF/Qwen3.8-27B-IQ3_S-3.23bpw.gguf` | 10.3 GiB | `:8101`, alias `planner`, 131072 context, 1 slot, bellows with `mtp = true` (the MTP head drafts), 85% of the GPU's memory |

Both `[models.*]` entries point at that server with `max_tokens = 16384`; `context_bytes = 80000`; `prefetch_tests = false`. Why solo: in 83 logged runs the 9B worker's first attempt passed 24 % of the time (12 % in the last six) at about 17 s per attempt against about 84 s for the planner, roughly break-even, and it cost about 6 GiB. Compared on the eval afterwards (2026-11-27, three rounds of 13 tasks each): solo 34 accepted of 39 at 2.9 minutes a task, the pair 35 of 39 at 6.9 ([Evaluation](evaluation.md#other-comparisons)). Solo stays the default.

### Speculative decoding, measured

With bellows (the default engine): see [Configuration](configuration.md#serversname) for its MTP numbers against llama-server's. The table below is llama-server's, which chose MTP as its drafter. `scripts/bench-spec.py` (six coding prompts, one run each, planner at 131072 context, 7900 XTX; speed is all generated tokens over all generation time; VRAM is the whole card including about 2.6 GiB of desktop):

| Setup | tok/s | Speedup | Peak VRAM | Free |
|---|---|---|---|---|
| none | 43.7 | 1.00x | 17.8 GiB | 6.2 GiB |
| **MTP** (in the model file) | **91.7** | **2.10x** | **19.3 GiB** | **4.7 GiB** |
| MTP + n-gram | 87.6 | 2.01x | 19.3 GiB | 4.7 GiB |
| n-gram only | 52.3 | 1.20x | 17.8 GiB | 6.2 GiB |
| DFlash2 `Q4_K_M` (1.06 GiB download) | 89.5 | 2.05x | 20.8 GiB | 3.2 GiB |
| DFlash2 + n-gram | 85.4 | 1.96x | 20.8 GiB | 3.2 GiB |

Per prompt MTP gave 1.7x to 2.3x (higher on code, lower on prose). Adding n-gram lookup helped file edits and rewrites (up to 3.2x) and hurt test writing. DFlash2 was faster on short code prompts (about 3.1x) and slower with thinking. Replies differ in length between setups (sampling), so the totals are approximate.

### Two-model setup (`artificer-duo.toml`)

| Role | Model | File | Size | Served as |
|---|---|---|---|---|
| Planner (plans, writes tests, takes over failing steps, reviews the product) | Qwen3.8-27B, byteshape `IQ3_S` 3.23 bpw | as above | 10.3 GiB | `:8101`, alias `planner`, 32768 context, 1 slot |
| Worker (first attempts, README, lessons) | Qwen3.5-9B, byteshape `IQ4_XS` 4.20 bpw | `/mnt/dev/quantized/byteshape/Qwen3.5-9B-GGUF/Qwen3.5-9B-IQ4_XS-4.20bpw.gguf` | 4.4 GiB | `:8102`, alias `worker`, 2 slots of 16384 |

All are fully offloaded (`-ngl 99`) with an 8-bit KV cache and flash attention. Thinking is capped at 3072 tokens by the server (`--reasoning-budget`). The VRAM figures below are for the two-model setup.

**Measured VRAM** (`rocm-smi`, GPU memory in use minus the desktop's 2.35 GiB):

| Configuration | Measured | `models fit` estimate |
|---|---|---|
| Planner alone, 16384 context | 11.2 GiB | 12.0 GiB |
| Worker added (2 x 16384) | +5.2 GiB | 6.1 GiB |
| Both, planner at 32768 context and 1 slot | 17.0 GiB | 18.6 GiB |

The estimate is a little pessimistic on purpose; it leaves 5 to 6 GiB free on this card with both models loaded.

**Speed**, from `artificer models bench` (one fixed 82-token coding prompt, 400 generated tokens, prompt cache off, servers otherwise idle; run twice, repeatable to 1 %):

```text
planner  prompt    82 tokens at    490 tok/s · generation  400 tokens at  43.7 tok/s
worker   prompt    82 tokens at   1214 tok/s · generation  400 tokens at 106.2 tok/s
```

A server that sends no timings of its own (bellows) is timed from the client instead: the prompt alone with one output token, then the whole answer, each with a fresh prefix so nothing is cached; generation speed is the difference. Prompt speed on such a short prompt is a rough figure. In the pipeline a plan of about 4000 tokens takes about 1m50s, a planner-written test file of 80 lines about 20 s, a worker attempt 3 to 15 s, and an attempt by the planner model (about 3600 tokens on average, with its short thinking) about 90 s.

The byteshape files were chosen because they allocate bits per tensor to a target average (`IQ3_S-3.23bpw` is the largest 27B variant that leaves room for a context); the alternatives considered for the planner slot were `ISTA-DASLab/Qwen3.8-27B-GSQ-RCO-GGUF IQ3_XXS` (9.4 GiB) and `unsloth/Qwen3.8-27B-GGUF UD-IQ3_XXS` (10.2 GiB). No comparison between the quantisations was run. MLX files (`mlx-community/...`) do not run on this machine: MLX is Apple-silicon only.

## list

```text
$ artificer models list
  14.5 GiB  qwen3next   48 blocks  ctx  262144  /mnt/dev/quantized/Qwen3-Coder-Next-Q4_K_M/Qwen3-Coder-Next-Q4_K_M-00001-of-00004.gguf
   4.4 GiB  qwen35      32 blocks  ctx  262144  /mnt/dev/quantized/byteshape/Qwen3.5-9B-GGUF/Qwen3.5-9B-IQ4_XS-4.20bpw.gguf  [server: worker]
  10.3 GiB  qwen35      65 blocks  ctx  262144  /mnt/dev/quantized/byteshape/Qwen3.8-27B-GGUF/Qwen3.8-27B-IQ3_S-3.23bpw.gguf  [server: planner]
```

(excerpt; real output). Only the first shard of a split model is listed and its size is that file's, not the model's total. Metadata comes from the GGUF header, read without touching the tensors (`read_gguf`: format versions 2 and 3; unit tests build a header by hand).

## fit

```text
$ artificer models fit .../Qwen3.8-27B-IQ3_S-3.23bpw.gguf --context 32768
...: 65 blocks, 4 KV heads x 256 dims, attention every 4th block
weights 10.3 GiB + KV cache 1.06 GiB (q8_0, 32768 tokens) + overhead 1.2 GiB = 12.5 GiB
free VRAM now: 4.5 GiB -> does NOT fit (stop a server first)
```

The estimate is `file size + KV cache + 1.2 GiB`. The KV cache is `2 (K and V) x attention blocks x KV heads x head dimension x tokens x bytes per element` (f16 2, q8_0 34/32, q4_0 18/32). Hybrid models such as Qwen3.5/3.8 (gated delta net) have full attention only in every Nth block (`full_attention_interval`), which the header gives; only those blocks are counted. The 1.2 GiB covers compute buffers, the recurrent state of the delta-net blocks and the runtime's own context and was fitted to the two measurements above. Beyond the three data points on this page (two large hybrid models, one tiny embedding model) it has not been checked on other architectures, and a mixture-of-experts model run with its experts in system RAM (`--cpu-moe`) needs far less VRAM than its file size suggests: Qwen3-Coder-Next Q4_K_M (about 45 GB of weights) added about 2.6 GiB of VRAM that way, which the estimate does not model.

"Free VRAM now" counts the models that are currently loaded; stop a server first to see what would fit without it.

## status, up, down

`status` prints one line per `[servers.NAME]` of the configuration, then the GPU:

```text
planner    :8101 up    ~12.5 GiB  Qwen3.8-27B-IQ3_S-3.23bpw.gguf  (not started by artificer)
worker     :8102 up     ~6.1 GiB  Qwen3.5-9B-IQ4_XS-4.20bpw.gguf  (not started by artificer)
VRAM: 19.4 GiB used of 24.0 GiB, 4.5 GiB free
```

`up` starts the server's engine (`bellows serve` by default, `llama-server` with `engine = "llama"`) with the arguments listed under [Configuration](configuration.md#serversname), started detached in its own process group with its output in `<run-dir>/models/NAME.log` and its pid in `NAME.pid`. It first checks `/health` (an already answering port is left alone), then the estimate against the free VRAM, and then waits up to 3 minutes for `/health`; it prints the estimated and the measured memory. `down` sends SIGTERM to the pid in the pid file, SIGKILL after 20 s, and does nothing for a server it did not start (`not running (no live pid file)`). Verified with a real `llama-server` process: a 0.1 GiB embedding model (`nomic-embed-text-v1.5.Q4_K_M.gguf`) configured as a throw-away `[servers.tiny]` on port 8199 was started by `up` (`tiny: up on :8199 (estimated 1.3 GiB, measured 0.4 GiB)`), seen by `status` with its pid, and stopped by `down` (`tiny: stopped`, port closed). The two real servers were not touched; they were started by foreman.

The estimate's fixed 1.2 GiB overhead was fitted on the two large models of the pair and **overestimates small ones**: 1.3 GiB predicted against 0.4 GiB measured for the embedding model. For a llama-server that runs a drafting model (`mtp = true` or `--spec-type draft-...`), `status` and `up` add 1.5 GiB (the measured difference above); without it, `up` had printed `estimated 15.7 GiB, measured 16.3 GiB` for the shipped server. `fit` on a bare model file knows nothing of a drafter.

## foreman

`foreman.toml` in the project root runs the solo server: `foreman`, `foreman stop` (VRAM returns to the desktop's about 2.7 GB within a few seconds), `foreman status`, `foreman logs planner`. It starts `scripts/serve-planner.sh`, which carries the same flags as `[servers.planner]` (keep them in step when changing one). The two-model setup is started with `artificer --config artificer-duo.toml models up`, after stopping the solo server (both use port 8101).
