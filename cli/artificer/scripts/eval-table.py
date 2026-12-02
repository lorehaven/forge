#!/usr/bin/env python3
"""Render eval results as markdown: `scripts/eval-table.py run/eval/baseline run/eval/p6 ...` (a directory with
results.json, or a results.json file). One row per task, one column group per run, plus totals."""
import json, os, sys

def load(path):
    p = path if path.endswith(".json") else os.path.join(path, "results.json")
    if path.endswith(".json"):
        name = os.path.basename(path)[:-5].replace("-results", "")
    else:
        name = os.path.basename(path.rstrip("/"))
    return name, json.load(open(p))

runs = [load(a) for a in sys.argv[1:]]
ids = sorted({o["id"] for _, r in runs for o in r})
head = "| Task | " + " | ".join(name for name, _ in runs) + " |"
print(head)
print("|---|" + "---|" * len(runs))
for i in ids:
    row = []
    for _, r in runs:
        o = next((x for x in r if x["id"] == i), None)
        if o is None:
            row.append("n/a")
        else:
            mark = "yes" if o["accepted"] else "NO"
            row.append(f"{mark} {o['seconds']}s ({o['worker_attempts']}w+{o['planner_attempts']}p)")
    print(f"| `{i}` | " + " | ".join(row) + " |")
tot = []
for _, r in runs:
    acc = sum(o["accepted"] for o in r)
    secs = sum(o["seconds"] for o in r)
    tot.append(f"**{acc}/{len(r)}**, {secs // 60} min")
print("| accepted, total time | " + " | ".join(tot) + " |")
