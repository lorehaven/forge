#!/usr/bin/env bash
# The overnight comparison: each setup runs the eval REPS times, interleaved (all setups once, then again), so that a run
# cut short still leaves a balanced picture. The model servers are switched between setups.
#
#   solo   artificer.toml (one 27B with its drafter)                       all tasks
#   duo    artificer-duo.toml (27B planner + 9B worker)                    all tasks
#   off    solo without the test-change judge and compiler suggestions      the hard tasks only
#
# Usage: scripts/eval-matrix.sh OUT_DIR. Rerunning with the same OUT_DIR skips eval runs that already finished.
# MAX_RUNS=1 stops after that many new eval runs (0, the default: all of them). The model servers are stopped on exit.
set -u
cd "$(dirname "$0")/.."
OUT=${1:?usage: eval-matrix.sh OUT_DIR}
REPS=${REPS:-3}
HARD=tinycsv,todo,markdown,shapes,matrix,calc
MAX_RUNS=${MAX_RUNS:-0}
ran=0
mkdir -p "$OUT"
# frozen copies: rebuilding or editing the project during the night must not change what is measured
[ -x "$OUT/artificer" ] || cp target/release/artificer "$OUT/artificer"
[ -f "$OUT/solo.toml" ] || cp artificer.toml "$OUT/solo.toml"
[ -f "$OUT/duo.toml" ] || cp artificer-duo.toml "$OUT/duo.toml"
[ -f "$OUT/off.toml" ] || sed 's/^\[pipeline\]$/[pipeline]\nverify_test_changes = false\ncompiler_suggestions = false/' artificer.toml > "$OUT/off.toml"
[ -d "$OUT/tasks" ] || cp -r evals/tasks "$OUT/tasks"
ART="$OUT/artificer"

say() { echo "$(date '+%F %T') $*" | tee -a "$OUT/matrix.log"; }

stop_servers() {
    "$ART" --config "$OUT/duo.toml" models down >>"$OUT/servers.log" 2>&1
    for _ in $(seq 60); do pgrep -x llama-server >/dev/null || return 0; sleep 2; done
    return 1
}

scripts/gputemps.sh >>"$OUT/temps.log" 2>&1 &
TEMPS=$!
trap 'kill $TEMPS 2>/dev/null; stop_servers' EXIT

for rep in $(seq "$REPS"); do
    for arm in solo duo off; do
        label="$arm-r$rep"
        if [ -f "$OUT/done-$label" ]; then say "skip $label (done)"; continue; fi
        if ! stop_servers; then say "FAIL $label: a llama-server will not stop"; continue; fi
        if ! "$ART" --config "$OUT/$arm.toml" models up >>"$OUT/servers.log" 2>&1 \
            || ! "$ART" --config "$OUT/$arm.toml" ping >>"$OUT/servers.log" 2>&1; then
            say "FAIL $label: the model servers did not come up (see servers.log)"; continue
        fi
        only=()
        [ "$arm" = off ] && only=(--only "$HARD")
        rm -rf "$OUT/results/$label"
        say "start $label"
        if "$ART" --config "$OUT/$arm.toml" eval --tasks "$OUT/tasks" --out "$OUT/results" --label "$label" \
            --timeout-secs 2400 "${only[@]}" >"$OUT/$label.log" 2>&1; then
            touch "$OUT/done-$label"; say "done $label"
        else
            say "FAIL $label: eval exited with an error (see $label.log)"
        fi
        python3 scripts/eval-summary.py "$OUT" >"$OUT/SUMMARY.md" 2>>"$OUT/matrix.log"
        ran=$((ran + 1))
        if [ "$MAX_RUNS" -gt 0 ] && [ "$ran" -ge "$MAX_RUNS" ]; then
            say "STOPPED after $ran run(s) (MAX_RUNS)"; exit 0
        fi
    done
done
say "ALL DONE"
