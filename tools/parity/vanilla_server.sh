#!/bin/bash
# (Re)start a vanilla server with a fresh flat world for parity runs.
# usage: tools/parity/vanilla_server.sh SERVER_JAR DIR [java]
# PARITY_EXPERIMENT=redstone_experiments (or another one) makes the world with that experiment.
set -e
jar=$(readlink -f "$1"); dir=$2; java=${3:-java}
mkdir -p "$dir"; cd "$dir"
if [ -f server.pid ] && kill -0 "$(cat server.pid)" 2>/dev/null; then
  kill "$(cat server.pid)"; while kill -0 "$(cat server.pid)" 2>/dev/null; do sleep 0.5; done
fi
rm -rf world
echo "eula=true" > eula.txt
cat > server.properties <<'P'
enable-rcon=true
rcon.port=25575
rcon.password=parity
level-type=minecraft\:flat
online-mode=false
pause-when-empty-seconds=0
server-port=25599
spawn-protection=0
generate-structures=false
view-distance=4
simulation-distance=4
level-name=world
P
[ -z "$PARITY_EXPERIMENT" ] || echo "initial-enabled-packs=vanilla,$PARITY_EXPERIMENT" >> server.properties
nohup "$java" -Xmx2G -jar "$jar" nogui > server.log 2>&1 &
echo $! > server.pid
until grep -q "RCON running" server.log; do sleep 1; done
echo "vanilla server ready (pid $(cat server.pid))"
