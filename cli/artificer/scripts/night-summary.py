#!/usr/bin/env python3
"""Summarise a `night.sh` session, partial or complete. Usage: night-summary.py OUT_DIR"""
import collections
import glob
import json
import os
import re
import sys

ARMS = ["base", "new", "verify"]


def load(out):
    """(set, arm) -> {task: [outcomes]}"""
    runs = collections.defaultdict(lambda: collections.defaultdict(list))
    for path in sorted(glob.glob(f"{out}/results/*/results.json")):
        label = os.path.basename(os.path.dirname(path))
        match = re.fullmatch(r"(core|extra|existing)-(\w+)-r(\d+)", label)
        if not match:
            continue
        for o in json.load(open(path)):
            runs[(match[1], match[2])][o["id"]].append(o)
    return runs


def mean(values):
    return sum(values) / len(values) if values else 0.0


def totals(outcomes):
    if not outcomes:
        return "-"
    passed = sum(o["accepted"] for o in outcomes)
    attempts = mean([o["worker_attempts"] + o["planner_attempts"] for o in outcomes])
    return f"{passed}/{len(outcomes)}, {mean([o['seconds'] for o in outcomes]) / 60:.1f} min, {attempts:.1f} attempts"


def main():
    out = sys.argv[1]
    runs = load(out)
    print("# Testing session\n")
    for name in ("core", "extra", "existing"):
        arms = [a for a in ARMS if (name, a) in runs]
        if not arms:
            continue
        tasks = sorted({t for a in arms for t in runs[(name, a)]})
        print(f"## {name} tasks\n")
        print("| Task | " + " | ".join(arms) + " |\n|---|" + "---|" * len(arms))
        for t in tasks:
            cells = []
            for a in arms:
                o = runs[(name, a)].get(t, [])
                cells.append(f"{sum(x['accepted'] for x in o)}/{len(o)}, {mean([x['seconds'] for x in o]) / 60:.1f} min" if o else "-")
            print(f"| `{t}` | " + " | ".join(cells) + " |")
        print("| **all** | " + " | ".join(totals([o for v in runs[(name, a)].values() for o in v]) for a in arms) + " |\n")

    print("## What the runs said and did (all task sets)\n")
    print("`base` writes no verdicts or counts of test changes.\n")
    arms = [a for a in ARMS if any(k[1] == a for k in runs)]
    every = {a: [o for k, v in runs.items() if k[1] == a for os_ in v.values() for o in os_] for a in arms}

    def count(a, f):
        return sum(1 for o in every[a] if f(o))

    def per_run(a, key):
        have = [o[key] for o in every[a] if key in o]
        return f"{mean(have):.2f}" if have else "-"

    rows = [
        ("runs", lambda a: str(len(every[a]))),
        ("failed the hidden check", lambda a: str(count(a, lambda o: not o["accepted"]))),
        ("... of those, reported plain `done`", lambda a: str(count(a, lambda o: not o["accepted"] and o.get("verdict") == "done")) if a != "base" else "-"),
        ("passed, reported plain `done`", lambda a: str(count(a, lambda o: o["accepted"] and o.get("verdict") == "done")) if a != "base" else "-"),
        ("passed, but asked to check", lambda a: str(count(a, lambda o: o["accepted"] and o.get("verdict") not in (None, "", "done"))) if a != "base" else "-"),
        ("test files edited by the coder, per run", lambda a: per_run(a, "tests_edited")),
        ("expectation changes accepted, per run", lambda a: per_run(a, "changes_accepted")),
        ("expectation changes refused, per run", lambda a: per_run(a, "changes_refused")),
        ("expectations corrected up front, per run", lambda a: per_run(a, "rederived")),
        ("warnings per run", lambda a: per_run(a, "warnings")),
        ("timed out", lambda a: str(count(a, lambda o: o["timed_out"]))),
    ]
    if arms:
        print("| | " + " | ".join(arms) + " |\n|---|" + "---|" * len(arms))
        for title, f in rows:
            print(f"| {title} | " + " | ".join(f(a) for a in arms) + " |")

    failures = [(k, t, o) for k, v in sorted(runs.items()) for t, os_ in v.items() for o in os_ if not o["accepted"]]
    if failures:
        print("\n## Failures\n")
        for (name, arm), task, o in failures:
            detail = " ".join(o["detail"].split())[:220]
            print(f"- `{task}` ({arm}): {o.get('verdict') or 'no verdict'}; {detail}\n  log: {o['log']}")

    logs = glob.glob(f"{out}/results/*/runs/*/log.jsonl")
    found = collections.Counter()
    for path in logs:
        for line in open(path):
            try:
                kind = json.loads(line)["kind"]
            except (ValueError, KeyError):
                continue
            if kind in ("library-probe", "library-probe-skipped", "tests-rederived", "tests-rederive-failed", "files-changed", "tdd-skipped", "characterize-failed", "error"):
                found[kind] += 1
    if found:
        print("\n## Events of the new stages\n")
        print("\n".join(f"- {k}: {n}" for k, n in sorted(found.items())))

    judged = sorted(glob.glob(f"{out}/judge/*.json"))
    if judged:
        print("\n## Judge on the fixed cases\n\n| Variant | Right per round | To accept | To refuse | Seconds per case |\n|---|---|---|---|---|")
        for path in judged:
            r = json.load(open(path))
            rounds = collections.defaultdict(list)
            for x in r:
                rounds[x["round"]].append(x["accepted"] == x["expected"])
            side = lambda want: [x["accepted"] == x["expected"] for x in r if x["expected"] == want]
            print(f"| {os.path.basename(path)[:-5]} | " + ", ".join(f"{sum(v)}/{len(v)}" for _, v in sorted(rounds.items()))
                  + f" | {sum(side(True))}/{len(side(True))} | {sum(side(False))}/{len(side(False))} | {mean([x['seconds'] for x in r]):.1f} |")

    temps = open(f"{out}/temps.log").read() if os.path.exists(f"{out}/temps.log") else ""
    for name in ("junction", "memory"):
        v = [int(x) for x in re.findall(rf"{name}=(\d+)", temps)]
        if v:
            print(f"\nGPU {name} temperature: peak {max(v)} C, mean {mean(v):.0f} C")
    free = [int(x) for x in re.findall(r"free_gib=(\d+)", temps)]
    if free:
        print(f"\nLeast free memory: {min(free)} GiB")


if __name__ == "__main__":
    main()
