#!/usr/bin/env bash
# The server starts with all of the published plugins (github.com/SiderealEmu/FLINT-MC-PLUGINS)
# in one folder, as many people run it: every one of them is let in, nothing is refused, and
# three bots join. The plugins of one release are used, so that a later one of theirs cannot stop
# a run here: name a newer release below now and then.
#   .github/scripts/published_plugins.sh <name of the server binary in target/release>
set -eo pipefail
RELEASE=v0.1.0-beta.3
FROM="https://github.com/SiderealEmu/FLINT-MC-PLUGINS/releases/download/$RELEASE"

mkdir -p published/plugins
cd published
curl -fsSL --retry 5 --retry-all-errors -o plugins.json "$FROM/plugins.json"
jq -r --arg from "$FROM" '.[] | "url = \"\($from)/\(.file)\"\noutput = \"plugins/\(.file)\""' plugins.json |
  curl -fsSL --retry 5 --retry-all-errors --parallel --config -
jq -r '.[] | "\(.sha256)  plugins/\(.file)"' plugins.json | sha256sum --check --quiet
echo "$(jq length plugins.json) plugins of $RELEASE"

if ls -d ../cache/vanilla-* > /dev/null 2>&1; then export FLINT_VANILLA_DIR="$(ls -d ../cache/vanilla-* | head -1)"; fi
# (Ports of its own: the servers of the other checks may still run.)
cat > flint.toml <<END
online_mode = false
[java]
bind = "127.0.0.1:25585"
[bedrock]
bind = "127.0.0.1:19145"
lan_visibility = false
END
../target/release/$1 flint.toml > flint.log 2>&1 &
SERVER=$!
trap 'kill $SERVER 2> /dev/null || true' EXIT
# (All of them are compiled for this machine first.)
for i in $(seq 1 600); do
  if grep -q "Flint ready" flint.log || ! kill -0 $SERVER 2> /dev/null; then break; fi
  sleep 0.5
done
if ! grep -q "Flint ready" flint.log; then
  tail -n 60 flint.log
  echo "::error::Flint does not start with the published plugins"
  exit 1
fi
cut -c1-400 flint.log
../tools/bench/target/release/flint-bench 127.0.0.1:25585 3 20 walk 50 | tee result.json
grep -q '"joined":3' result.json
if [ "$(grep -c "Enabled plugin " flint.log)" != "$(jq length plugins.json)" ] || grep -q " ERROR\] " flint.log; then
  grep " ERROR\] " flint.log | head -n 40 | cut -c1-400 || true
  echo "::error::A published plugin does not run as it should (see the log above)"
  exit 1
fi
