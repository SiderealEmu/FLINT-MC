#!/bin/bash
# Starts a client and waits until it is in, 70 s at most: join.sh VERSION NAME DISPLAY
J=${J:-/tmp/java_clients/server}; C=${CLIENTS:-/tmp/java_clients}
V=$1; N=$2; D=$3
pgrep -f "Xvfb :$D " >/dev/null || (Xvfb :$D -screen 0 1024x600x24 +extension GLX +render -noreset >/dev/null 2>&1 &)
sleep 1; n0=$(grep -c "$N joined" $J/log.txt)
bash "$(dirname "$0")/client.sh" $V $N ${PORT:-25712} $D > $C/$V/log.txt 2>&1 & echo $! > $C/$V/pid
for i in $(seq 35); do sleep 2; DISPLAY=:$D xdotool mousemove 357 376 click 1 2>/dev/null; [ $(grep -c "$N joined" $J/log.txt) -gt $n0 ] && break; done
grep "$N" $J/log.txt | tail -3
