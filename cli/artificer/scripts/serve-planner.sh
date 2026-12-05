#!/usr/bin/env bash
# The one model of the solo setup: Qwen3.8-27B IQ3_S (byteshape) on port 8101, 128k context, on bellows (the settings
# `artificer models up` gives [servers.planner] in artificer.toml). It plans, writes tests and code. The MTP head inside
# the same file drafts 3 tokens after prompt lookup: 159 tok/s on code edits, 78 on new text on lorien's 7900 XTX.
exec bellows serve /mnt/dev/quantized/byteshape/Qwen3.8-27B-GGUF/Qwen3.8-27B-IQ3_S-3.23bpw.gguf \
  --host 127.0.0.1 --port 8101 --served-model-name planner --max-model-len 131072 --max-num-seqs 1 \
  --kv-cache-dtype fp8 --reasoning-parser qwen3 --gpu-memory-utilization 0.85 \
  --speculative-config '{"method":"mtp"}' \
  --reasoning-budget 3072 --reasoning-budget-message "That is enough thinking; I will answer now."
