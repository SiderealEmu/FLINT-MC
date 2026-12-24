#!/bin/bash
# Takes one version that fetch.py fetched apart: prepare.sh DIR VERSION
#   reports/, gen/out/   what its data generator reports
#   named.jar, lib/      the server with its names, and the libraries it needs
#   src/                 its classes about packets, items and mobs as source, to compare versions
#   entities.txt         the values of each mob (Dump.java)
# Needs Java 25 and, in $TOOLS, tiny-remapper (tr.jar, maven.fabricmc.net) and Vineflower
# (vf.jar, repo1.maven.org).
set -e
here=$(cd "$(dirname "$0")" && pwd); dir=$1; v=$2; cd "$dir/$v"
unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS
mkdir -p un gen lib; unzip -qo server.jar -d un
find un/META-INF/libraries -name '*.jar' -exec cp -u {} lib/ \;
server=$(find un/META-INF/versions -name '*.jar' | head -1)
(cd gen; java -DbundlerMainClass=net.minecraft.data.Main -jar ../server.jar --reports --server --output out > gen.log 2>&1)
ln -sfn gen/out/reports reports
if [ -f map.txt ]; then
  python3 -I "$here/tiny.py" map.txt m.tiny
  java -jar "$TOOLS/tr.jar" "$server" named.jar m.tiny official named --rebuildsourcefilenames --fixpackageaccess lib/*.jar > tr.log 2>&1
else
  cp "$server" named.jar
fi
only=; for p in network core nbt world/item world/entity world/level/chunk world/level/block/entity world/inventory server/network server/level world/effect advancements stats resources sounds; do only="$only --only=net/minecraft/$p"; done
java -Xmx3g -jar "$TOOLS/vf.jar" -e=lib $only named.jar src > vf.log 2>&1
[ -f gen/out/reports/packets.json ] || python3 -I "$here/packets.py" "$dir" "$v"
libs=named.jar:$(ls lib/*.jar | tr '\n' ':'); mkdir -p dump
javac -nowarn -d dump -cp "$libs" "$here/Dump.java"
java -cp "dump:$libs" Dump named.jar entities.txt > /dev/null
echo "$v done"
