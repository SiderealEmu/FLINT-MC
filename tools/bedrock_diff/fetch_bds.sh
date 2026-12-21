#!/usr/bin/env bash
# Downloads Mojang's Bedrock Dedicated Server, the reference bedrock_diff compares Flint
# with, into a folder (default: ./bds). Nothing it downloads belongs in the repository:
# the folder is in .gitignore, and CI keeps it in the Actions cache only.
#
#   BDS_EULA=accept tools/bedrock_diff/fetch_bds.sh [folder]
#
# Downloading and running the server means accepting the Minecraft End User License
# Agreement (https://www.minecraft.net/eula) and Microsoft's privacy statement
# (https://go.microsoft.com/fwlink/?LinkId=521839), so the script asks for BDS_EULA=accept.
set -euo pipefail

# The server version must speak the Bedrock protocol Flint does (src/bedrock/mod.rs).
VERSION="${BDS_VERSION:-1.26.71.1}"
# SHA-256 of the bedrock_server program in that version (checked when VERSION is the default).
SERVER_SHA256="e8acca93e468e523677c2958c9c93c1aab8e26e85c38a7cced9aa1c85514c765"
DIR="${1:-bds}"

if [ -x "$DIR/bedrock_server" ] && [ "$(cat "$DIR/.bds-version" 2>/dev/null)" = "$VERSION" ]; then
    echo "Bedrock Dedicated Server $VERSION is already in $DIR"
    exit 0
fi
if [ "${BDS_EULA:-}" != "accept" ]; then
    echo "Set BDS_EULA=accept to accept the Minecraft EULA (https://www.minecraft.net/eula) and download the server." >&2
    exit 2
fi

URL="https://www.minecraft.net/bedrockdedicatedserver/bin-linux/bedrock-server-$VERSION.zip"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
echo "Downloading $URL"
# minecraft.net refuses clients that do not look like a browser.
curl --fail --location --silent --show-error --retry 3 --max-time 600 \
    -A "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36" \
    -H "Accept-Language: en-US,en;q=0.9" \
    -o "$TMP/bds.zip" "$URL"
mkdir -p "$TMP/bds"
unzip -q "$TMP/bds.zip" -d "$TMP/bds"
if [ -z "${BDS_VERSION:-}" ]; then
    echo "$SERVER_SHA256  $TMP/bds/bedrock_server" | sha256sum --check --quiet
fi
chmod +x "$TMP/bds/bedrock_server"
echo "$VERSION" > "$TMP/bds/.bds-version"
rm -rf "$DIR"
mkdir -p "$(dirname "$DIR")"
mv "$TMP/bds" "$DIR"
echo "Bedrock Dedicated Server $VERSION is in $DIR"
