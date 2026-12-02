#!/usr/bin/env bash
# The one model of the solo setup: Qwen3.8-27B IQ3_S (byteshape) on port 8101, 128k context. It plans, writes tests and
# code. `draft-mtp` uses the drafter inside the same file (measured here: 2.1x faster generation, about 1.5 GiB more VRAM).
exec llama-server -m /mnt/dev/quantized/byteshape/Qwen3.8-27B-GGUF/Qwen3.8-27B-IQ3_S-3.23bpw.gguf \
  --host 127.0.0.1 --port 8101 -ngl 99 -c 131072 -np 1 -ctk q8_0 -ctv q8_0 --flash-attn on --jinja --alias planner \
  --spec-type draft-mtp --spec-draft-n-max 3 \
  --reasoning-budget 3072 --reasoning-budget-message "That is enough thinking; I will answer now."
