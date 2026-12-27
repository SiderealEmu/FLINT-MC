#!/usr/bin/env python3
"""Trial spawners of every kind run trial after trial, plain and ominous: do they do it as in vanilla?

  trial_runs.py WORK_DIR VANILLA_DIR FLINT_BINARY REPORTS_DATA [TICKS]

REPORTS_DATA is `data/minecraft` out of the server's own jar (for the names of the spawners). Beside each spawner stands a
player nothing harms; its mobs are killed two seconds after they came, what it gives is counted and taken away, and it rests
for 400 ticks only. Told is how long it was in which state, what came and what it gave; * marks what is far apart.
OWN=7: 14 spawners of a data pack's own instead, with settings at random (7 is the seed).
"""
import collections
import json
import math
import os
import random
import re
import shutil
import sys
import threading
import time

import world_swap as ws
from beside_sweep import Sitter

TICKS = int(sys.argv[5]) if len(sys.argv) > 5 else 12000
ws.PORTS.update({'vanilla': (29516, 29517), 'flint': (29518, 29519)})
G, APART = -60, 80
MOBS = 'breeze husk spider zombie bogged skeleton stray cave_spider silverfish slime'.split()
STATES = 'inactive waiting_for_players active waiting_for_reward_ejection ejecting_reward cooldown'.split()


OWN = os.environ.get('OWN')
GIFTS = ['spawners/trial_chamber/key', 'spawners/trial_chamber/consumables', 'spawners/ominous/trial_chamber/key', 'chests/igloo_chest', 'gameplay/cat_morning_gift', 'no/such']


def kinds(data):
    if OWN: return [f't:c{i}' for i in range(14)]
    top = f'{data}/trial_spawner'
    return sorted(os.path.relpath(d, top) for d, _, fs in os.walk(top) if 'normal.json' in fs)


def own(r):
    """Settings at random."""
    out = {'spawn_potentials': [{'weight': r.randint(1, 4), 'data': potential(r)} for _ in range(r.choice([0, 1, 1, 1, 2, 3]))]}
    for name, some in (('spawn_range', [1, 2, 4, 6, 9]), ('total_mobs', [0, 0.9, 1, 2.5, 6, 12]), ('simultaneous_mobs', [0, 0.5, 1, 2, 3.7]), ('total_mobs_added_per_player', [0, 2, 3.5]),
                       ('simultaneous_mobs_added_per_player', [0, 0.5, 2]), ('ticks_between_spawn', [0, 1, 20, 40, 65])):
        if r.random() < 0.7: out[name] = r.choice(some)
    if r.random() < 0.6: out['loot_tables_to_eject'] = [{'weight': r.randint(0, 3) if n else 2, 'data': f'minecraft:{t}'} for n, t in enumerate(r.sample(GIFTS, r.randint(1, 3)))]
    if r.random() < 0.5: out['items_to_drop_when_ominous'] = 'minecraft:' + r.choice(GIFTS + ['spawners/trial_chamber/items_to_drop_when_ominous'])
    return out


def potential(r):
    out = {'entity': {'id': r.choice(MOBS)}}
    if r.random() < 0.3: out['entity'] = r.choice([{'id': 'slime', 'Size': 1}, {'id': 'husk', 'IsBaby': True, 'CustomName': 'x'}, {'id': 'skeleton', 'equipment': {'mainhand': {'id': 'stick'}}}, {}])
    if r.random() < 0.25: out['custom_spawn_rules'] = {k: {'min_inclusive': r.choice([0, 0, 3]), 'max_inclusive': r.choice([7, 15])} for k in r.sample(['block_light_limit', 'sky_light_limit'], r.randint(1, 2))}
    if r.random() < 0.3: out['equipment'] = {'loot_table': r.choice(['minecraft:equipment/trial_chamber', 'minecraft:equipment/trial_chamber_melee', 'minecraft:equipment/trial_chamber_ranged']), **({'slot_drop_chances': r.choice([0.0, 1.0])} if r.random() < 0.5 else {})}
    return out


def owns(world, names):
    """A pack with the settings of `names`, which begin with `t:`."""
    for name in names:
        for part in ('normal', 'ominous'):
            path = f'{world}/datapacks/trials/data/t/trial_spawner/{name[2:]}/{part}.json'
            os.makedirs(os.path.dirname(path), exist_ok=True)
            json.dump(own(random.Random(f'{OWN} {name} {part}')), open(path, 'w'))


def pack(world, names):
    base = f'{world}/datapacks/trials'
    os.makedirs(f'{base}/data/t/function', exist_ok=True)
    os.makedirs(f'{base}/data/minecraft/tags/function', exist_ok=True)
    json.dump({'pack': {'description': '', 'min_format': 48, 'max_format': 1000, 'supported_formats': [48, 1000]}}, open(f'{base}/pack.mcmeta', 'w'))
    json.dump({'values': ['t:tick']}, open(f'{base}/data/minecraft/tags/function/tick.json', 'w'))
    s, tick, files = 'scoreboard players', ['execute unless score go go matches 1 run return 0'], {}
    for i in range(len(names)):
        at = f'execute positioned {i * APART} {G + 1} 0'
        for k, state in enumerate(STATES):
            for o in ('false', 'true'): tick.append(f'{at} if block ~ ~ ~ trial_spawner[trial_spawner_state={state},ominous={o}] run {s} add S{i} {"o" if o == "true" else "n"}{k} 1')
        tick.append(f'{at} as @e[type=!player,distance=..30] run function t:at{i}')
        # What came, by its name: the lists are read at the end.
        files[f'at{i}'] = [f'execute if entity @s[tag=!old] run function t:new{i}', 'scoreboard players add @s life 1',
                           'execute if score @s life matches 40.. if entity @s[type=!ominous_item_spawner,type=!item] run kill @s', 'execute if score @s life matches 2.. if entity @s[type=item] run kill @s']
        files[f'new{i}'] = ['tag @s add old', 'data modify storage t: e set value {}', *(f'execute if entity @s[type={m}] run data modify storage t: e.id set value "{m}"' for m in MOBS), 'data modify storage t: e.item set from entity @s Item.id',
                            'data modify storage t: e.n set from entity @s Item.count', 'data modify storage t: e.gear set from entity @s equipment.mainhand.id', 'data modify storage t: e.size set from entity @s Size',
                            f'data modify storage t:s{i} came append from storage t: e']
    for n, lines in {'tick': tick, **files}.items(): open(f'{base}/data/t/function/{n}.mcfunction', 'w').write('\n'.join(lines) + '\n')


def run(kind, folder, where, names, out):
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(f'{folder}/world')
    pack(f'{folder}/world', names)
    if OWN: owns(f'{folder}/world', names)
    s = ws.Server(kind, folder, where, 'flat', 'false', far=5)
    s.cmd('tick unfreeze')
    for o in ('go', 'life', *(f'{c}{k}' for c in 'no' for k in range(6))): s.cmd(f'scoreboard objectives add {o} dummy')
    for c in ('gamerule respawn_radius 0', 'gamerule random_tick_speed 0', 'gamerule mob_drops false', 'gamerule mob_griefing false', 'difficulty hard', 'gamerule advance_time false', 'time set 6000'): s.cmd(c)
    who = []
    with ws.JOIN:
        ws.javabot.setup('127.0.0.1', ws.PORTS[kind][0], '/tmp/days', {})
        for i in range(len(names)):
            w = Sitter(f'P{i}', {})
            who.append(w)
            while not (w.pos and w.id): time.sleep(0.02)
            s.cmd(f'gamemode creative P{i}')
            s.cmd(f'tp P{i} {i * APART + 3} {G} 0')
    s.cmd('tick freeze')
    s.cmd('kill @e[type=!player]')
    for i, name in enumerate(names):
        x = i * APART
        while not all('passed' in s.cmd(f'execute if loaded {x + dx} {G} {dz}') for dx in (-20, 20) for dz in (-20, 20)): time.sleep(0.1)
        s.cmd(f'fill {x - 14} {G - 1} -14 {x + 14} {G + 7} 14 stone hollow')
        s.cmd(f'fill {x - 13} {G} -13 {x + 13} {G + 6} 13 air')
        s.cmd(f'setblock {x} {G + 1} 0 trial_spawner{{normal_config:"{name}/normal",ominous_config:"{name}/ominous",target_cooldown_length:400}}')
        s.cmd(f'effect give P{i} resistance infinite 4 true')
        s.cmd(f'gamemode survival P{i}')
    s.cmd('scoreboard players set go go 1')
    s.cmd('tick unfreeze')
    now = lambda: int(re.search(r'is (\d+)', s.cmd('time query gametime'))[1])
    began, start = time.time(), now()
    for half in range(2):
        if half: s.cmd('effect give @a bad_omen infinite 0')
        s.cmd(f'tick sprint {TICKS // 2}')
        while now() < start + TICKS // 2 * (half + 1):
            time.sleep(0.3)
            if s.run.poll() is not None: sys.exit(f'{kind} stopped')
    print(kind, 'took', round(time.time() - began), 's', flush=True)
    s.cmd('tick freeze')
    for i, name in enumerate(names):
        n = collections.Counter({o: int(v) for o, v in re.findall(r'\[?([no]\d)\]?: (-?\d+)', s.cmd(f'scoreboard players list S{i}'))})
        came = collections.Counter()
        said = s.cmd(f'data get storage t:s{i} came')
        for e in re.findall(r'\{[^{}]*\}', said):
            get = lambda k: (re.search(rf'\b{k}: "?([\w:]+)', e) or [0, ''])[1].replace('minecraft:', '')
            came[' '.join(filter(None, (get('id'), get('item'), get('gear'), 'size ' + get('size') if get('size') else '')))] += int(get('n') or 1)
        out[name] = n, came
    for w in who: w.open = False
    s.stop()


def main():
    work, vanilla, flint, data = sys.argv[1:5]
    names, a, b = kinds(data), {}, {}
    jobs = [threading.Thread(target=run, args=j) for j in (('vanilla', f'{work}/vanilla', vanilla, names, a), ('flint', f'{work}/flint', flint, names, b))]
    for j in jobs: j.start()
    for j in jobs: j.join()
    sums = [collections.Counter() for _ in range(2)]
    for name in names:
        print(name)
        for (u, v, far) in ((a[name][0], b[name][0], lambda x, y: abs(x - y) > 0.25 * max(x, y) + 40), (a[name][1], b[name][1], lambda x, y: abs(x - y) > 3 * math.sqrt(x + y))):
            for k in sorted(u.keys() | v.keys()):
                what = f'{"ominous " if k[0] == "o" else ""}{STATES[int(k[1])]} (ticks)' if len(k) == 2 else k
                if far(u[k], v[k]) or os.environ.get('SHOW'): print(f'  {"*" if far(u[k], v[k]) else " "} {what:50} {u[k]:6} {v[k]:6}')
        for t, d in zip(sums, (a, b)): t.update(d[name][0]); t.update(d[name][1])
    print('all together')
    for k in sorted(sums[0].keys() | sums[1].keys()):
        x, y = sums[0][k], sums[1][k]
        what = f'{"ominous " if k[0] == "o" else ""}{STATES[int(k[1])]} (ticks)' if len(k) == 2 else k
        print(f'  {"*" if abs(x - y) > (0.1 * max(x, y) if len(k) == 2 else 3 * math.sqrt(x + y)) else " "} {what:50} {x:6} {y:6}')


if __name__ == '__main__':
    main()
