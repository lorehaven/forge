#!/usr/bin/env bash
# A testing session, as set up for the fixes of 2026-11-28: the new build against the one before them, an experiment
# that is off by default, and the judge on its fixed cases. Steps run in order of importance and in alternation, so that a session
# cut short still leaves a balanced picture. Finished steps are skipped on a rerun with the same OUT.
#
# Usage: scripts/night.sh --check OUT                  prepare OUT and verify everything that needs no model
#        scripts/night.sh OUT "YYYY-MM-DD HH:MM"       run until done or that time; the model is stopped on exit
#
#   base     an older build to compare with: BASE=DIR holding its `artificer` and `own.toml` (none is kept now)
#   new      the current build, shipped configuration
#   verify   new, with verify_tests = true
#
# Judge variants: new (as shipped), quick (no second look with thinking), votes (majority of three).
#
# A smaller session, from the environment (give the same values again when a session is rerun):
#   ARMS="new base verify"      which builds the eval rounds run
#   ROUNDS=4                    how many rounds
#   JUDGE="new quick votes"     which judge variants; JUDGE="" for none
#
# Task sets: core (evals/tasks, 13), other (evals/tasks-extra and evals/tasks-existing, 5).
set -u
cd "$(dirname "$0")/.."
check=0
[ "${1:-}" = --check ] && { check=1; shift; }
OUT=${1:?usage: night.sh [--check] OUT [DEADLINE]}
BASE=${BASE-}
say() { echo "$(date '+%F %T') $*" | tee -a "$OUT/night.log"; }
# A model server of either engine (bellows, the default, or llama-server) holding the GPU.
server_running() { pgrep -x bellows >/dev/null || pgrep -x llama-server >/dev/null; }

mkdir -p "$OUT/judge"
# frozen copies: rebuilding or editing the project during the session must not change what is measured
# (the crate is a member of the forge workspace: the binary is in the workspace's target directory)
if [ ! -x "$OUT/new" ]; then
    cargo build --release --quiet -p artificer || exit 1
    target=$(cargo metadata --offline --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])') || exit 1
    cp "$target/release/artificer" "$OUT/new"
fi
# the older build to compare with exists only where somebody keeps one: BASE=DIR with its `artificer` and `own.toml`
if [[ " ${ARMS-new} " == *" base "* ]]; then
    [ -x "$OUT/base" ] || cp "${BASE:?the base arm needs BASE=DIR}/artificer" "$OUT/base" || exit 1
    [ -f "$OUT/base.toml" ] || cp "$BASE/own.toml" "$OUT/base.toml"
fi
[ -f "$OUT/new.toml" ] || cp artificer.toml "$OUT/new.toml"
variant() { # NAME KEY VALUE
    [ -f "$OUT/$1.toml" ] || sed -E "s/^$2 = [^ #]+/$2 = $3/" "$OUT/new.toml" >"$OUT/$1.toml"
    grep -qE "^$2 = $3" "$OUT/$1.toml" || { say "FAIL: $OUT/$1.toml does not set $2 = $3"; exit 1; }
}
variant verify verify_tests true
variant votes judge_votes 3
variant quick think_on_refusal false
for set in tasks tasks-extra tasks-existing judge; do
    [ -d "$OUT/evals/$set" ] || { mkdir -p "$OUT/evals" && cp -r "evals/$set" "$OUT/evals/$set"; }
done

# the plan: judge first (minutes), then eval rounds in turn
ARMS=${ARMS-new}
ROUNDS=${ROUNDS-4}
JUDGE=${JUDGE-new quick votes}
for arm in $ARMS; do
    case $arm in new | base | verify) ;; *) say "FAIL: ARMS knows new, base and verify, not '$arm'"; exit 1 ;; esac
done
for variant in $JUDGE; do
    case $variant in new | quick | votes) ;; *) say "FAIL: JUDGE knows new, quick and votes, not '$variant'"; exit 1 ;; esac
done
[[ $ROUNDS =~ ^[1-9][0-9]?$ ]] || { say "FAIL: ROUNDS must be a number from 1 to 99, not '$ROUNDS'"; exit 1; }
steps=()
for variant in $JUDGE; do steps+=("judge:$variant"); done
for r in $(seq "$ROUNDS"); do
    for pair in core:new core:base other:new other:base core:verify; do
        [[ " $ARMS " == *" ${pair#*:} "* ]] && steps+=("$pair:$r")
    done
done
[ ${#steps[@]} -gt 0 ] || { say "FAIL: nothing to run"; exit 1; }

if [ "$check" = 1 ]; then
    failed=0
    need() { if "${@:2}" >/dev/null 2>&1; then echo "ok    $1"; else echo "FAIL  $1"; failed=1; fi; }
    need "bubblewrap sandbox" bwrap --unshare-all --ro-bind / / --proc /proc --dev /dev true
    need "memory scope (systemd --user)" systemd-run --user --scope --quiet --collect -- true
    need "GPU temperature" scripts/guard.sh "$(date -d '+1 min' '+%F %T')" /dev/null true
    need "bellows or llama-server installed" sh -c 'command -v bellows || command -v llama-server' 
    for c in new verify votes quick; do
        need "configuration $c.toml" "$OUT/new" --config "$OUT/$c.toml" memory --run-dir "$OUT/check" --project x list
    done
    [ -x "$OUT/base" ] && need "configuration base.toml" "$OUT/base" --config "$OUT/base.toml" memory --run-dir "$OUT/check" --project x list
    need "model file" test -f "$(sed -n 's/^gguf = "\(.*\)"/\1/p' "$OUT/new.toml" | head -1)"
    rm -rf "$OUT/check"
    echo "GPU power cap: $(($(cat /sys/class/drm/card1/device/hwmon/hwmon0/power1_cap) / 1000000)) W"
    echo "model server running now: $(server_running && echo YES || echo no)"
    echo "steps: ${steps[*]}"
    exit "$failed"
fi

end=${2:?give the time to stop at, as \"YYYY-MM-DD HH:MM\"}
date -d "$end" >/dev/null || exit 1
if [ -z "${NIGHT_INHIBITED:-}" ]; then
    # Without an interactive session (an agent's shell, say) polkit refuses the lock: go on without it and say so.
    if systemd-inhibit --what=sleep:idle --who=artificer-eval --why="check" true >/dev/null 2>&1; then
        NIGHT_INHIBITED=1 exec systemd-inhibit --what=sleep:idle --who=artificer-eval --why="artificer eval" \
            scripts/night.sh "$OUT" "$end"
    fi
    say "WARNING: no sleep inhibitor (systemd-inhibit was refused); nothing stops the machine from suspending"
fi
if server_running; then
    say "FAIL: a model server (bellows or llama-server) is already running; stop it first (it might not be the model to be measured)"
    exit 1
fi
cleanup() {
    "$OUT/new" --config "$OUT/new.toml" models --run-dir "$OUT/run" down >>"$OUT/servers.log" 2>&1
    python3 scripts/night-summary.py "$OUT" >"$OUT/SUMMARY.md" 2>>"$OUT/night.log"
    say "ended; model stopped; model server running: $(server_running && echo YES || echo no)"
}
trap cleanup EXIT
say "session until $end; GPU power cap $(($(cat /sys/class/drm/card1/device/hwmon/hwmon0/power1_cap) / 1000000)) W"
"$OUT/new" --config "$OUT/new.toml" models --run-dir "$OUT/run" up >>"$OUT/servers.log" 2>&1 \
    && "$OUT/new" --config "$OUT/new.toml" ping >>"$OUT/servers.log" 2>&1 \
    || { say "FAIL: the model server did not come up (see servers.log)"; exit 1; }

# Runs one guarded command; ends the session when the guard had to stop it.
guarded() { # LOG COMMAND...
    local log=$1
    shift
    scripts/guard.sh "$end" "$OUT/temps.log" "$@" >"$log" 2>&1
    local status=$?
    case $status in
        99) say "STOPPED: the deadline"; exit 0 ;;
        98) say "STOPPED: the GPU stayed too hot"; exit 1 ;;
        97) say "STOPPED: free memory ran out"; exit 1 ;;
    esac
    return $status
}
evaluate() { # LABEL ARM TASKS
    local binary=$OUT/new
    [ "$2" = base ] && binary=$OUT/base
    rm -rf "$OUT/results/$1"
    guarded "$OUT/$1.log" "$binary" --config "$OUT/$2.toml" eval --tasks "$OUT/evals/$3" --out "$OUT/results" \
        --label "$1" --timeout-secs 2400
}

for step in "${steps[@]}"; do
    IFS=: read -r kind arm rep <<<"$step"
    label="$kind-$arm${rep:+-r$rep}"
    [ -f "$OUT/done-$label" ] && { say "skip $label (done)"; continue; }
    left=$(($(date -d "$end" +%s) - $(date +%s)))
    [ "$left" -lt 600 ] && { say "less than 10 minutes left: no new step"; break; }
    say "start $label"
    ok=1
    case $kind in
        judge) guarded "$OUT/$label.log" "$OUT/new" --config "$OUT/$arm.toml" judge-eval \
            --cases "$OUT/evals/judge/cases.json" --rounds 3 --out "$OUT/judge/$arm.json" || ok=0 ;;
        core) evaluate "$label" "$arm" tasks || ok=0 ;;
        other)
            evaluate "extra-$arm-r$rep" "$arm" tasks-extra || ok=0
            evaluate "existing-$arm-r$rep" "$arm" tasks-existing || ok=0
            ;;
    esac
    if [ "$ok" = 1 ]; then touch "$OUT/done-$label"; say "done $label"; else say "FAIL $label (see its log)"; fi
    python3 scripts/night-summary.py "$OUT" >"$OUT/SUMMARY.md" 2>>"$OUT/night.log"
done
say "ALL DONE"
