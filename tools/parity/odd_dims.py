#!/usr/bin/env python3
"""Two flat dimensions that follow the rules of the Nether and of the End, at the heights of a flat
Overworld, so that the random tests can run there: `DIM=fuzz:nether python3 tools/parity/use_fuzz.py ...`.

  python3 tools/parity/odd_dims.py DATA_PACK_FOLDER WORLD...

DATA_PACK_FOLDER is `data/minecraft` out of the server's own jar. Writes a data pack into each world; start the
servers again afterwards.
"""
import json
import os
import sys


def main():
    data, *worlds = sys.argv[1:]
    for w in worlds:
        base = f'{w}/datapacks/odd_dims'
        for d in ('dimension_type', 'dimension'): os.makedirs(f'{base}/data/fuzz/{d}', exist_ok=True)
        with open(f'{base}/pack.mcmeta', 'w') as f: json.dump({'pack': {'description': '', 'min_format': 48, 'max_format': 1000, 'supported_formats': [48, 1000]}}, f)
        for name, of, biome in (('nether', 'the_nether', 'nether_wastes'), ('end', 'the_end', 'the_end')):
            with open(f'{data}/dimension_type/{of}.json') as f: kind = json.load(f)
            kind.update(min_y=-64, height=384, logical_height=384, has_ender_dragon_fight=False)
            layers = [{'block': f'minecraft:{b}', 'height': h} for b, h in (('bedrock', 1), ('dirt', 2), ('grass_block', 1))]
            flat = {'biome': f'minecraft:{biome}', 'features': False, 'lakes': False, 'layers': layers, 'structure_overrides': []}
            with open(f'{base}/data/fuzz/dimension_type/{name}.json', 'w') as f: json.dump(kind, f)
            with open(f'{base}/data/fuzz/dimension/{name}.json', 'w') as f: json.dump({'type': f'fuzz:{name}', 'generator': {'type': 'minecraft:flat', 'settings': flat}}, f)


if __name__ == '__main__':
    main()
