#!/usr/bin/env bash
# Run a command under the safety limits of an unattended GPU session and stop it, with everything it started, when one
# is crossed. Every 10 s a line goes to LOG.
#
# Usage: scripts/guard.sh "YYYY-MM-DD HH:MM" LOG COMMAND...
#
# Exit status: the command's own, or 99 the deadline was reached, 98 the GPU stayed too hot, 97 free memory ran out.
# Limits (environment): HOT_MEMORY=106 and HOT_JUNCTION=109 (C, three samples in a row), MIN_FREE_GIB=8, INTERVAL=10,
# HWMON (the sensor directory of the GPU).
set -u
until=$(date -d "${1:?deadline}" +%s) || exit 2
log=${2:?log file}
shift 2
[ $# -gt 0 ] || exit 2
HWMON=${HWMON:-/sys/class/drm/card1/device/hwmon/hwmon0}
HOT_MEMORY=${HOT_MEMORY:-106} HOT_JUNCTION=${HOT_JUNCTION:-109} MIN_FREE_GIB=${MIN_FREE_GIB:-8} INTERVAL=${INTERVAL:-10}
read_c() { local v; v=$(cat "$HWMON/$1" 2>/dev/null) && echo $((v / 1000)); }
# without a temperature there is no guard: refuse rather than run blind
[ -n "$(read_c temp2_input)" ] && [ -n "$(read_c temp3_input)" ] || { echo "guard: no GPU temperature under $HWMON" >&2; exit 2; }
[ "$(date +%s)" -lt "$until" ] || { echo "guard: the deadline has passed" >&2; exit 99; }

# its own process group, so that all of it can be stopped at once
setsid "$@" &
child=$!
stop() {
    echo "$(date '+%F %T') guard stops the command: $2" | tee -a "$log" >&2
    kill -TERM -- "-$child" 2>/dev/null
    for _ in $(seq 20); do kill -0 -- "-$child" 2>/dev/null || break; sleep 0.5; done
    kill -KILL -- "-$child" 2>/dev/null
    wait "$child" 2>/dev/null
    exit "$1"
}
trap 'stop 130 "interrupted"' INT TERM
hot=0
last=0
while kill -0 "$child" 2>/dev/null; do
    now=$(date +%s)
    if [ $((now - last)) -ge "$INTERVAL" ]; then
        last=$now
        junction=$(read_c temp2_input) memory=$(read_c temp3_input)
        free=$(awk '/MemAvailable/ {print int($2 / 1048576)}' /proc/meminfo)
        echo "$(date +%T) junction=$junction memory=$memory free_gib=$free" >>"$log"
        if [ -z "$junction" ] || [ -z "$memory" ]; then stop 98 "the temperature can no longer be read"; fi
        if [ "$memory" -ge "$HOT_MEMORY" ] || [ "$junction" -ge "$HOT_JUNCTION" ]; then hot=$((hot + 1)); else hot=0; fi
        [ "$hot" -ge 3 ] && stop 98 "too hot: junction $junction C, memory $memory C"
        [ "$free" -lt "$MIN_FREE_GIB" ] && stop 97 "only $free GiB of memory free"
    fi
    [ "$now" -ge "$until" ] && stop 99 "the deadline"
    sleep 1
done
wait "$child"
