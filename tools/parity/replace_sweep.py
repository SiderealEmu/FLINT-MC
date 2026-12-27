#!/usr/bin/env python3
"""What is left of a block that keeps something when another block comes in its place: vanilla and Flint side by side over RCON.

  replace_sweep.py VANILLA_RCON FLINT_RCON [WAY...]
  replace_sweep.py pack OUT.zip        the data pack with its templates, which both servers need

Every block of data_sweep.py with data of its own is set, its chunk goes to the disk and comes back (KEEP=1: does not), then
it is replaced in every way commands know. Told are the items, orbs and creatures that came out, and what the new block says.
"""
import gzip
import json
import os
import re
import struct
import sys
import time
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import data_sweep as ds

KINDS = {k: v for k, v in ds.BLOCKS.items() if k.rstrip('#') not in ('moving_piston', 'end_portal', 'end_gateway')}
X = 64  # (The row of blocks begins there, four apart.)
WAYS = {
    'template stone': 'place template same:stone {p}', 'template air': 'place template same:air {p}', 'template strict': 'place template same:stone {p} none none 1 0 strict',
    'template same': 'place template same:{k} {p}', 'template same with data': 'place template same:{k}_data {p}', 'template chest': 'place template same:chest_data {p}',
    'setblock': 'setblock {p} stone', 'setblock air': 'setblock {p} air', 'setblock destroy': 'setblock {p} stone destroy', 'setblock strict': 'setblock {p} stone strict',
    'fill': 'fill {p} {p} stone', 'fill destroy': 'fill {p} {p} air destroy', 'fill strict': 'fill {p} {p} stone strict', 'clone': 'clone 60 -60 4 60 -60 4 {p}', 'clone strict': 'clone 60 -60 4 60 -60 4 {p} strict',
    'same again': 'setblock {p} {k}', 'same destroy': 'setblock {p} {k} destroy', 'chest': 'setblock {p} chest{{Items:[{{Slot:0b,id:bone,count:1}}]}}',
}


def nbt(v):
    """A tag's kind and its bytes (whole numbers are ints)."""
    s = lambda t: struct.pack('>H', len(t.encode())) + t.encode()
    if isinstance(v, dict): return 10, b''.join(bytes([nbt(x)[0]]) + s(k) + nbt(x)[1] for k, x in v.items()) + b'\0'
    if isinstance(v, list): return 9, bytes([nbt(v[0])[0] if v else 0]) + struct.pack('>i', len(v)) + b''.join(nbt(x)[1] for x in v)
    return (3, struct.pack('>i', v)) if isinstance(v, int) else (8, s(v))


def pack(out):
    with zipfile.ZipFile(out, 'w') as z:
        z.writestr('pack.mcmeta', json.dumps({'pack': {'description': 'templates of one block', 'min_format': [100, 0], 'max_format': [200, 0]}}))
        kinds = ['stone', 'air', *sorted({k.rstrip('#') for k in KINDS})]
        for k in kinds:
            for data in (False, True):
                block = {'pos': [0, 0, 0], 'state': 0, **({'nbt': {'marked': 1}} if data else {})}
                t = {'size': [1, 1, 1], 'entities': [], 'palette': [{'Name': f'minecraft:{k}'}], 'blocks': [block], 'DataVersion': 4900}
                z.writestr(f'data/same/structure/{k}{"_data" * data}.nbt', gzip.compress(b'\x0a\0\0' + nbt(t)[1]))


def main():
    if sys.argv[1] == 'pack':
        return pack(sys.argv[2])
    s = ds.Sweep([int(x) for x in sys.argv[1:3]], 1)
    looks = different = 0
    for c in ('gamerule block_drops true', 'gamerule entity_drops true', 'gamerule mob_drops true', 'gamerule random_tick_speed 0', 'gamerule spawn_mobs false', 'tick freeze', 'forceload add 48 -8 270 8', 'gamerule max_command_forks 65536'):
        s.ask(c)
    time.sleep(1)

    def in_order(v):
        return ', '.join(f'{k}: {x}' for k, x in sorted(v.items()))

    def came():
        """What came out, in any order. (How much experience, or whether any, is drawn at random.)"""
        out = []
        for a in s.ask('execute as @e[type=!player] run data get entity @s'):
            all_ = []
            for one in re.split(r'(?<=\})\n?(?=[^\n{}\[\],]+ has the following entity data: \{)', a):
                if 'has the following' not in one: continue
                v = ds.split(re.sub('\u00a7.', '', one))
                for k in ('UUID', 'Motion', 'Rotation', 'Pos', 'Brain', 'attributes', 'Age', 'OnGround'): v.pop(k, 0)
                orb = one.startswith('Experience Orb')
                all_.append('experience' if orb else one[:one.index(' has the')] + ' ' + in_order(v))
            out.append(' | '.join(sorted(set(all_) if 'experience' in all_ else all_)))
        return out

    for way in sys.argv[3:] or WAYS:
        s.ask('kill @e[type=!player]')
        s.ask('fill 60 -60 0 270 -58 7 air')
        s.ask('kill @e[type=!player]')
        s.ask('setblock 60 -60 4 stone')
        for i, (k, rich) in enumerate(KINDS.items()):
            s.ask(f'setblock {X + i * 4} -60 4 {k.rstrip("#")}{{{rich}}}')
        if not os.environ.get('KEEP'):
            s.ask('forceload remove all')
            time.sleep(1.5)
            for _ in range(100):
                if not any('passed' in a for a in s.ask(f'execute if loaded {X + 100} -60 4')): break
                time.sleep(0.1)
            else: print('it stays loaded')
            s.ask('forceload add 48 -8 270 8')
            for _ in range(100):
                if all('passed' in a for x in (X, X + 100, 268) for a in s.ask(f'execute if loaded {x} -60 4')): break
                time.sleep(0.1)
            else: print('it does not come back')
        s.ask('kill @e[type=!player]')
        for i, k in enumerate(KINDS):
            p = f'{X + i * 4} -60 4'
            a = s.plain(WAYS[way].format(p=p, k=k.rstrip('#')))
            left, now = came(), [in_order(ds.split(a)) if '{' in a else a for a in s.plain(f'data get block {p}')]
            s.ask('kill @e[type=!player]')
            looks += 1
            for what, (v, f) in (('answer', a), ('came out', left), ('is there', now)):
                if v != f:
                    different += 1
                    print(f'# {way}: {k}, {what}\n     V {v[:300]}\n     F {f[:300]}', flush=True)
    print(looks, 'looks,', different, 'different')


if __name__ == '__main__':
    main()
