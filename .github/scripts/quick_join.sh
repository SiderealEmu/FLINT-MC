#!/usr/bin/env bash
# Java players are told the same whether the server waits for each of their answers or not.
#   .github/scripts/quick_join.sh <name of the server binary in target/release>
set -eo pipefail
bin=$PWD/target/release/$1
pids=()
trap 'kill "${pids[@]}" 2>/dev/null || true' EXIT
for way in true false; do
  mkdir -p quick_join/$way
  port=$([ $way = true ] && echo 25585 || echo 25586)
  printf 'online_mode = false\nlevel_type = "flat"\nseed = "5"\n[java]\nbind = "127.0.0.1:%s"\nquick_join = %s\n[bedrock]\nenabled = false\n' $port $way > quick_join/$way/flint.toml
  # (The files from Mojang that the smoke test read are there.)
  [ -d cache ] && ln -sfn "$PWD/cache" quick_join/$way/cache
  (cd quick_join/$way && exec "$bin" flint.toml > flint.log 2>&1) &
  pids+=($!)
  for i in $(seq 1 600); do grep -q "Flint ready" quick_join/$way/flint.log 2>/dev/null || ! kill -0 $! 2>/dev/null && break; sleep 0.2; done
done
python3 tools/quick_join_bot.py 25585 25586 || { cat quick_join/*/flint.log; exit 1; }
