#!/usr/bin/env bash
# One line every 10 s: time, GPU junction and memory temperature, GPU watts, CPU Tctl. Usage: gputemps.sh | tee ~/gpu-temps-<label>.log
while true; do
  gpu=$(rocm-smi --showtemp --showpower 2>/dev/null | grep 'GPU\[0\]' | grep -E 'junction|memory\)|Graphics Package Power' \
        | sed -E 's/.*\(Sensor ([a-z]+)\).*: ([0-9.]+)/\1=\2/; s/.*Power \(W\): ([0-9.]+)/watts=\1/' | tr '\n' ' ')
  cpu=$(sensors 2>/dev/null | awk '/Tctl/ {print $2}')
  echo "$(date +%T) $gpu cpu=$cpu"
  sleep 10
done
