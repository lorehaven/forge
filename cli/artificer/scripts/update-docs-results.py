#!/usr/bin/env python3
"""Regenerate the results tables of docs/cli/artificer/evaluation.md from run/eval/*/results.json.
Usage: scripts/update-docs-results.py   (edit RUNS below to change which runs are shown)"""
import json, os, re, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DOC = os.path.join(ROOT, "docs/cli/artificer/evaluation.md")
RUNS = [
    ("baseline", "run/eval/baseline"),
    ("p6", "run/eval/p6"),
    ("p7 (partial)", "run/eval/p7-partial-results.json"),
    ("p8", "run/eval/p8"),
    ("p9", "run/eval/p9"),
]
# the final column takes, per task, the newest of these runs that contains it
LATEST_FROM = ["run/eval/p8", "run/eval/p9"]
RUNS = [(n, p) for n, p in RUNS if os.path.exists(os.path.join(ROOT, p if p.endswith(".json") else p + "/results.json"))]

def load(path):
    p = os.path.join(ROOT, path if path.endswith(".json") else path + "/results.json")
    return json.load(open(p))

def latest():
    merged = {}
    for path in LATEST_FROM:
        full = os.path.join(ROOT, path + "/results.json")
        if os.path.exists(full):
            for o in json.load(open(full)):
                merged[o["id"]] = o
    return [merged[k] for k in sorted(merged)]

LATEST = latest()
ids = sorted({o["id"] for _, p in RUNS for o in load(p)})
lines = ["| Task | " + " | ".join(n for n, _ in RUNS) + " | latest build |", "|---|" + "---|" * (len(RUNS) + 1)]
for i in ids:
    row = []
    for _, p in RUNS:
        o = next((x for x in load(p) if x["id"] == i), None)
        if o is None:
            row.append("not run")
        else:
            row.append(("yes" if o["accepted"] else "**NO**") + f" {o['seconds']}s ({o['worker_attempts']}w+{o['planner_attempts']}p)")
    o = next((x for x in LATEST if x["id"] == i), None)
    row.append("not run" if o is None else ("yes" if o["accepted"] else "**NO**") + f" {o['seconds']}s ({o['worker_attempts']}w+{o['planner_attempts']}p)")
    lines.append(f"| `{i}` | " + " | ".join(row) + " |")
tot = []
for _, p in RUNS:
    r = load(p)
    tot.append(f"**{sum(o['accepted'] for o in r)}/{len(r)}** in {sum(o['seconds'] for o in r) // 60} min")
tot.append(f"**{sum(o['accepted'] for o in LATEST)}/{len(LATEST)}** in {sum(o['seconds'] for o in LATEST) // 60} min")
lines.append("| accepted, total time | " + " | ".join(tot) + " |")
table = "\n".join(lines)

text = open(DOC).read()
text = re.sub(r"<!-- results:start -->.*<!-- results:end -->", "<!-- results:start -->\n" + table + "\n<!-- results:end -->", text, flags=re.S)
open(DOC, "w").write(text)
print(table)
