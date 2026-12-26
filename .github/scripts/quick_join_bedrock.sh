#!/usr/bin/env bash
# Bedrock players are told the same whether the server waits until their game asks for the land
# or not.
#   .github/scripts/quick_join_bedrock.sh <server binary> [address of this machine]
# (WebRTC leaves loopback addresses out, so the bot needs another one.)
set -eo pipefail
bin=$(realpath "$1")
ip=${2:-$(hostname -I | awk '{print $1}')}
root=$PWD
(cd tools/nethernet_bot && go build -o nethernet_bot .)
pids=()
trap 'kill "${pids[@]}" 2>/dev/null || true; wait || true' EXIT
# Whether a server has all of Mojang's files that the look it gives Bedrock players is made of. (GitHub answers "503" now and then:
# the server asks again a minute later, and until then its pack is another one.)
has_look() {
  grep -q "get Java's look: a resource pack" "$1" && [ "$(grep "do not get Java's .* yet" "$1" | grep -vc "Java's look yet")" -le "$(grep -c "It has Java's .* now" "$1")" ]
}
# Both take these files from the same folder.
mkdir -p "$root/cache"
for way in true false; do
  dir=$root/quick_join_bedrock/$way
  mkdir -p "$dir"
  port=$([ $way = true ] && echo 19160 || echo 19162)
  printf 'online_mode = false\nlevel_type = "flat"\nseed = "5"\n[java]\nenabled = false\n[bedrock]\nbind = "0.0.0.0:%s"\nlan_visibility = false\nquick_join = %s\n' $port $way > "$dir/flint.toml"
  ln -sfn "$root/cache" "$dir/cache"
  mkfifo "$dir/console"
  (cd "$dir" && exec "$bin" flint.toml < console > flint.log 2>&1) &
  pids+=($!)
  exec {console}> "$dir/console"
  printf 'gamerule respawn_radius 0\ngamerule spawn_mobs false\ngamerule random_tick_speed 0\nkill @e\n' >&"$console"
  for i in $(seq 1 600); do grep -q "NetherNet signaling on" "$dir/flint.log" 2>/dev/null || ! kill -0 $! 2>/dev/null && break; sleep 0.2; done
  for i in $(seq 1 150); do has_look "$dir/flint.log" && break; sleep 1; done
done
# Both give the same resource pack, unless a file of Mojang's could not be fetched at first: then the
# server asks for it again after a minute, and is worth waiting for.
whole() {
  local missing found
  missing=$(grep "do not get Java's" "$1" | grep -vc "Java's look yet" || true)
  found=$(grep -c "It has Java's" "$1" || true)
  grep -q "get Java's look: a resource pack" "$1" && [ "$found" -ge "$missing" ]
}
for way in true false; do
  for i in $(seq 1 500); do whole "quick_join_bedrock/$way/flint.log" && break; sleep 0.2; done
done
tools/nethernet_bot/nethernet_bot same "http://$ip:19160" "http://$ip:19162" || { cat quick_join_bedrock/*/flint.log; exit 1; }
