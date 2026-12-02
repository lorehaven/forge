#!/usr/bin/env python3
"""Summarise the runs of `eval-matrix.sh`: pass counts and times per task and setup, totals on the shared hard tasks,
pipeline events and the GPU temperatures. Works on a partial directory too. Usage: eval-summary.py OUT_DIR"""
import collections
import glob
import json
import os
import re
import sys

HARD = ["tinycsv", "todo", "markdown", "shapes", "matrix", "calc"]
ARMS = ["solo", "duo", "off"]


def load(out):
    runs = collections.defaultdict(list)  # (arm, task) -> outcomes
    events = collections.defaultdict(collections.Counter)
    finished = collections.defaultdict(set)
    for path in sorted(glob.glob(f"{out}/results/*/results.json")):
        label = os.path.basename(os.path.dirname(path))
        arm = label.rsplit("-r", 1)[0]
        for o in json.load(open(path)):
            runs[(arm, o["id"])].append(o)
            finished[arm].add(label)
        for log in glob.glob(f"{out}/results/{label}/runs/*/log.jsonl"):
            for line in open(log):
                try:
                    e = json.loads(line)
                except ValueError:
                    continue
                k, d = e["kind"], e["data"]
                if k == "test-change":
                    events[arm]["test changes accepted" if d["accepted"] else "test changes refused"] += 1
                elif k in ("auto-imports", "auto-fixes", "replan", "step-failed", "cut-off"):
                    events[arm][k] += 1
                elif k == "worker":
                    events[arm]["coding attempts"] += 1
    return runs, events, finished


def cell(outcomes):
    if not outcomes:
        return "-"
    passed = sum(o["accepted"] for o in outcomes)
    mean = sum(o["seconds"] for o in outcomes) / len(outcomes) / 60
    timeouts = sum(o["timed_out"] for o in outcomes)
    return f"{passed}/{len(outcomes)}, {mean:.1f} min" + (f" ({timeouts} timed out)" if timeouts else "")


def total(runs, arm, tasks):
    all_ = [o for t in tasks for o in runs.get((arm, t), [])]
    if not all_:
        return "-"
    passed = sum(o["accepted"] for o in all_)
    return f"**{passed}/{len(all_)}** ({passed / len(all_):.0%}), {sum(o['seconds'] for o in all_) / len(all_) / 60:.1f} min per task"


def main():
    out = sys.argv[1]
    runs, events, finished = load(out)
    tasks = sorted({t for _, t in runs}, key=lambda t: (t not in HARD, t))
    print("# Eval comparison\n")
    print("Finished or partly finished eval runs: " + ", ".join(f"{a} {len(finished[a])}" for a in ARMS) + "\n")
    print("| Task | " + " | ".join(ARMS) + " |\n|---|" + "---|" * len(ARMS))
    for t in tasks:
        print(f"| `{t}`{' *' if t in HARD else ''} | " + " | ".join(cell(runs.get((a, t))) for a in ARMS) + " |")
    print("| hard tasks (*) | " + " | ".join(total(runs, a, HARD) for a in ARMS) + " |")
    print("| all tasks run | " + " | ".join(total(runs, a, tasks) for a in ARMS) + " |")
    print("\n## Pipeline events\n")
    keys = sorted({k for c in events.values() for k in c})
    print("| Event | " + " | ".join(ARMS) + " |\n|---|" + "---|" * len(ARMS))
    for k in keys:
        print(f"| {k} | " + " | ".join(str(events[a][k]) for a in ARMS) + " |")
    temps = open(f"{out}/temps.log").read() if os.path.exists(f"{out}/temps.log") else ""
    for name in ("junction", "memory"):
        v = [float(x) for x in re.findall(rf"{name}=([\d.]+)", temps)]
        if v:
            print(f"\nGPU {name} temperature: peak {max(v):.0f} C, mean {sum(v) / len(v):.0f} C")


if __name__ == "__main__":
    main()
