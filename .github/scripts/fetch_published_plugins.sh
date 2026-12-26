#!/usr/bin/env bash
# Puts the published plugins (github.com/SiderealEmu/FLINT-MC-PLUGINS) into a folder, and their list
# into plugins.json beside it. Those of one release, so that a later one of theirs cannot stop a run
# here: name a newer release below now and then.
#   .github/scripts/fetch_published_plugins.sh <folder>
set -eo pipefail
RELEASE=v0.1.0-beta.3
FROM="https://github.com/SiderealEmu/FLINT-MC-PLUGINS/releases/download/$RELEASE"

mkdir -p "$1"
cd "$1"
curl -fsSL --retry 5 --retry-all-errors -o ../plugins.json "$FROM/plugins.json"
jq -r --arg from "$FROM" '.[] | "url = \"\($from)/\(.file)\"\noutput = \"\(.file)\""' ../plugins.json |
  curl -fsSL --retry 5 --retry-all-errors --parallel --config -
jq -r '.[] | "\(.sha256)  \(.file)"' ../plugins.json | sha256sum --check --quiet
echo "$(jq length ../plugins.json) plugins of $RELEASE"
