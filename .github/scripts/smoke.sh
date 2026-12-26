#!/usr/bin/env bash
# The server starts with a plugin and a script, and three bots join and receive chunks.
#   .github/scripts/smoke.sh <name of the server binary in target/release>
set -eo pipefail
mkdir -p smoke/plugins && cp plugin-sdk/target/wasm32-wasip2/release/hello.wasm smoke/plugins/
cp -r plugin-sdk/js/examples/visits plugin-sdk/js/examples/visits.js smoke/plugins/
cd smoke
# Test bots are not Mojang accounts, so the smoke test runs in offline mode.
printf 'online_mode = false\n' > flint.toml
../target/release/$1 flint.toml > flint.log 2>&1 &
# (A first start reads files from Mojang, which takes 7 seconds and more on the Macs.)
for i in $(seq 1 600); do grep -q "Flint ready" flint.log || ! kill -0 $! 2>/dev/null && break; sleep 0.2; done
cat flint.log
# New worlds generate vanilla terrain around spawn before players get their
# position; a CI runner with one generator thread can need several seconds.
../tools/bench/target/release/flint-bench 127.0.0.1:25565 3 20 walk 50 | tee result.json
grep -q '"joined":3' result.json
grep -q "Enabled plugin hello" flint.log
grep -q "Enabled plugin visits" flint.log
