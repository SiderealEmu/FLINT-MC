#!/usr/bin/env python3
# Writes src/assets/hull_cubes.txt: which of the game's blocks are plain cubes with one picture on the sides and
# one on the ends, so that several of them side by side can be drawn as one (src/bedrock/hull.rs).
#
#   <block> <picture of Java's of its sides> [<that of its ends, if it is another>]
#
# (Both without block/. Where Bedrock has them: src/plugin/same_pictures.txt.) Blocks whose pictures move are
# left out, as only those of blocks do on Bedrock.
#
#   python3 tools/gen_hull_cubes.py <Minecraft's client.jar>
import json, os, sys, zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
jar = zipfile.ZipFile(sys.argv[1])
have = set(jar.namelist())
bare = lambda name: name.split(':')[-1]
STATES = 'assets/minecraft/blockstates/'
KINDS = {'block/cube_all': ('all', 'all'), 'block/cube_column': ('side', 'end')}


def model(name):
    return json.loads(jar.read(f'assets/minecraft/models/{bare(name)}.json'))


def pictures(states):
    """Those of a block's sides and ends, if it is such a cube standing up."""
    for when, one in states.get('variants', {}).items():
        if when not in ('', 'axis=y'):
            continue
        m = model((one[0] if isinstance(one, list) else one)['model'])
        keys = KINDS.get(bare(m.get('parent', '')))
        if keys:
            got = [m['textures'][k] for k in keys]
            return [bare(t['sprite'] if isinstance(t, dict) else t).removeprefix('block/') for t in got]
    return None


out = []
for file in sorted(n for n in have if n.startswith(STATES) and n.endswith('.json')):
    found = pictures(json.loads(jar.read(file)))
    if found and not any(f'assets/minecraft/textures/block/{p}.png.mcmeta' in have for p in found):
        side, end = found
        out.append(' '.join([file.removeprefix(STATES).removesuffix('.json'), side] + ([end] if end != side else [])))
open(f'{ROOT}/src/assets/hull_cubes.txt', 'w').write('\n'.join(out) + '\n')
print(len(out), 'blocks')
