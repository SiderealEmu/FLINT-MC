#!/bin/bash
# A server for the clients: server.sh FLINT. In $J (/tmp/java_clients/server), on port 25712;
# an op named as the client is needed for /xp (ops.json);
# its console is the pipe `in`, what it says is in log.txt, its process id in `pid`.
J=${J:-/tmp/java_clients/server}; mkdir -p "$J"; cp "$1" "$J/flint"; cd "$J" || exit 1
[ -f pid ] && kill "$(cat pid)" "$(cat hold)" 2>/dev/null && sleep 1
[ -f flint.toml ] || cat > flint.toml <<O
gamemode = "creative"
online_mode = false
view_distance = 8
seed = "1234"
spawn_protection = 0
allow_flight = true
[java]
bind = "127.0.0.1:25712"
lan_visibility = false
[bedrock]
enabled = false
O
rm -f in; mkfifo in; (tail -f /dev/null > in & echo $! > hold)
./flint flint.toml < in > log.txt 2>&1 & echo $! > pid
sleep 2; tail -3 log.txt
