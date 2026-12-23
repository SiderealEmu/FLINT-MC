#!/usr/bin/env python3
"""New land beside the land of an older version: is it blended as vanilla does it?

  seam.py WORK_DIR OLD_WORLD VANILLA_DIR FLINT_BINARY REPORTS

OLD_WORLD is a world folder an older server saved (`old_worlds.py` leaves one in WORK/VERSION/first/world); the rest is as
for world_swap.py. Vanilla and Flint each open a copy, make the chunks of a square around its edge (AT=x,z its lowest chunk,
SIDE=20 chunks) and save. Compared are the blocks and biomes of all chunks both made, by their distance from old land.
KEEP=1 uses vanilla's answer again, KEEP=2 Flint's too. TWICE=1 (with KEEP=1) lets
vanilla take Flint's place: what differs then is the order in which chunks happened to be decorated. Where the ground
itself differs (its blocks, water, air) something is wrong with the blending. SHOW=n shows the first n chunks that differ.
"""
import collections
import json
import os
import shutil
import sys
import threading
import time

import numpy as np

import world_swap as ws

AT = tuple(map(int, os.environ.get('AT', '-8,-8').split(',')))
SIDE = int(os.environ.get('SIDE', 20))
BASE = int(os.environ.get('BASE', 28460))
ws.PORTS.update({'vanilla': (BASE, BASE + 1), 'flint': (BASE + 2, BASE + 3)})
NAMES, USUAL = {}, {}
GROUND = {f'minecraft:{n}' for n in ('air cave_air water lava bedrock stone deepslate dirt grass_block podzol mycelium mud sand red_sand sandstone red_sandstone '
                                     'gravel snow_block ice packed_ice calcite terracotta orange_terracotta white_terracotta').split()}
STRUCTURES = ('ancient_city buried_treasure desert_pyramid igloo jungle_pyramid mansion mineshaft monument ocean_ruin_cold ocean_ruin_warm '
              'pillager_outpost ruined_portal shipwreck stronghold swamp_hut trail_ruins trial_chambers village_plains').split()
BARE = ('nothing', 'empty', 'structure_starts', 'structure_references', 'biomes', 'noise', 'surface')


def named(e):
    """(Today's chunks leave out properties that have their usual value.)"""
    if isinstance(e, str): return e
    if '' in e: return e['']
    name = e.get('id') or e['Name']
    usual = USUAL.get(name, {})
    return name + ''.join(f' {k}={v}' for k, v in sorted((e.get('properties') or e.get('Properties', {})).items()) if usual.get(k) != v)


def cells(c, least, count=4096):
    names = [named(e) for e in c['palette']]
    ids = np.array([NAMES.setdefault(n, len(NAMES)) for n in names])
    if len(ids) == 1: return np.full(count, ids[0])
    bits = max(least, (len(ids) - 1).bit_length())
    data = np.array(c['data'][1], dtype=np.int64).astype(np.uint64)
    per = 64 // bits
    shifts = np.arange(per, dtype=np.uint64) * np.uint64(bits)
    return ids[((data[:, None] >> shifts) & np.uint64((1 << bits) - 1)).ravel()[:count].astype(np.int64)]


def region(folder):
    """{(x, z): (how far it was made, blocks, biomes, all of it)}"""
    out = {}
    where = f'{folder}/world/dimensions/minecraft/overworld/region'
    if not os.path.isdir(where): where = f'{folder}/world/region'
    keep, ws.cells = ws.cells, lambda c, count, least: [c]
    for f in sorted(os.listdir(where)):
        rx, rz = map(int, f.split('.')[1:3])
        for i, read in ws.chunks(f'{where}/{f}').items():
            x, z = rx * 32 + i % 32, rz * 32 + i // 32
            if not (AT[0] <= x < AT[0] + SIDE and AT[1] <= z < AT[1] + SIDE): continue
            c = read()
            blocks, biomes = {}, {}
            for s in c.get('sections', []):
                y = int(s['Y'][:-1])
                if 'block_states' in s: blocks[y] = cells(s['block_states'][1][0], 4)
                if 'biomes' in s and c['DataVersion'] == '5141': biomes[y] = cells(s['biomes'][1][0], 1, 64)
            out[x, z] = (c.get('status', c.get('Status', '?')).removeprefix('minecraft:'), blocks, biomes, c)
    ws.cells = keep
    return out


def brief(a, b):
    x, y = a.split(' ')[0], b.split(' ')[0]
    return (x, y) if x != y else (a, b)


def main():
    work, old, vanilla, flint, reports = sys.argv[1:]
    for name, b in json.load(open(f'{reports}/blocks.json')).items():
        USUAL[name] = next((s.get('properties', {}) for s in b['states'] if s.get('default')), {})
    done = {}

    def visit(kind, name, where):
        shutil.rmtree(f'{work}/{name}', ignore_errors=True)
        os.makedirs(f'{work}/{name}')
        shutil.copytree(old, f'{work}/{name}/world', ignore=shutil.ignore_patterns('session.lock'))
        s = ws.Server(kind, f'{work}/{name}', where, 'normal')
        s.cmd('tick freeze')
        s.cmd('gamerule random_tick_speed 0')
        began = time.time()
        for x in range(0, SIDE, 16):
            for z in range(0, SIDE, 16):
                a, b = (AT[0] + x) * 16, (AT[1] + z) * 16
                c, d = min(AT[0] + x + 16, AT[0] + SIDE) * 16 - 1, min(AT[1] + z + 16, AT[1] + SIDE) * 16 - 1
                s.cmd(f'forceload add {a} {b} {c} {d}')
        for x in range(AT[0], AT[0] + SIDE):
            for z in range(AT[1], AT[1] + SIDE):
                while 'passed' not in s.cmd(f'execute if loaded {x * 16} 0 {z * 16}'):
                    time.sleep(0.1)
                    if time.time() - began > 300: sys.exit(f'{kind}: chunk {x} {z} never comes')
        done[name] = time.time() - began
        # (What is found where, old land being without what came later.)
        x, z = ((AT[i] + SIDE // 2) * 16 for i in (0, 1))
        places = [(x, z), (0, 0), (5000, 5000), (-600, 300)]
        found = {(n, p): s.cmd(f'execute positioned {p[0]} 0 {p[1]} run locate structure minecraft:{n}').split(' (')[0] for n in STRUCTURES for p in places}
        json.dump([[*k, v] for k, v in found.items()], open(f'{work}/{name}.json', 'w'))
        s.cmd('save-all flush')
        s.stop()

    flints = threading.Thread(target=visit, args=('vanilla', 'flint', vanilla) if os.environ.get('TWICE') else ('flint', 'flint', flint))
    keep = os.environ.get('KEEP')
    if keep != '2': flints.start()
    if not keep: visit('vanilla', 'own', vanilla)
    if keep != '2': flints.join()
    before = region(os.path.dirname(old))
    own, ours = region(f'{work}/own'), region(f'{work}/flint')
    print(f'{SIDE * SIDE} chunks; before: {dict(collections.Counter(c[0] for c in before.values()))}; made in', {k: f'{v:.0f} s' for k, v in done.items()})
    # (What nothing changed in is not saved again by either: it stays as the old server wrote it.)
    aged = lambda c: 'blending_data' in c[3] or (int(c[3]['DataVersion']) < 5122 and c[0] not in BARE)
    old_ones = [p for p, c in own.items() if aged(c)]
    if other := set(old_ones) ^ {p for p, c in ours.items() if aged(c)}: print('not the same chunks are of old land:', sorted(other)[:10])
    by = collections.defaultdict(lambda: [0, 0, 0, 0, 0, 0])
    kinds, lands, show = collections.Counter(), collections.Counter(), int(os.environ.get('SHOW', 0))
    name = {}
    for p in sorted(own):
        if p not in ours or own[p][0] != 'full' or ours[p][0] != 'full': continue
        was = before.get(p, ('nothing',))[0]
        far = min((max(abs(p[0] - o[0]), abs(p[1] - o[1])) for o in old_ones), default=99)
        kind = f'was {was}' if was not in BARE else f'new, {far} away' if far < 5 else 'new, 5 or more away'
        n = b = g = 0
        for y in range(-4, 20):
            x, o = own[p][1].get(y), ours[p][1].get(y)
            if x is not None and o is not None and (ne := x != o).any():
                n += int(ne.sum())
                name = name if len(name) == len(NAMES) else {v: k for k, v in NAMES.items()}
                for u, v in zip(x[ne], o[ne]):
                    kinds[(kind.split(',')[0], *brief(name[u], name[v]))] += 1
                    g += name[u].split(' ')[0] in GROUND and name[v].split(' ')[0] in GROUND
            x, o = own[p][2].get(y), ours[p][2].get(y)
            if x is not None and o is not None and (ne := x != o).any():
                b += int(ne.sum())
                name = name if len(name) == len(NAMES) else {v: k for k, v in NAMES.items()}
                for u, v in zip(x[ne], o[ne]): lands[(kind.split(',')[0], name[u], name[v])] += 1
        e = by[kind]
        for i, v in enumerate((1, n > 0, n, b > 0, b, g)): e[i] += v
        if (n or b) and show > 0:
            show -= 1
            print(f'  chunk {p} ({kind}): {n} blocks, {b} biomes')
    if all(os.path.exists(f'{work}/{n}.json') for n in ('own', 'flint')):
        a, b = (json.load(open(f'{work}/{n}.json')) for n in ('own', 'flint'))
        print(len(a), 'times a structure was looked for, not alike:', [(x, y[2]) for x, y in zip(a, b) if x != y])
    # Structures: which begin where, and of which pieces.
    starts = lambda c: {k: [(p.get('id', '').lower(), str(p.get('BB'))) for p in s.get('Children', [])] for k, s in c[3].get('structures', {}).get('starts', {}).items() if s.get('id') != 'INVALID'}
    reach = lambda c: {k: sorted(v[1]) for k, v in c[3].get('structures', {}).get('References', {}).items() if len(v[1])}
    a, b = ({p: f(c) for p, c in all_.items() if p in own and p in ours} for all_, f in ((own, starts), (ours, starts)))
    print(sum(map(len, a.values())), 'structures begin there, not alike:', [(p, *(str(x)[:300] for x in (a[p], b[p]))) for p in sorted(a) if a[p] != b[p]][:8])
    a, b = ({p: reach(c) for p, c in all_.items() if p in own and p in ours and own[p][0] == ours[p][0] == 'full'} for all_ in (own, ours))
    print(sum(map(len, a.values())), 'chunks reached by one, not alike:', [(p, a[p], b[p]) for p in sorted(a) if a[p] != b[p]][:8])
    for k in sorted(by): print(f'{k}: {by[k][0]} chunks, {by[k][1]} with other blocks ({by[k][2]}, {by[k][5]} of them ground), {by[k][3]} with other biomes ({by[k][4]})')
    for list_ in kinds, lands:
        for k, n in list_.most_common(25): print(f'   {n}: {k[0]}: {k[1]} / {k[2]}')


if __name__ == '__main__':
    main()
