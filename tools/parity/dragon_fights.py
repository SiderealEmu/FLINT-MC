#!/usr/bin/env python3
"""Ender dragons fly, perch, breathe and charge at players for a long time: do they do it as in vanilla?

  dragon_fights.py WORK_DIR VANILLA_DIR FLINT_BINARY [TICKS]

Each scene has an End of its own (a data pack's dimensions) with one player who holds still. A function counts every tick
what the dragon is at, how high and how far out it flies, how fast, and what it does to the player. Told is each scene's
numbers on both servers, * marks what is far apart. 24000 ticks (the default) take a few minutes.
"""
import json
import math
import os
import re
import shutil
import sys
import threading
import time

import world_swap as ws
from beside_sweep import Sitter

TICKS = int(sys.argv[4]) if len(sys.argv) > 4 else 24000
ws.PORTS.update({'vanilla': (29500, 29501), 'flint': (29502, 29503)})
PHASES = 'holding strafing approaching landing takeoff flaming scanning roaring charging dying hovering'.split()
# Name: where the player is, whether the dragon minds them, whether it is hit, whether its crystals stand.
SCENES = {
    'watched': ((0, 80, 30), False, False, True), 'watched, no crystals': ((0, 80, 30), False, False, False),
    'beside the podium': ((9, 66, 0), True, False, True), 'on the island': ((45, 70, 10), True, False, False),
    'far out': ((0, 75, 110), True, False, False), 'fighting': ((8, 66, 5), True, True, False),
}
NUMBERS = ['y', 'far', 'fast', 'hits', 'cloud', 'ball', 'health', 'crystals', 'nearcloud']
LIVES = (1, 3, 10, 20, 30, 40)


def pack(world):
    base = f'{world}/datapacks/dragons'
    for d in ('dimension', 'function'): os.makedirs(f'{base}/data/d/{d}', exist_ok=True)
    os.makedirs(f'{base}/data/minecraft/tags/function', exist_ok=True)
    json.dump({'pack': {'description': '', 'min_format': 48, 'max_format': 1000, 'supported_formats': [48, 1000]}}, open(f'{base}/pack.mcmeta', 'w'))
    end = {'type': 'minecraft:the_end', 'generator': {'type': 'minecraft:noise', 'settings': 'minecraft:end', 'biome_source': {'type': 'minecraft:the_end'}}}
    for i in range(len(SCENES)): json.dump(end, open(f'{base}/data/d/dimension/e{i}.json', 'w'))
    json.dump({'values': ['d:tick']}, open(f'{base}/data/minecraft/tags/function/tick.json', 'w'))
    s = 'scoreboard players'
    tick = ['execute as @e[type=ender_dragon,tag=known] at @s run function d:one']
    for i in range(len(SCENES)):
        for what, kind in (('cloud', 'area_effect_cloud'), ('ball', 'dragon_fireball'), ('crystals', 'end_crystal')):
            tick.append(f'execute in d:e{i} positioned 0 64 0 as @e[type={kind},distance=..400] run {s} add @e[type=ender_dragon,tag=d{i}] {what} 1')
        tick.append(f'execute in d:e{i} positioned 0 64 0 as @e[type=dragon_fireball,distance=..400] run {s} add @s life 1')
        tick.append(f'execute in d:e{i} at P{i} as @e[type=area_effect_cloud,distance=..5] run {s} add @e[type=ender_dragon,tag=d{i}] nearcloud 1')
        for n in LIVES: tick.append(f'execute in d:e{i} positioned 0 64 0 as @e[type=dragon_fireball,distance=..400] if score @s life matches {n} run {s} add @e[type=ender_dragon,tag=d{i}] b{n} 1')
    one = [f'execute store result score @s phase run data get entity @s DragonPhase',
           *(f'execute store result score @s {c} run data get entity @s Pos[{i}] 10' for i, c in enumerate(('x', 'yy', 'z'))),
           'execute store result score @s hp run data get entity @s Health', f'{s} operation @s y += @s yy', f'{s} operation @s health += @s hp']
    for p in range(11):
        one.append(f'execute if score @s phase matches {p} run {s} add @s p{p} 1')
        one.append(f'execute if score @s phase matches {p} unless score @s was matches {p} run {s} add @s n{p} 1')
    one += [f'{s} operation @s was = @s phase',
            f'{s} operation @s ox -= @s x', f'{s} operation @s oz -= @s z', f'{s} operation @s ox *= @s ox', f'{s} operation @s oz *= @s oz',
            f'{s} operation @s fast += @s ox', f'{s} operation @s fast += @s oz', f'{s} operation @s ox = @s x', f'{s} operation @s oz = @s z']
    one += [f'execute positioned 0.0 ~ 0.0 unless entity @s[distance=..{r}] run {s} add @s far 10' for r in range(5, 200, 10)]
    one += ['execute if entity @s[tag=hit] run function d:hit']
    hit = [f'{s} add @s since 1', 'execute if score @s since matches ..59 run return 0', f'{s} set @s since 0', 'execute if score @s hp matches ..40 run data modify entity @s Health set value 200f',
           f'damage @s 8 minecraft:player_attack by P{list(SCENES).index("fighting")}']
    for n, lines in (('tick', tick), ('one', one), ('hit', hit)): open(f'{base}/data/d/function/{n}.mcfunction', 'w').write('\n'.join(lines) + '\n')


def run(kind, folder, where, out):
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(f'{folder}/world')
    pack(f'{folder}/world')
    s = ws.Server(kind, folder, where, 'flat', 'false', far=12)
    s.cmd('tick unfreeze')
    for o in ('phase', 'x', 'yy', 'z', 'hp', 'was', 'ox', 'oz', 'since', 'y', 'far', 'fast', 'cloud', 'ball', 'health', 'crystals', 'nearcloud', 'life', *(f'b{n}' for n in LIVES), *(f'{c}{p}' for c in 'pn' for p in range(11))): s.cmd(f'scoreboard objectives add {o} dummy')
    s.cmd('scoreboard objectives add hits minecraft.custom:minecraft.damage_resisted')
    for c in ('gamerule respawn_radius 0', 'gamerule spawn_mobs false', 'gamerule random_tick_speed 0', 'difficulty normal'): s.cmd(c)
    who = []
    with ws.JOIN:
        ws.javabot.setup('127.0.0.1', ws.PORTS[kind][0], '/tmp/days', {})
        for i, ((x, y, z), minded, _, _) in enumerate(SCENES.values()):
            w = Sitter(f'P{i}', {})
            who.append(w)
            while not (w.pos and w.id): time.sleep(0.02)
            s.cmd(f'gamemode creative P{i}')
            s.cmd(f'execute in d:e{i} run tp P{i} {x} {y} {z}')
    for i, ((x, y, z), minded, hit, crystals) in enumerate(SCENES.values()):
        at = f'execute in d:e{i} positioned 0 64 0'
        while 'passed' not in s.cmd(f'{at} if entity @e[type=ender_dragon,distance=..600]') or 'passed' not in s.cmd(f'{at} if entity @e[type=end_crystal,distance=..100]'): time.sleep(0.2)
        s.cmd(f'execute in d:e{i} run setblock {x} {y - 1} {z} bedrock')
        s.cmd(f'execute in d:e{i} run tp P{i} {x} {y} {z}')
        if minded:
            s.cmd(f'effect give P{i} resistance infinite 4 true')
            s.cmd(f'gamemode survival P{i}')
        if not crystals: s.cmd(f'{at} run kill @e[type=end_crystal,distance=..200]')
        for t in (f'd{i}', 'known', *(['hit'] if hit else [])): s.cmd(f'{at} run tag @e[type=ender_dragon,distance=..600] add {t}')
    time.sleep(2)
    s.cmd('scoreboard players reset * hits')
    now = lambda: int(re.search(r'is (\d+)', s.cmd('time query gametime'))[1])
    first, began = now(), time.time()
    s.cmd(f'tick sprint {TICKS}')
    while now() < first + TICKS:
        time.sleep(0.5)
        if s.run.poll() is not None: sys.exit(f'{kind} stopped')
    print(kind, 'took', round(time.time() - began), 's', flush=True)
    s.cmd('tick freeze')

    def score(name, o):
        m = re.search(r' has (-?\d+) ', s.cmd(f'scoreboard players get {name} {o}'))
        return int(m[1]) if m else 0
    for i, name in enumerate(SCENES):
        d = f'@e[type=ender_dragon,tag=d{i},limit=1]'
        n = max(sum(score(d, f'p{p}') for p in range(11)), 1)
        r = {f'{PHASES[p]} (share)': (score(d, f'p{p}') / n, n) for p in range(11)}
        r |= {f'{PHASES[p]} (times)': (score(d, f'n{p}'), None) for p in range(11)}
        for o in NUMBERS: r[o] = (score(f'P{i}' if o == 'hits' else d, o) / n, None)
        r |= {f'fireballs after {n} (times)': (score(d, f'b{n}'), None) for n in LIVES}
        r['fast'] = (math.sqrt(r['fast'][0]) * 2, None)
        out[name] = r
    for w in who: w.open = False
    s.stop()


def main():
    work, vanilla, flint = sys.argv[1:4]
    a, b = {}, {}
    jobs = [threading.Thread(target=run, args=j) for j in (('vanilla', f'{work}/vanilla', vanilla, a), ('flint', f'{work}/flint', flint, b))]
    for j in jobs: j.start()
    for j in jobs: j.join()
    json.dump([a, b], open(f'{work}/out.json', 'w'))
    for name in SCENES:
        print(name)
        for k in a[name]:
            (u, _), (v, _) = a[name][k], b[name][k]
            if not (u or v): continue
            if 'times' in k: far = abs(u - v) > 3 * math.sqrt(u + v)
            else: far = abs(u - v) > 0.2 * max(abs(u), abs(v)) and max(abs(u), abs(v)) > 0.02
            print(f'  {"*" if far else " "} {k:22} {u:10.4g} {v:10.4g}')


if __name__ == '__main__':
    main()
