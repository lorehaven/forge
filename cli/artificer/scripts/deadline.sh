#!/usr/bin/env bash
# At the given time, stop every eval run this project started and the model servers.
# Usage: scripts/deadline.sh "2026-11-28 06:50" >>run/deadline.log 2>&1 &
set -u
cd "$(dirname "$0")/.."
end=$(date -d "$1" +%s) || exit 1
while [ "$(date +%s)" -lt "$end" ]; do sleep 30; done
echo "$(date '+%F %T') deadline reached"
for pid in $(pgrep -f 'systemd-inhibit.*artificer-eval'); do kill -- "-$(ps -o pgid= -p "$pid" | tr -d ' ')" 2>/dev/null; done
pkill -f 'artificer.* eval --tasks' 2>/dev/null
sleep 60
target/release/artificer --config artificer-duo.toml models down
pgrep -a llama-server || echo "no llama-server left"
