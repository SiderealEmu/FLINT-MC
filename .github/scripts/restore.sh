#!/usr/bin/env bash
# A restore into a running server: a backup, a change to the world, and back to the backup, all
# typed into the server's console while three bots walk about. The bots count a dropped
# connection as a failure. After it, the server is stopped from the same console.
#   .github/scripts/restore.sh <name of the server binary in target/release>
set -eo pipefail
mkdir -p restore && cd restore
export FLINT_VANILLA_DIR="$(ls -d ../cache/vanilla-* | head -1)"
cat > flint.toml <<END
online_mode = false
level_type = "flat"
generate_structures = false
[java]
bind = "127.0.0.1:25581"
[bedrock]
bind = "127.0.0.1:19141"
lan_visibility = false
END
: > flint.log
# Waits up to a minute for a line in the server's log. (The console goes on without it: what is
# missing is told at the end.)
until_told() {
  for _ in $(seq 1 300); do grep -q "$1" flint.log && return; sleep 0.2; done
  echo "Not told within a minute: $1" >&2
}
console() {
  until_told "Flint ready"
  until_told "joined the game"
  sleep 4
  echo "setblock 3 100 3 minecraft:gold_block"
  echo "backup now before"
  until_told "Backup 1:"
  echo "setblock 3 100 3 minecraft:diamond_block"
  echo "execute if block 3 100 3 minecraft:diamond_block run say changed"
  until_told "changed"
  echo "backup restore 1 confirm"
  until_told "stayed connected"
  sleep 2
  echo "execute if block 3 100 3 minecraft:gold_block run say as it was"
  until_told "as it was$"
  # (The bots are done by then.)
  sleep 30
  echo "stop"
}
console | ../target/release/$1 flint.toml >> flint.log 2>&1 &
SERVER=$!
until_told "Flint ready"
../tools/bench/target/release/flint-bench 127.0.0.1:25581 3 30 walk 50 > result.json || true
wait $SERVER || true
cat flint.log result.json
grep -q "3 player(s) stayed connected" flint.log
grep -q "The world is as it was in backup 1" flint.log
grep -q "as it was$" flint.log
grep -q '"joined":3,"failed":0' result.json
grep -q "Saved .* chunk(s)" flint.log
