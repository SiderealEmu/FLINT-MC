# Packs the Java -> Bedrock sound name table for /playsound and plugin sounds
# (src/assets/bedrock_sounds.z, read by src/bedrock/sounds.rs).
#
# Bedrock's PlaySound packet takes Bedrock's own sound names ("mob.endermen.portal" for
# Java's "minecraft:entity.enderman.teleport"). The names come from GeyserMC's mappings
# (MIT): sounds.json maps each Java sound id to the Bedrock name, a few with a pitch and
# volume of their own.
#
#   GEYSER_MAPPINGS=<a GeyserMC/mappings checkout> python3 tools/gen_sounds.py
#
# Each line of the table: java id (no namespace), bedrock name, pitch, volume, separated by
# tabs; ids with the same name in both editions are left out.
import json, os, zlib

GEYSER = os.environ.get('GEYSER_MAPPINGS', '/tmp/ref/geyser-mappings')
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

sounds = json.load(open(f'{GEYSER}/sounds.json'))
lines = []
for java, to in sorted(sounds.items()):
    java = java.removeprefix('minecraft:')
    if isinstance(to, str):
        name, pitch, volume = to, 1, 1
    else:
        name, pitch, volume = to['play_sound'], to.get('pitch', 1), to.get('volume', 1)
    if name and (name != java or pitch != 1 or volume != 1):
        lines.append(f'{java}\t{name}\t{pitch:g}\t{volume:g}')
text = '\n'.join(lines) + '\n'
out = f'{ROOT}/src/assets/bedrock_sounds.z'
open(out, 'wb').write(zlib.compress(text.encode(), 9))
print(f'{len(lines)} of {len(sounds)} sounds differ; {len(text)} bytes, {os.path.getsize(out)} packed')
