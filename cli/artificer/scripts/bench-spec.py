#!/usr/bin/env python3
"""Compare speculative-decoding setups for the planner model on coding prompts.

For each setup a llama-server is started on a spare port, the same prompts are sent one at a time, and the server's own
timings (tokens per second, drafted and accepted tokens) are recorded together with the peak VRAM of the card. The
server is stopped before the next setup. Usage: scripts/bench-spec.py [OUT_DIR] [setup ...]
"""
import json
import os
import subprocess
import sys
import threading
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MODEL = "/mnt/dev/quantized/byteshape/Qwen3.8-27B-GGUF/Qwen3.8-27B-IQ3_S-3.23bpw.gguf"
DFLASH = "/mnt/dev/quantized/incoai/Qwen3.8-27B-DFlash2-GGUF/Qwen3.8-27B-DFlash2-Q4_K_M.gguf"
PORT = 8111
VRAM = Path("/sys/class/drm/card1/device/mem_info_vram_used")
BASE = ["llama-server", "-m", MODEL, "--host", "127.0.0.1", "--port", str(PORT), "-ngl", "99", "-c", "131072", "-np", "1",
        "-ctk", "q8_0", "-ctv", "q8_0", "--flash-attn", "on", "--jinja", "--alias", "planner",
        "--reasoning-budget", "3072", "--reasoning-budget-message", "That is enough thinking; I will answer now."]
SETUPS = {
    "none": [],
    "mtp": ["--spec-type", "draft-mtp", "--spec-draft-n-max", "3"],
    "ngram": ["--spec-type", "ngram-mod"],
    "mtp+ngram": ["--spec-type", "draft-mtp,ngram-mod", "--spec-draft-n-max", "3"],
    "dflash": ["-md", DFLASH, "--spec-type", "draft-dflash", "--spec-draft-n-max", "7"],
    "dflash+ngram": ["-md", DFLASH, "--spec-type", "draft-dflash,ngram-mod", "--spec-draft-n-max", "7"],
}

CODER = ("You are a careful software engineer working on a Rust project. Answer only with edit blocks:\n"
         "path\n<<<<<<< SEARCH\nlines to find\n=======\nreplacement\n>>>>>>> REPLACE\n"
         "An empty SEARCH rewrites the whole file.")


def source(rel):
    return (ROOT / "projects" / rel).read_text()[:14000]


def prompts():
    tr, uniq = source("tr/src/lib.rs"), source("uniq/src/lib.rs")
    schema = {"type": "object", "properties": {"steps": {"type": "array", "maxItems": 5, "items": {
        "type": "object", "properties": {"title": {"type": "string"}, "behaviors": {"type": "array", "maxItems": 6,
        "items": {"type": "string"}}}, "required": ["title", "behaviors"]}}}, "required": ["steps"]}
    return [
        ("edit", CODER, f"Add support for a `-s` (squeeze repeats) option to this library.\n\nsrc/lib.rs\n```rust\n{tr}\n```", False, None),
        ("rewrite", CODER, f"Rewrite src/lib.rs as a whole file (empty SEARCH), adding a doc comment to every item and changing nothing else.\n\nsrc/lib.rs\n```rust\n{uniq}\n```", False, None),
        ("tests", "You write the acceptance tests for one step. Answer with one Rust test file in a code block.",
         f"Write integration tests for these behaviours: counting, -d, -u, -i, empty input, no final newline.\n\nsrc/lib.rs\n```rust\n{uniq}\n```", False, None),
        ("fix-think", CODER, "`cargo check` fails with:\nerror[E0425]: cannot find function `parse_set` in this scope\n\nFix it.\n\nsrc/lib.rs\n```rust\n"
         + tr.replace("fn parse_set", "fn parse_set_old", 1) + "\n```", True, None),
        ("plan", "You are the planner of a coding agent. Reply with the plan as JSON.",
         "Plan a Rust equivalent of the `cut` command with -f, -c, -d and -s, reading stdin or one file.", False, schema),
        ("explain", "You are a helpful engineer.",
         f"Review this code and describe its weaknesses in prose.\n\n```rust\n{tr}\n```", False, None),
    ]


def post(body, timeout=900):
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", json.dumps(body).encode(),
                                 {"content-type": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.load(r)


class Peak(threading.Thread):
    def __init__(self):
        super().__init__(daemon=True)
        self.peak, self.done = 0, False

    def run(self):
        while not self.done:
            self.peak = max(self.peak, int(VRAM.read_text()))
            time.sleep(0.2)


def run_setup(name, out):
    idle = int(VRAM.read_text())
    log = open(out / f"{name}.log", "w")
    server = subprocess.Popen(BASE + SETUPS[name], stdout=log, stderr=subprocess.STDOUT)
    result = {"setup": name, "idle_vram": idle, "requests": []}
    try:
        start = time.time()
        while True:
            if server.poll() is not None:
                result["error"] = f"server exited with {server.returncode}"
                return result
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{PORT}/health", timeout=2)
                break
            except Exception:
                if time.time() - start > 240:
                    result["error"] = "server did not become healthy"
                    return result
                time.sleep(2)
        result["loaded_vram"] = int(VRAM.read_text())
        peak = Peak()
        peak.start()
        for label, system, user, think, schema in prompts():
            body = {"model": "planner", "temperature": 0.3, "seed": 7, "max_tokens": 6000 if think else 2500,
                    "chat_template_kwargs": {"enable_thinking": think},
                    "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}]}
            if schema:
                body["response_format"] = {"type": "json_schema", "json_schema": {"name": "plan", "schema": schema}}
            t = time.time()
            try:
                reply = post(body)
            except Exception as e:
                result["requests"].append({"prompt": label, "error": str(e)[:300]})
                continue
            tm = reply.get("timings", {})
            row = {"prompt": label, "wall": round(time.time() - t, 1), "tokens": tm.get("predicted_n"),
                   "tps": tm.get("predicted_per_second"), "gen_ms": tm.get("predicted_ms"),
                   "prompt_ms": tm.get("prompt_ms"), "draft": tm.get("draft_n"),
                   "accepted": tm.get("draft_n_accepted"), "finish": reply["choices"][0].get("finish_reason"),
                   "text": reply["choices"][0]["message"].get("content", "")}
            result["requests"].append(row)
            print(f"{name:13} {label:10} {row['tokens']} tok  {row['tps'] and round(row['tps'], 1)} tok/s  "
                  f"accepted {row['accepted']}/{row['draft']}", flush=True)
        peak.done = True
        peak.join()
        result["peak_vram"] = peak.peak
    finally:
        server.terminate()
        try:
            server.wait(30)
        except subprocess.TimeoutExpired:
            server.kill()
            server.wait()
        log.close()
        time.sleep(5)
    return result


def main():
    out = Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "run" / "bench" / time.strftime("spec-%Y%m%d-%H%M"))
    out.mkdir(parents=True, exist_ok=True)
    chosen = sys.argv[2:] or list(SETUPS)
    for name in chosen:
        result = run_setup(name, out)
        (out / f"{name}.json").write_text(json.dumps(result, indent=1))
        if "error" in result:
            print(f"{name}: {result['error']} (see {out / (name + '.log')})", flush=True)
    print("DONE", out, flush=True)


if __name__ == "__main__":
    main()
