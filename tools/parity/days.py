#!/usr/bin/env python3
"""Whole days pass over villages and wild land: does the same become of them as in vanilla?

  days.py WORK_DIR VANILLA_DIR FLINT_BINARY [DAYS]

Vanilla makes the land of one seed around villages and in some biomes and stops the clock. Vanilla and Flint go on with
a copy each, somebody hovering over each place, for DAYS (1), with sun and rain by turns: with grown, eaten and trampled plants,
villagers at work, births, golems, animals, monsters by night. Told is what differs, place by place:
who was there on average (counted every 1000 ticks), which blocks became which, and how villagers fared. All of it is
partly chance: * marks what is far from vanilla for the numbers it is made of. KEEP=1 takes the land made before, KEEP=2 vanilla's
days too. TWICE=1 (with KEEP=2) lets vanilla take Flint's place, to see what chance does. SPOTS=village_plains,swamp,... picks places.
DIM=the_nether and DIM=the_end look at the biomes and structures of those instead.
"""
import collections
import json
import math
import multiprocessing
import os
import re
import shutil
import sys
import threading
import time

import world_swap as ws
from beside_sweep import Sitter
from dwellers import read

DAYS = float(sys.argv[4]) if len(sys.argv) > 4 else 1
STEP, FAR = 1000, 6
ws.PORTS.update({'vanilla': (29490, 29491), 'flint': (29492, 29493)})
SPOTS = {f'village_{k}': f'structure minecraft:village_{k}' for k in ('plains', 'desert', 'savanna', 'snowy', 'taiga')}
SPOTS |= {k: f'biome minecraft:{k}' for k in ('forest', 'swamp', 'sparse_jungle', 'beach', 'old_growth_pine_taiga', 'meadow', 'mangrove_swamp')}
DIM = os.environ.get('DIM', 'overworld')
if DIM == 'the_nether':
    SPOTS = {k: f'biome minecraft:{k}' for k in ('nether_wastes', 'crimson_forest', 'warped_forest', 'soul_sand_valley', 'basalt_deltas')}
    SPOTS |= {k: f'structure minecraft:{k}' for k in ('fortress', 'bastion_remnant')}
elif DIM == 'the_end':
    SPOTS = {k: f'biome minecraft:{k}' for k in ('the_end', 'end_highlands', 'end_midlands', 'small_end_islands')} | {'end_city': 'structure minecraft:end_city'}
IN = f'execute in minecraft:{DIM}'
if os.environ.get('SPOTS'): SPOTS = {k: v for k, v in SPOTS.items() if k in os.environ['SPOTS'].split(',')}


def begin(folder, vanilla):
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(folder)
    s = ws.Server('vanilla', folder, vanilla, 'normal', 'true')
    s.cmd('gamerule random_tick_speed 0')
    at = {}
    for name, what in SPOTS.items():
        found = re.search(r'\[(-?\d+), [^,]+, (-?\d+)\]', s.cmd(f'{IN} positioned 0 70 0 run locate {what}'))
        if not found: continue
        x, z = (int(v) // 16 * 16 + 8 for v in found.groups())
        n = FAR + 2
        for dx in range(-n, n + 1): s.cmd(f'{IN} run forceload add {x + dx * 16} {z - n * 16} {x + dx * 16} {z + n * 16}')
        for dx in range(-n, n + 1):
            for dz in range(-n, n + 1):
                while 'passed' not in s.cmd(f'{IN} if loaded {x + dx * 16} 0 {z + dz * 16}'): time.sleep(0.05)
        s.cmd('save-all flush')
        s.cmd(f'{IN} positioned {x} 0 {z} positioned over motion_blocking run summon marker ~ ~ ~ {{Tags:["top"]}}')
        said = s.cmd('data get entity @e[type=marker,tag=top,limit=1] Pos[1]')
        s.cmd('kill @e[tag=top]')
        # (Under the Nether's roof, maybe in the rock: nothing harms who is in creative.)
        at[name] = [x, 70 if DIM == 'the_nether' else max(int(float(said.rsplit(' ', 1)[1].rstrip('d'))), 40) + 14, z]
        s.cmd(f'{IN} run forceload remove all')
    s.cmd('save-all flush')
    s.stop()
    json.dump(at, open(f'{folder}/at.json', 'w'))


def live(kind, folder, where, base):
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(folder)
    shutil.copytree(f'{base}/world', f'{folder}/world')
    at = json.load(open(f'{base}/at.json'))
    s = ws.Server(kind, folder, where, 'normal', 'true', far=FAR)
    for c in ('gamerule advance_weather false', 'gamerule random_tick_speed 3', 'difficulty normal', 'time set 0', 'weather clear', 'gamerule respawn_radius 0'): s.cmd(c)
    who = []
    with ws.JOIN:
        ws.javabot.setup('127.0.0.1', ws.PORTS[kind][0], '/tmp/days', {})
        for i, (x, y, z) in enumerate(at.values()):
            w = Sitter(f'P{i}', {})
            who.append(w)
            while not (w.pos and w.id): time.sleep(0.02)
            s.cmd(f'gamemode creative P{i}')
            s.cmd(f'{IN} run tp P{i} {x} {y} {z}')
    # (Vanilla takes its time to load all this, and what is not there yet has no turns.)
    for x, _, z in at.values():
        for i in range((2 * FAR + 1) ** 2):
            dx, dz = (v - FAR for v in divmod(i, 2 * FAR + 1))
            while 'passed' not in s.cmd(f'{IN} if loaded {x + dx * 16} 0 {z + dz * 16}'): time.sleep(0.05)
    time.sleep(3)
    counts, began, sprint = {k: collections.Counter() for k in at}, time.time(), 0
    for n in range(int(DAYS * 24000 / STEP)):
        if n % 5 == 0: s.cmd('weather ' + ('rain' if n // 5 % 2 else 'clear'))
        until = clock(s) + STEP
        t = time.time()
        s.cmd(f'tick sprint {STEP}')
        while clock(s) < until:
            time.sleep(0.2)
            if s.run.poll() is not None: sys.exit(f'{kind} stopped')
        sprint += time.time() - t
        for i, k in enumerate(at):
            said = s.cmd(f'execute at P{i} as @e[type=!player,distance=..{FAR * 16}] run data get entity @s Air')
            counts[k].update(re.findall(r'([^:]+?) has the following entity data: -?\d+s', said))
    s.cmd('tick freeze')
    s.cmd('save-all flush')
    for w in who: w.open = False
    json.dump(counts, open(f'{folder}/counts.json', 'w'))
    print(kind, 'lived', DAYS, 'days in', round(sprint), 's')
    s.stop()


def clock(s):
    while not (said := re.search(r'is (\d+)', s.cmd('time query gametime'))): time.sleep(0.1)
    return int(said[1])


def name(b): return (b or '?').replace('minecraft:', '')


def became(base, after, at):
    """What of the land around a place is no more what it was, and how the villagers are."""
    x, _, z = at
    near = lambda p: abs(p[0] * 16 + 8 - x) <= (FAR - 1) * 16 and abs(p[1] * 16 + 8 - z) <= (FAR - 1) * 16
    n, life = collections.Counter(), collections.Counter()
    a, b = (land(f, near) for f in (base, after))
    for p in a.keys() & b.keys():
        c, d = ({q['Y']: q['block_states'][1] for q in w[p]['sections'] if 'block_states' in q} for w in (a, b))
        for y in c.keys() & d.keys():
            if c[y] != d[y]: n.update((name(u), name(v)) for u, v in zip(c[y], d[y]) if u != v)
    for w in read(after, DIM, 'entities', near).values():
        for e in w.get('Entities', []): fares(e, life)
    return n, life


def land(folder, near):
    where, out = f'{folder}/world/dimensions/minecraft/{DIM}/region', {}
    for f in sorted(os.listdir(where)):
        rx, rz = map(int, f.split('.')[1:3])
        for i, get in ws.chunks(f'{where}/{f}').items():
            p = rx * 32 + i % 32, rz * 32 + i // 32
            if near(p): out[p] = get()
    return out


def fares(e, n):
    kind = e['id'][10:]
    if kind == 'villager':
        n['villager ' + e['VillagerData']['profession'][10:]] += 1
        n[f'villager level {e["VillagerData"].get("level")}'] += 1
        if int(e.get('Age', '0')) < 0: n['villager child'] += 1
        for i in things(e.get('Inventory')): n[f'villager has {i["id"][10:]}'] += int(i.get('count', 1))
        n['villager gossip'] += len(things(e.get('Gossips')))
        n['villager experience'] += int(e.get('Xp', 0))
        for m in e['Brain']['memories']: n[f'villager remembers {m[10:]}'] += 1
    elif kind == 'item': n[f'item {e["Item"]["id"][10:]}'] += int(e['Item'].get('count', 1))
    elif 'Age' in e and int(re.sub(r'\D+$', '', str(e['Age']))) < 0: n[f'young {kind}'] += 1
    if kind == 'sheep' and e.get('Sheared') == '1b': n['sheared sheep'] += 1


def things(l): return [] if l is None else l[1] if isinstance(l, tuple) else l


def odd(a, b, per=1):
    """How unlikely two such numbers are for one and the same thing (in standard deviations of counts)."""
    return abs(a - b) / math.sqrt(per * (a + b) + 1)


def tell(title, a, b, scale=1, least=2.0):
    rows = sorted(((odd(a[k] / scale, b[k] / scale), k) for k in a.keys() | b.keys()), key=lambda r: -r[0])
    for o, k in rows:
        if o >= least: print(f'  {"*" if o > 4 else " "} {title}{k if isinstance(k, str) else " > ".join(k)}: {a[k] / scale:.4g} in vanilla, {b[k] / scale:.4g} in Flint')


def main():
    work, vanilla, flint = sys.argv[1:4]
    keep = int(os.environ.get('KEEP', 0))
    base, a, b = (f'{work}/{n}' for n in ('land', 'vanilla', 'flint'))
    os.makedirs(work, exist_ok=True)
    if not keep: begin(base, vanilla)
    jobs = [] if keep > 1 else [('vanilla', a, vanilla, base)]
    if keep < 3:
        if os.environ.get('TWICE'):
            if keep < 2: sys.exit('TWICE=1 needs KEEP=2')
            b = f'{work}/again'
            jobs.append(('vanilla', b, vanilla, base))
        else: jobs.append(('flint', b, flint, base))
    jobs = [threading.Thread(target=live, args=j) for j in jobs]
    for j in jobs: j.start()
    for j in jobs: j.join()
    u, v = (json.load(open(f'{f}/counts.json')) for f in (a, b))
    places = json.load(open(f'{base}/at.json'))
    with multiprocessing.Pool() as pool:
        all_ = pool.starmap(became, [(base, f, at) for f in (a, b) for at in places.values()], 1)
    x, y = dict(zip(places, all_)), dict(zip(places, all_[len(places):]))
    steps, sums = int(DAYS * 24000 / STEP), [collections.Counter() for _ in range(6)]
    for k in x:
        print(k)
        for s, n in zip(sums, (u[k], v[k], *x[k], *y[k])): s.update(n)
        tell('', collections.Counter(u[k]), collections.Counter(v[k]), steps)
        tell('', x[k][0], y[k][0], least=4)
        tell('', x[k][1], y[k][1])
    print('all places')
    tell('', *sums[:2], steps)
    tell('', sums[2], sums[4], least=3)
    tell('', sums[3], sums[5])


if __name__ == '__main__':
    main()
