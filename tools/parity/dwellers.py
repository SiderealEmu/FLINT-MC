#!/usr/bin/env python3
"""What stands and lives in the structures of new land: is it what vanilla puts there?

  dwellers.py WORK_DIR VANILLA_DIR FLINT_BINARY [STRUCTURE...]

Two servers make a world of the same seed (arguments as for world_swap.py), look for each structure nearest to FROM=x,z,
make the land around it (REACH=5 chunks) while time stands still, and save. Compared are the block entities (chests and
their loot tables, spawners, signs...) of all chunks and the entities (villagers, guards, item frames...) of those
structures reach into. KEEP=1 uses vanilla's answer again, KEEP=2 Flint's too. TWICE=1 (with KEEP=1)
lets vanilla take Flint's place: what differs then is down to chance in vanilla. SHOW=n: so many examples of each kind.
PART=0/3 takes every third structure (own ports, so parts can run side by side).
"""
import collections
import json
import os
import re
import shutil
import sys
import threading
import time

import world_swap as ws

FROM = tuple(map(int, os.environ.get('FROM', '0,0').split(',')))
REACH = int(os.environ.get('REACH', 5))
PART = tuple(map(int, os.environ.get('PART', '0/1').split('/')))
SHOW = int(os.environ.get('SHOW', 2))
ws.PORTS.update({'vanilla': (29470 + PART[0] * 4, 29471 + PART[0] * 4), 'flint': (29472 + PART[0] * 4, 29473 + PART[0] * 4)})
CAMPS = 'bamboo_jungle birch_forest cherry_grove dappled_forest flower_forest forest meadow old_growth_birch_forest old_growth_pine_taiga old_growth_spruce_taiga pale_garden savanna snowy_taiga sparse_jungle swamp taiga windswept_forest wooded_badlands'
ALL = {
    'overworld': ('village_plains village_desert village_savanna village_snowy village_taiga pillager_outpost mansion monument swamp_hut igloo desert_pyramid jungle_pyramid '
                  'ancient_city trial_chambers trail_ruins stronghold mineshaft mineshaft_mesa ocean_ruin_cold ocean_ruin_warm shipwreck shipwreck_beached buried_treasure ruined_portal '
                  'ruined_portal_desert ruined_portal_jungle ruined_portal_mountain ruined_portal_ocean ruined_portal_swamp').split() + [f'abandoned_camp_{b}' for b in CAMPS.split()],
    'the_nether': 'fortress bastion_remnant nether_fossil ruined_portal_nether'.split(),
    'the_end': ['end_city'],
}
# What says when or by which dice something came into being.
CHANCE = {'UUID', 'Motion', 'fall_distance', 'OnGround', 'Air', 'Pos', 'Rotation'}


def visit(kind, folder, where, wanted):
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(folder)
    s = ws.Server(kind, folder, where, 'normal', 'true')
    s.cmd('gamerule random_tick_speed 0')
    found = {}
    for dim, name in wanted:
        said = s.cmd(f'execute in {dim} positioned {FROM[0]} 60 {FROM[1]} run locate structure minecraft:{name}')
        at = re.search(r'\[(-?\d+), [^,]+, (-?\d+)\]', said)
        found[name] = at and [int(at[1]), int(at[2])]
        if not at: continue
        x, z = (int(v) >> 4 for v in at.groups())
        box = f'{(x - REACH) * 16} {(z - REACH) * 16} {(x + REACH) * 16} {(z + REACH) * 16}'
        s.cmd(f'execute in {dim} run forceload add {box}')
        began = time.time()
        for cx in range(x - REACH, x + REACH + 1):
            for cz in range(z - REACH, z + REACH + 1):
                while 'passed' not in s.cmd(f'execute in {dim} if loaded {cx * 16} 0 {cz * 16}'):
                    time.sleep(0.05)
                    if time.time() - began > 100: sys.exit(f'{kind}: {name}: chunk {cx} {cz} never comes')
        time.sleep(0.3)
        s.cmd('save-all flush')
        s.cmd(f'execute in {dim} run forceload remove {box}')
    json.dump(found, open(f'{folder}/found.json', 'w'))
    s.cmd('save-all flush')
    s.stop()


def read(folder, dim, what, near):
    """{(x, z): chunk} of those `near` picks."""
    where, out = f'{folder}/world/dimensions/minecraft/{dim}/{what}', {}
    keep, ws.cells = ws.cells, lambda c, count, least: [c]
    for f in sorted(os.listdir(where)) if os.path.isdir(where) else ():
        rx, rz = map(int, f.split('.')[1:3])
        for i, get in ws.chunks(f'{where}/{f}').items():
            p = rx * 32 + i % 32, rz * 32 + i // 32
            if near(p): out[p] = get()
    ws.cells = keep
    return out


def main():
    work, vanilla, flint, *names = sys.argv[1:]
    wanted = [(d, n) for d, l in ALL.items() for n in l if not names or n in names][PART[0]::PART[1]]
    keep, a, b = os.environ.get('KEEP'), f'{work}/own{PART[0]}', f'{work}/flint{PART[0]}'
    os.makedirs(work, exist_ok=True)
    jobs = [('vanilla', a, vanilla, wanted)] if not keep else []
    if keep != '2': jobs.append(('vanilla' if os.environ.get('TWICE') else 'flint', b, vanilla if os.environ.get('TWICE') else flint, wanted))
    if os.environ.get('TWICE') and len(jobs) > 1: sys.exit('TWICE=1 needs KEEP=1')
    jobs = [threading.Thread(target=visit, args=j) for j in jobs]
    for j in jobs: j.start()
    for j in jobs: j.join()
    where, theirs = (json.load(open(f'{f}/found.json')) for f in (a, b))
    for n in where.keys() | theirs.keys():
        if where.get(n) != theirs.get(n): print('found elsewhere:', n, where.get(n), theirs.get(n))
    print('not found:', [n for n, p in where.items() if not p])
    count, rest = collections.Counter(), collections.defaultdict(list)

    def usual(e):
        """(Attributes: only what changes them, by name: how much is down to chance.)"""
        if 'attributes' not in e: return e
        l = e['attributes'][1] if isinstance(e['attributes'], tuple) else e['attributes']
        return {**e, 'attributes': sorted((a['id'], *sorted(m['id'] for m in (a['modifiers'][1] if isinstance(a['modifiers'], tuple) else a['modifiers']))) for a in l if a.get('modifiers'))}

    def compare(kind, x, y, spot):
        x, y = usual(x), usual(y)
        for k in sorted(x.keys() | y.keys()):
            if k in CHANCE or x.get(k) == y.get(k): continue
            rest[kind, k].append((spot, str(x.get(k))[:160], str(y.get(k))[:160]))

    for dim in ALL:
        spots = {n: where[n] for d, n in wanted if d == dim and where.get(n)}
        if not spots: continue
        near = lambda p: any(abs(p[0] - (x >> 4)) <= REACH and abs(p[1] - (z >> 4)) <= REACH for x, z in spots.values())
        land = [read(f, dim, 'region', near) for f in (a, b)]
        life = [read(f, dim, 'entities', near) for f in (a, b)]
        for p in sorted(land[0].keys() & land[1].keys()):
            c, d = land[0][p], land[1][p]
            if not all(e.get('status') == 'minecraft:full' for e in (c, d)): continue
            of = sorted(k.removeprefix('minecraft:') for k, v in c.get('structures', {}).get('References', {}).items() if len(v[1]))
            count['chunks'] += 1
            u, v = ({(int(e['x']), int(e['y']), int(e['z'])): e for e in w.get('block_entities', [])} for w in (c, d))
            for k in sorted(u.keys() | v.keys()):
                x, y = u.get(k), v.get(k)
                if x and y and x['id'] == y['id']:
                    count['block entities'] += 1
                    # (Flint does not write what says nothing.)
                    x, y = ({k: v for k, v in w.items() if k not in ('keepPacked', 'components', 'x', 'y', 'z') and v not in ({}, [], '0b')} for w in (x, y))
                    compare(x['id'], x, y, (dim, *k))
                else: rest[(x or y)['id'], 'only in vanilla' if not y else 'only in Flint' if not x else 'another'].append(((dim, *k), of, (y or x)['id']))
            if not of: continue  # (only animals live elsewhere)
            u, v = (collections.defaultdict(list) for _ in range(2))
            for at, w in (u, life[0]), (v, life[1]):
                for e in w.get(p, {}).get('Entities', []):
                    at[e['id'], tuple(int(float(str(n).rstrip('d')) // 1) for n in (e['Pos'][1] if isinstance(e['Pos'], tuple) else e['Pos']))].append(e)
            for k in sorted(u.keys() | v.keys()):
                x, y = u.get(k, []), v.get(k, [])
                count['entities'] += len(x)
                if len(x) != len(y): rest[k[0], 'more in vanilla' if len(x) > len(y) else 'more in Flint'].append(((dim, *k[1]), of, (len(x), len(y))))
                for e, f in zip(x, y): compare(k[0], e, f, (dim, *k[1]))
    print(dict(count))
    for k in sorted(rest):
        print(*k, len(rest[k]))
        for e in rest[k][:SHOW]: print('     ', *e)


if __name__ == '__main__':
    main()
