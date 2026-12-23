#!/usr/bin/env python3
"""The farms that players build, left running for days: does each yield as much as in vanilla?

  farms.py WORK_DIR VANILLA_DIR FLINT_BINARY [TICKS]

SET=still (default): farms that need no natural spawning. SET=dark: a mob tower, a gold farm and the slimes of flat land,
each with a player of its own nearby. EACH: how often a farm stands there, ONLY=iron,wool: only those. Items are counted
and taken away as they come. AWAY=300 (with SET=still): nothing holds the land loaded, everybody is taken far away and back
every 300 ticks, at 100 ticks a second. * marks what is far apart.
"""
import collections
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
SET, EACH = os.environ.get('SET', 'still'), int(os.environ.get('EACH', 4))
AWAY = int(os.environ.get('AWAY', 0))
ws.PORTS.update({'vanilla': (29534, 29535), 'flint': (29536, 29537)})
G = -60


def row(xs, *lines):
    return [f'setblock {l.replace("X", f"~{x}")}' for x in xs for l in lines]


def cart(x, y, z):
    """A hopper cart under a block: it takes what lies on it."""
    return [f'setblock ~{x} ~{y - 1} ~{z} stone', f'setblock ~{x} ~{y} ~{z} rail', f'summon hopper_minecart ~{x} ~{y} ~{z}']


# Observers that look at each other never stop.
CLOCK = ['setblock ~-1 ~2 ~ observer[facing=west]', 'setblock ~-2 ~2 ~ observer[facing=east]']
# (A dot, which is what `setblock redstone_wire` makes, powers only what is below it.)
CROSS = 'redstone_wire[north=side,east=side,south=side,west=side]'
PAIR = 'components:{"minecraft:unbreakable":{}}'
STILL = {
    # Pistons and observers behind a row of canes, a stream carries them into a hopper.
    'sugar cane': ['fill ~-7 ~-1 ~-3 ~7 ~-1 ~3 stone', 'fill ~-6 ~ ~-2 ~4 ~3 ~-2 glass', 'fill ~-6 ~ ~-1 ~4 ~ ~-1 air', 'fill ~-5 ~-1 ~ ~2 ~-1 ~ sand', 'fill ~-4 ~-1 ~-1 ~3 ~-1 ~-1 air', 'setblock ~3 ~-2 ~-1 hopper', 'setblock ~3 ~-3 ~-1 chest', 'setblock ~-5 ~-1 ~-1 water',
                   *row(range(-5, 3), 'X ~ ~ sugar_cane', 'X ~ ~1 stone', 'X ~1 ~1 piston[facing=north]', 'X ~2 ~1 observer[facing=north]', 'X ~1 ~2 stone', 'X ~2 ~2 redstone_wire')],
    'bamboo': ['fill ~-7 ~-1 ~-3 ~7 ~-1 ~3 stone', 'fill ~-5 ~-1 ~ ~2 ~-1 ~ dirt',
               *row(range(-5, 3), 'X ~ ~ bamboo', 'X ~ ~1 stone', 'X ~1 ~1 piston[facing=north]', 'X ~2 ~1 observer[facing=north]', 'X ~1 ~2 stone', 'X ~2 ~2 redstone_wire')],
    # The fruit is seen by an observer and pushed by the piston above it; a hopper cart below takes it.
    'melons and pumpkins': ['fill ~-7 ~-1 ~-3 ~7 ~-1 ~3 stone', 'fill ~-5 ~-1 ~-2 ~5 ~-1 ~-2 water', *row(range(-4, 5, 2), 'X ~-1 ~-1 farmland[moisture=7]', 'X ~-1 ~ dirt', 'X ~ ~1 observer[facing=north]', 'X ~ ~2 stone', f'X ~1 ~2 {CROSS}', 'X ~1 ~1 stone', 'X ~1 ~ piston[facing=down]'),
                            *row((-4, 0, 4), 'X ~ ~-1 melon_stem'), *row((-2, 2), 'X ~ ~-1 pumpkin_stem'), *[l for x in range(-4, 5, 2) for l in cart(x, -2, 0)]],
    # Cacti break by themselves where a block stands beside them.
    'cactus': ['fill ~-7 ~-1 ~-3 ~7 ~-1 ~3 stone', *row(range(-6, 7, 2), 'X ~-1 ~ sand', 'X ~ ~ cactus', 'X ~1 ~1 glass')],
    # Three villagers who see a zombie, over a floor of magma.
    'iron': ['fill ~-9 ~-1 ~-9 ~9 ~-1 ~9 magma_block', 'fill ~-3 ~3 ~-2 ~1 ~7 ~2 glass hollow', 'fill ~-2 ~3 ~-1 ~ ~3 ~1 stone', *[f'setblock ~{x} ~4 ~1 red_bed[part=head,facing=south]' for x in (-2, -1, 0)], *[f'setblock ~{x} ~4 ~ red_bed[part=foot,facing=south]' for x in (-2, -1, 0)],
             'fill ~1 ~3 ~-1 ~3 ~7 ~1 glass hollow', 'setblock ~1 ~5 ~ smooth_stone_slab', *[f'summon villager ~{x} ~5 ~-1 {{PersistenceRequired:1b}}' for x in (-2, -1, 0)], 'summon zombie ~2 ~4 ~ {PersistenceRequired:1b,Silent:1b,equipment:{head:{id:"stone_button",count:1}}}'],
    # Hens over hoppers, their eggs thrown under lava: chicks live, hens are roasted.
    'chickens': ['setblock ~1 ~ ~ chest', 'setblock ~1 ~1 ~ hopper', 'fill ~ ~2 ~-1 ~2 ~4 ~1 glass', 'setblock ~1 ~2 ~ smooth_stone_slab', 'setblock ~1 ~3 ~ lava', 'setblock ~ ~2 ~ dispenser[facing=east]', *CLOCK,
                 'fill ~-2 ~4 ~-1 ~ ~7 ~1 glass', 'fill ~-1 ~5 ~ ~-1 ~6 ~ air', 'setblock ~-1 ~4 ~ hopper[facing=east]', 'setblock ~ ~4 ~ hopper', 'setblock ~ ~3 ~ hopper', 'fill ~-1 ~3 ~-1 ~-1 ~3 ~1 stone', *['summon chicken ~-1 ~5 ~ {PersistenceRequired:1b}'] * 12],
    # A sheep on grass that an observer watches, a dispenser with shears.
    'wool': [l for x, c in ((-6, 0), (-3, 1), (0, 14), (3, 15), (6, 4)) for l in (f'fill ~{x - 1} ~ ~-1 ~{x + 1} ~2 ~1 glass', f'fill ~{x} ~ ~ ~{x} ~1 ~ air', f'setblock ~{x} ~-1 ~-1 observer[facing=south]', f'setblock ~{x} ~-1 ~-2 stone', f'setblock ~{x} ~ ~-2 {CROSS}',
             f'setblock ~{x} ~ ~-1 dispenser[facing=south]{{Items:[{{Slot:0b,id:"shears",count:1,{PAIR}}}]}}', *cart(x, -2, 0), f'setblock ~{x} ~-1 ~ grass_block', f'summon sheep ~{x} ~ ~ {{PersistenceRequired:1b,Color:{c}b}}')],
    # Hives that a dispenser with shears tries all the time.
    'honeycomb': ['fill ~-7 ~8 ~-7 ~7 ~8 ~7 glass', *[f'fill ~{a} ~ ~{b} ~{c} ~7 ~{d} glass' for a, b, c, d in ((-7, -7, 7, -7), (-7, 7, 7, 7), (-7, -7, -7, 7), (7, -7, 7, 7))], *[f'setblock ~{x} ~ ~{z} poppy' for x in range(-6, 7, 2) for z in (3, 5)],
                  *CLOCK, 'setblock ~ ~2 ~ dispenser[facing=east]{Items:[{Slot:0b,id:"shears",count:1,%s}]}' % PAIR, 'setblock ~1 ~2 ~ beehive[facing=south]', *['summon bee ~2 ~2 ~2 {PersistenceRequired:1b}'] * 3],
    # A spawner in a dark room; streams take the zombies to a deep shaft over magma.
    'zombie spawner': ['fill ~-5 ~23 ~-5 ~5 ~29 ~5 stone hollow', 'fill ~-4 ~24 ~-4 ~4 ~24 ~-4 water', 'setblock ~ ~26 ~ spawner{SpawnData:{entity:{id:"zombie"}},Delay:20}', 'fill ~-5 ~-1 ~5 ~5 ~26 ~7 stone', 'fill ~-4 ~ ~6 ~4 ~24 ~6 air', 'fill ~-4 ~24 ~5 ~4 ~25 ~6 air', 'fill ~-4 ~-1 ~6 ~4 ~-1 ~6 magma_block'],
    'spider spawner': ['fill ~-5 ~2 ~-5 ~5 ~8 ~5 stone hollow', 'fill ~-4 ~2 ~-4 ~4 ~2 ~4 magma_block', 'setblock ~ ~5 ~ spawner{SpawnData:{entity:{id:"cave_spider"}},Delay:20}'],
    # A farmer who throws his harvest to somebody he cannot reach: hopper carts are in between.
    'villager wheat': ['fill ~-5 ~-1 ~-5 ~5 ~3 ~5 glass hollow', 'fill ~-4 ~-1 ~-4 ~4 ~-1 ~4 farmland[moisture=7]', 'setblock ~ ~-1 ~ water', 'setblock ~ ~ ~ oak_slab[type=top,waterlogged=true]', 'fill ~-4 ~ ~-4 ~4 ~ ~3 wheat', 'setblock ~4 ~-1 ~4 composter', 'setblock ~3 ~ ~4 air', 'setblock ~4 ~ ~4 air', 'fill ~5 ~ ~4 ~7 ~2 ~4 glass', 'setblock ~5 ~ ~4 hopper', 'setblock ~5 ~1 ~4 air', 'setblock ~6 ~ ~4 stone', 'setblock ~6 ~1 ~4 air',
                       'summon villager ~3 ~ ~3 {PersistenceRequired:1b,VillagerData:{profession:"farmer",level:2,type:"plains"},Xp:20,Inventory:[{id:"wheat_seeds",count:64},{id:"wheat_seeds",count:64}]}', 'summon villager ~6 ~1 ~4 {PersistenceRequired:1b}'],
}


def tower():
    """Two dark floors with streams to a hole in the middle, 24 blocks over magma."""
    out = ['fill ~-9 ~23 ~-9 ~10 ~32 ~10 stone']
    for y in (24, 28):
        out += [f'fill ~-8 ~{y + 1} ~-8 ~9 ~{y + 2} ~9 air', f'fill ~ ~{y} ~-8 ~1 ~{y} ~9 air', f'fill ~-8 ~{y} ~ ~9 ~{y} ~1 air']
    out += ['fill ~ ~23 ~ ~1 ~30 ~1 air']
    for y in (24, 28):
        for a in (f'~ ~{y} ~-8 ~1 ~{y} ~-8', f'~ ~{y} ~9 ~1 ~{y} ~9', f'~-8 ~{y} ~ ~-8 ~{y} ~1', f'~9 ~{y} ~ ~9 ~{y} ~1'): out.append(f'fill {a} water')
    return [f'fill ~-12 ~ ~-12 ~13 ~ ~13 smooth_stone_slab', *out, 'fill ~-1 ~ ~-1 ~2 ~22 ~2 glass outline', 'fill ~ ~ ~ ~1 ~22 ~1 air', 'fill ~ ~-1 ~ ~1 ~-1 ~1 magma_block']


DARK = {
    'mob tower': tower(),
    'gold': ['fill ~-11 ~ ~-3 ~11 ~22 ~3 air', *[f'fill ~-11 ~ ~{z} ~11 ~22 ~{z} obsidian' for z in (-2, 2)], *[f'fill ~-10 ~1 ~{z} ~10 ~21 ~{z} nether_portal[axis=x]' for z in (-2, 2)]],
}
FARMS = STILL if SET == 'still' else DARK
SCENES = [k for k in FARMS for _ in range(EACH) if not os.environ.get('ONLY') or k in os.environ['ONLY'].split(',')]
APART = 32 if SET == 'still' else 512
# Somebody sits in a glass box beside each spawner and every second farm, or 45 blocks from each tower.
SEATS = [(i * APART + 20, G + (26 if 'zombie' in k else 4), 8) for i, k in enumerate(SCENES) if 'spawner' in k or i % 2 == 0] if SET == 'still' else [(i * APART + 48, G, 8) for i in range(len(SCENES))]
# Counted and killed as they come (a slime without splitting).
KILLED = {'zombified_piglin': 'type=zombified_piglin', **{f'slime of size {n}': 'type=slime,nbt={Size:%d}' % n for n in (0, 1, 3)}} if SET == 'dark' else {'iron_golem': 'type=iron_golem'}


def pack(world):
    base = f'{world}/datapacks/farm'
    os.makedirs(f'{base}/data/t/function', exist_ok=True)
    os.makedirs(f'{base}/data/minecraft/tags/function', exist_ok=True)
    open(f'{base}/pack.mcmeta', 'w').write('{"pack": {"description": "", "min_format": 48, "max_format": 1000, "supported_formats": [48, 1000]}}')
    open(f'{base}/data/minecraft/tags/function/tick.json', 'w').write('{"values": ["t:tick"]}')
    reach = 15 if SET == 'still' else 250
    tick = ['execute unless score go go matches 1 run return 0', *[c for n, k in enumerate(KILLED.values()) for c in (f'execute store result score now go if entity @e[{k}]', f'scoreboard players operation K{n} go += now go')], 'execute as @e[type=slime] run data merge entity @s {Size:0,DeathLootTable:"minecraft:empty"}', *[f'kill @e[type={k}]' for k in ('zombified_piglin', 'slime', 'iron_golem')]]
    for i, k in enumerate(SCENES):
        # (What a hopper has not got within 20 ticks counts as lying there.)
        at = f'execute positioned {i * APART + 8} {G} 8'
        tick.append(f'{at} as @e[type=item,tag=!seen,x={i * APART + 8 - reach},dx={reach * 2},y=-70,dy=200,z={8 - reach},dz={reach * 2}] if data entity @s {{Age:40s}} run function t:item{i}')
        lines = ['tag @s add seen', 'data modify storage t: e set value {}', 'data modify storage t: e.id set from entity @s Item.id', 'data modify storage t: e.n set from entity @s Item.count', f'data modify storage t:s{i} came append from storage t: e', 'kill @s']
        open(f'{base}/data/t/function/item{i}.mcfunction', 'w').write('\n'.join(lines) + '\n')
        open(f'{base}/data/t/function/build{i}.mcfunction', 'w').write('\n'.join(FARMS[k]) + '\n')
    if AWAY:
        tick += ['scoreboard players add clock go 1', *[f'execute if score clock go matches {AWAY * back} run tp P{n} {x}.5 {y} {z + 5000 * (2 - back)}.5' for back in (1, 2) for n, (x, y, z) in enumerate(SEATS)],
                 f'execute if score clock go matches {AWAY * 2}.. run scoreboard players set clock go 0']
    open(f'{base}/data/t/function/tick.mcfunction', 'w').write('\n'.join(tick) + '\n')


def run(kind, folder, where, out):
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(f'{folder}/world')
    pack(f'{folder}/world')
    s = ws.Server(kind, folder, where, 'flat', 'false', far=5 if SET == 'still' else 10)
    s.cmd('tick unfreeze')
    s.cmd('scoreboard objectives add go dummy')
    for c in ('gamerule respawn_radius 0', f'gamerule spawn_mobs {"false" if SET == "still" else "true"}', 'gamerule advance_weather false', 'weather clear', 'time set noon', 'difficulty hard', f'gamerule advance_time {"true" if SET == "still" else "false"}', f'gamerule random_tick_speed {os.environ.get("SPEED", 30 if SET == "still" else 3)}'): s.cmd(c)
    sitters = []
    for n, (x, y, z) in enumerate(SEATS):
        with ws.JOIN:
            ws.javabot.setup('127.0.0.1', ws.PORTS[kind][0], '/tmp/farms', {})
            w = Sitter(f'P{n}', {})
            while not (w.pos and w.id): time.sleep(0.02)
        sitters.append(w)
        s.cmd(f'gamemode creative P{n}')
        s.cmd(f'tp P{n} {x}.5 {y} {z}.5')
    if SET == 'still': s.cmd(f'forceload add -16 -16 {len(SCENES) * APART + 16} 32')
    for i in range(len(SCENES)):
        while 'passed' not in s.cmd(f'execute if loaded {i * APART + 8} {G} 8'): time.sleep(0.1)
    for x, y, z in SEATS: s.cmd(f'fill {x - 1} {y - 1} {z - 1} {x + 1} {y + 2} {z + 1} glass hollow')
    s.cmd('tick freeze')
    for i in range(len(SCENES)):
        s.cmd(f'execute positioned {i * APART + 8}.5 {G}.0 8.5 run function t:build{i}')
    time.sleep(3)
    s.cmd('scoreboard players set go go 1')
    s.cmd('tick unfreeze')
    now = lambda: int(re.search(r'is (\d+)', s.cmd('time query gametime'))[1])
    began, start = time.time(), now()
    if AWAY:
        s.cmd('forceload remove all')
        s.cmd('tick rate 100')
    else: s.cmd(f'tick sprint {TICKS}')
    while now() < start + TICKS:
        time.sleep(0.5)
        if s.run.poll() is not None: sys.exit(f'{kind} stopped')
    print(kind, 'took', round(time.time() - began), 's', flush=True)
    if AWAY:
        while 'has 0 ' not in s.cmd('scoreboard players get clock go'): time.sleep(0.005)
        s.cmd('scoreboard players set go go 0')
        s.cmd(f'forceload add -16 -16 {len(SCENES) * APART + 16} 32')
        for i in range(len(SCENES)):
            while 'passed' not in s.cmd(f'execute if loaded {i * APART + 8} {G} 8'): time.sleep(0.1)
    s.cmd('tick freeze')
    for i, k in enumerate(SCENES):
        o = out.setdefault(k, collections.Counter())
        for e in re.findall(r'\{[^{}]*\}', s.cmd(f'data get storage t:s{i} came')):
            ident, n = re.search(r'id: "([\w:]+)"', e), re.search(r'\bn: (\d+)', e)
            if ident: o['came: ' + ident[1].replace('minecraft:', '')] += int(n[1]) if n else 1
        x = i * APART + 8
        box = f'x={x - 15},dx=30,y=-70,dy=200,z=-7,dz=30'
        held = [s.cmd(f'data get entity @n[type=hopper_minecart,x={x + dx},y=-62,z=8,distance=..1.5] Items') for dx in range(-6, 7)] if k in ('wool', 'melons and pumpkins') else [s.cmd(f'data get block {x + a} {G + b} {8 + c} Items') for a, b, c in ((3, -3, -1), (3, -2, -1), (1, 0, 0), (1, 1, 0), (5, 0, 4))]
        for said in held:
            for ident, n in re.findall(r'id: "minecraft:(\w+)", (?:[^{}]*?)count: (\d+)', said) + [(b, a) for a, b in re.findall(r'count: (\d+), (?:[^{}]*?)id: "minecraft:(\w+)"', said)]: o['held: ' + ident] += int(n)
        for kinds in re.findall(r'\b(\w+)\b', os.environ.get('MOBS', 'villager zombie iron_golem chicken sheep bee cave_spider spider skeleton creeper enderman slime witch zombified_piglin')):
            m = re.search(r'Count: (\d+)', s.cmd(f'execute if entity @e[type={kinds},{box}]'))
            if m: o['left: ' + kinds] += int(m[1])
    for n, k in enumerate(KILLED):
        m = re.search(r'has (-?\d+)', s.cmd(f'scoreboard players get K{n} go'))
        out.setdefault('everywhere', collections.Counter())[k] = int(m[1]) if m else 0
    if os.environ.get('PEEK'):
        for c in os.environ['PEEK'].split(';'): time.sleep(0.15) if c == 'wait' else print(kind, c, s.cmd(c)[:600])
    for w in sitters: w.open = False
    s.stop()


def main():
    work, vanilla, flint = sys.argv[1:4]
    a, b = {}, {}
    jobs = [threading.Thread(target=run, args=j) for j in (('vanilla', f'{work}/vanilla', vanilla, a), ('flint', f'{work}/flint', flint, b))]
    for j in jobs: j.start()
    for j in jobs: j.join()
    for k in a:
        print(k)
        for what in sorted(a[k].keys() | b[k].keys()):
            u, v = a[k][what], b[k][what]
            print(f'  {"*" if abs(u - v) > 3 * math.sqrt(u + v) else " "} {what:32} {u:6} {v:6}')


if __name__ == '__main__':
    main()
