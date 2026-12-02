#!/usr/bin/env bash
# Worker (coder + reviewer): Qwen3.5-9B IQ4_XS (byteshape) on port 8102; two slots so both roles can run at once.
exec llama-server -m /mnt/dev/quantized/byteshape/Qwen3.5-9B-GGUF/Qwen3.5-9B-IQ4_XS-4.20bpw.gguf \
  --host 127.0.0.1 --port 8102 -ngl 99 -c 32768 -np 2 -ctk q8_0 -ctv q8_0 --flash-attn on --jinja --alias worker
