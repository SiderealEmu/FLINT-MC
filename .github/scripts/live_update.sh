#!/usr/bin/env bash
# A live update for real: the server watches for a new binary, finds one, and hands the
# listening sockets and the three connected bots to a new process. The bots count a dropped
# connection as a failure. While that update runs another binary takes its place (on Linux), which
# the new process has to notice and to update to as well. The same one written again is no update
# (not on Windows, where a program that runs cannot be written).
#   .github/scripts/live_update.sh <name of the server binary in target/release>
set -eo pipefail
mkdir -p update/next && cd update
export FLINT_VANILLA_DIR="$(ls -d ../cache/vanilla-* | head -1)"
cat > flint.toml <<END
online_mode = false
level_type = "flat"
generate_structures = false
[java]
bind = "127.0.0.1:25580"
[bedrock]
bind = "127.0.0.1:19140"
lan_visibility = false
[upgrade]
watch = true
binary = "next/$1"
END
../target/release/$1 flint.toml > flint.log 2>&1 &
# (A first start reads files from Mojang, which takes 7 seconds and more on the Macs.)
for i in $(seq 1 600); do grep -q "Flint ready" flint.log || ! kill -0 $! 2>/dev/null && break; sleep 0.2; done
../tools/bench/target/release/flint-bench 127.0.0.1:25580 3 40 walk 50 > result.json &
BOTS=$!
sleep 6
# The new version appears under its final name in one step, as an installer would do it.
cp ../target/release/$1 next/incoming && mv next/incoming next/$1
updates=1
if [[ $1 != *.exe ]]; then
  for i in $(seq 1 150); do grep -q "Updating to\|Update failed" flint.log && break; sleep 0.1; done
  if [[ $OSTYPE == linux* ]]; then
    updates=2
    cp next/$1 next/incoming && echo >> next/incoming && mv next/incoming next/$1
  else
    touch next/$1
  fi
fi
for i in $(seq 1 150); do [ "$(grep -c "stayed connected" flint.log)" -ge $updates ] || grep -q "Update failed" flint.log && break; sleep 0.2; done
if [[ $1 != *.exe ]]; then
  if [[ $OSTYPE == linux* ]]; then touch next/$1; fi
  for i in $(seq 1 100); do grep -q "is what runs here already" flint.log && break; sleep 0.2; done
fi
wait $BOTS || true
cat flint.log result.json
[ "$(grep -c "3 player(s) stayed connected" flint.log)" = $updates ]
[ "$(grep -c "Flint took over" flint.log)" = $updates ]
[[ $1 == *.exe ]] || grep -q "is what runs here already" flint.log
grep -q '"joined":3,"failed":0' result.json
