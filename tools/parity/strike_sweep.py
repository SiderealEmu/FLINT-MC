#!/usr/bin/env python3
"""Lightning strikes one of every kind of mob and thing: what becomes of it, on vanilla and on Flint.

  strike_sweep.py WORK_DIR VANILLA_DIR FLINT_BINARY

COPIES=n of each kind (a bolt flashes once to three times by chance), ONLY=kind,kind, DATA='snbt' is added to each.
FIRE=1: on ground where the bolt lights fires. Told is every field whose values on the two servers have none in common.
"""
import collections
import os
import re
import shutil
import sys
import threading
import time

import world_swap as ws
from mob_sweep import flat, snbt, types

COPIES, ONLY, DATA, FIRE = int(os.environ.get('COPIES', 6)), os.environ.get('ONLY'), os.environ.get('DATA', ''), os.environ.get('FIRE')
CELL, ROW, LOOKS = 9, 33, (1, 3, 12, 40)
# Dice, places and what no two are alike in.
RANDOM = re.compile(r'^(UUID|Pos|Motion|Rotation|attributes|LastPoseTick|.*uuid|Owner|EggLayTime|scute_time|EatingHaystack|variant|next_weather_age|Brain|LastRestock|LastGossipDecay|drop_chances|Inventory|sleeping|Item.components|tick|WanderTarget|PersistenceRequired|equipment|HandDropChances|Offers|Xp|ExplosionPower|block_pos|home_pos)')
SKIP = ('player', 'ender_dragon', 'mannequin', 'lightning_bolt', 'fishing_bobber', 'evoker_fangs')
ws.PORTS.update({'vanilla': (29550, 29551), 'flint': (29552, 29553)})


def spot(i): return (i % ROW - ROW // 2) * CELL + 0.5, (i // ROW - ROW // 2) * CELL + 0.5


def run(kind, folder, where, out):
    shutil.rmtree(folder, ignore_errors=True)
    pack = f'{folder}/world/datapacks/s'
    os.makedirs(f'{pack}/data/s/function')
    open(f'{pack}/pack.mcmeta', 'w').write('{"pack": {"description": "", "min_format": 1, "max_format": 999}}')
    kinds = [t for t, _ in types() if t not in SKIP and (not ONLY or t in ONLY.split(','))]
    cells = [(t, i * COPIES + n) for i, t in enumerate(kinds) for n in range(COPIES)]
    edge = ROW // 2 * CELL + 8
    y = -60 if FIRE else -59.5
    with open(f'{pack}/data/s/function/build.mcfunction', 'w') as f:
        for x in range(-edge, edge + 1, 64):
            for z in range(-edge, edge + 1, 64): f.write(f'fill {x} -60 {z} {x + 63} -60 {z + 63} {"air" if FIRE else "smooth_stone_slab"}\n')
        for t, i in cells: f.write('summon {} {} {} {} {{NoAI:1b,Silent:1b,Tags:[a]{}}}\n'.format(t, spot(i)[0], y, spot(i)[1], ',' + DATA if DATA else ''))
    with open(f'{pack}/data/s/function/strike.mcfunction', 'w') as f:
        for t, i in cells: f.write(f'summon lightning_bolt {spot(i)[0]} {y} {spot(i)[1]}\n')
    s = ws.Server(kind, folder, where, 'flat', 'false')
    for c in ('spawn_mobs false', 'advance_time false', 'random_tick_speed 0', 'max_command_sequence_length 1000000', 'max_block_modifications 1000000', 'respawn_radius 0'): s.cmd(f'gamerule {c}')
    for c in ('time set midnight', 'difficulty normal'): s.cmd(c)
    for x in range(-edge, edge + 1, 128):
        for z in range(-edge, edge + 1, 128): s.cmd(f'forceload add {x} {z} {x + 127} {z + 127}')
    now = lambda: int(re.search(r'is (\d+)', s.cmd('time query gametime'))[1])

    def step(n):
        end = now() + n
        s.cmd(f'tick step {n}')
        while now() < end: time.sleep(0.05)
        time.sleep(0.2)
    s.cmd('tick unfreeze')
    time.sleep(6)
    s.cmd('tick freeze')
    s.cmd('function s:build')
    step(2)
    s.cmd('function s:strike')
    done = 0
    for n in LOOKS:
        step(n)
        done += n
        for t, i in cells:
            x, z = spot(i)
            box = f'type=!lightning_bolt,x={x - 3},dx=6,y=-62,dy=12,z={z - 3},dz=6'
            said = s.cmd(f'execute as @e[{box}] run data get entity @s')
            what = []
            for one in re.split(r'(?=(?:^|(?<=[}\]"\w]))[A-Z][\w\' ]{1,40} has the following entity data: )', said):
                if ' data: ' not in one: continue
                name, d = one.split(' has the following entity data: ', 1)
                what.append(name)
                try: f = dict(flat(snbt(d)))
                except Exception as e: f = {'unread': str(e)[:60]}
                for k, v in f.items():
                    if not RANDOM.match(k.strip('.')): out[(done, t, f'{name}: {re.sub(r"[0-9]+", "", k)}')][str(v)] += 1
            out[(done, t, 'who')][', '.join(sorted(what))] += 1
    s.stop()


def main():
    work, vanilla, flint = sys.argv[1:4]
    a, b = collections.defaultdict(collections.Counter), collections.defaultdict(collections.Counter)
    jobs = [threading.Thread(target=run, args=j) for j in (('vanilla', f'{work}/vanilla', vanilla, a), ('flint', f'{work}/flint', flint, b))]
    for j in jobs: j.start()
    for j in jobs: j.join()
    odd = collections.OrderedDict()
    there = {(n, t): [{w for all_ in side[(n, t, 'who')] for w in all_.split(', ')} for side in (a, b)] for n, t, f in [*a] if f == 'who'}
    for k in list(a) + [k for k in b if k not in a]:
        va, vb = a.get(k), b.get(k)
        if va and vb and set(va) & set(vb): continue
        # (Something that is there on one side only is told once, by `who`, if it never is on the other.)
        if k[2] != 'who' and any(k[2].split(': ')[0] not in names for names in there[(k[0], k[1])]): continue
        odd.setdefault((k[2].split(': ')[-1], str(va and va.most_common(3))[:90], str(vb and vb.most_common(3))[:90]), []).append(f'{k[1]} after {k[0]}')
    for (f, x, y), who in odd.items(): print(f'{f}\n    vanilla {x}\n    flint   {y}\n    {len(who)}: {", ".join(who)[:150]}')
    print(f'{len(a)} things looked at, {len(odd)} kinds of difference')


if __name__ == '__main__':
    main()
