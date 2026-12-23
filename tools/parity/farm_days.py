#!/usr/bin/env python3
"""Pens of animals and those who work, left alone for days: do they make as much of everything as in vanilla?

  farm_days.py WORK_DIR VANILLA_DIR FLINT_BINARY [TICKS]

Each kind of pen stands there several times. Items are counted and taken away as they come (but where somebody picks them
up). Told is what each kind of pen made and what is left in it, * marks what is far apart.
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
ws.PORTS.update({'vanilla': (29530, 29531), 'flint': (29532, 29533)})
G, APART, EACH = -60, 32, int(os.environ.get('EACH', 3))


def many(n, what, nbt='', spread=4):
    """n of them on a ring around the middle."""
    return [f'summon {what} ~{round(spread * math.cos(2 * math.pi * i / n), 2)} ~ ~{round(spread * math.sin(2 * math.pi * i / n), 2)} {{PersistenceRequired:1b{"," if nbt else ""}{nbt}}}' for i in range(n)]


def spots(block, step=2, r=5, y='~'):
    return [f'setblock ~{x} {y} ~{z} {block}' for x in range(-r, r + 1, step) for z in range(-r, r + 1, step)]


# What stands in it, what of it is counted at the end (blocks and entities), and whether things on the ground are left there.
PENS = {
    'bees': (['setblock ~-3 ~2 ~ bee_nest[facing=south]', 'setblock ~3 ~2 ~ beehive[facing=south]', 'fill ~-3 ~ ~ ~-3 ~1 ~ oak_log', 'fill ~3 ~ ~ ~3 ~1 ~ oak_log', 'fill ~-5 ~-1 ~3 ~5 ~-1 ~5 farmland[moisture=7]',
              'fill ~-5 ~ ~3 ~5 ~ ~5 wheat', *spots('poppy', 3, 6), *many(6, 'bee', spread=2)], ['honey', 'wheat'], False),
    'sheep': ([*many(6, 'sheep', 'Sheared:1b,Color:3b')], ['dirt', 'wool'], False),
    'chickens': (many(8, 'chicken', 'EggLayTime:1000'), [], False),
    'turtle eggs': (['fill ~-6 ~-1 ~-6 ~6 ~-1 ~6 sand', *spots('turtle_egg[eggs=4]')], ['turtle_egg'], False),
    'sniffers': ([*many(3, 'sniffer')], [], False),
    'armadillos': (many(8, 'armadillo', 'scute_time:2000'), [], False),
    'cows': (many(8, 'cow', 'InLove:600', 2), ['young'], False),
    'farmers': (['fill ~-6 ~-1 ~-6 ~6 ~-1 ~6 farmland[moisture=7]', 'setblock ~ ~-1 ~ water', 'fill ~-6 ~ ~-6 ~6 ~ ~6 wheat[age=7] replace air', 'setblock ~ ~ ~ composter', 'setblock ~4 ~ ~4 composter', *[f'setblock ~{x} ~ ~-6 red_bed[part={p},facing=west]' for x, p in ((-6, 'head'), (-5, 'foot'), (-3, 'head'), (-2, 'foot'), (1, 'head'), (2, 'foot'), (4, 'head'), (5, 'foot'))],
                 *many(2, 'villager', 'VillagerData:{profession:"farmer",level:2,type:"plains"},Xp:20', 3)], ['wheat', 'young', 'villager'], True),
    'foxes': ([*spots('sweet_berry_bush[age=3]', 3), *many(4, 'fox', spread=2)], ['sweet_berry_bush'], True),
    'rabbits': (['fill ~-6 ~-1 ~-3 ~6 ~-1 ~3 farmland[moisture=7]', 'fill ~-6 ~ ~-3 ~6 ~ ~3 carrots[age=7]', *many(5, 'rabbit', 'MoreCarrotTicks:0', 5)], ['carrots'], False),
    'dried ghasts': ([f'setblock ~{x} ~ ~{z} dried_ghast[waterlogged=true]' for x in (-4, 0, 4) for z in (-4, 0, 4)], ['happy_ghast'], False),
    'frogspawn': (['fill ~-6 ~-1 ~-6 ~6 ~-1 ~6 water', 'fill ~-6 ~-2 ~-6 ~6 ~-2 ~6 stone', *[f'setblock ~{x} ~ ~{z} frogspawn' for x in (-4, 0, 4) for z in (-4, 0, 4)]], ['tadpole', 'frog'], False),
    'endermen': ([*spots('dandelion', 3), *many(4, 'enderman', spread=3)], ['dandelion', 'grass_block'], False),
    'copper golems': (['setblock ~-3 ~ ~ copper_chest{Items:[%s]}' % ','.join(f'{{Slot:{i}b,id:"{("dirt", "stone", "oak_log")[i % 3]}",count:64}}' for i in range(27)), *[f'setblock ~3 ~ ~{z} chest{{Items:[{{Slot:0b,id:"{i}",count:1}}]}}' for z, i in ((-4, 'dirt'), (0, 'stone'), (4, 'oak_log'))],
                       *many(2, 'copper_golem', spread=2)], ['chests'], False),
    'snow golems': (many(4, 'snow_golem', spread=3), ['snow'], False),
    'goats': ([*many(6, 'goat'), *[f'setblock ~{x} ~ ~{z} stone' for x in (-5, 5) for z in (-5, 0, 5)]], [], False),
    'pandas': (many(6, 'panda', 'Age:-9000000,MainGene:"weak",HiddenGene:"weak"'), [], False),
    'parrots and cats': ([*many(3, 'parrot'), *many(3, 'cat', spread=2)], ['parrot', 'cat'], False),
    'mooshrooms': (['fill ~-6 ~-1 ~-6 ~6 ~-1 ~6 mycelium', 'fill ~-6 ~-1 ~-6 ~ ~-1 ~6 dirt', *many(3, 'mooshroom')], ['mycelium'], False),
    'silverfish': (['fill ~-6 ~ ~-6 ~6 ~ ~6 stone', 'fill ~-3 ~ ~-3 ~3 ~ ~3 air', *many(6, 'silverfish', spread=2)], ['silverfish', 'infested_stone'], False),
    'squid pool': (['fill ~-6 ~-2 ~-6 ~6 ~3 ~6 water', 'fill ~-6 ~-3 ~-6 ~6 ~-3 ~6 stone', *many(3, 'axolotl', spread=2), *many(12, 'cod')], ['cod', 'axolotl'], False),
}
SCENES = [k for k in PENS for _ in range(EACH) if not os.environ.get('ONLY') or k in os.environ['ONLY'].split(',')]


def count(what):
    """Commands that add up a number for one pen into #n: blocks of a kind (with their age) or entities."""
    ages = {'wheat': 8, 'carrots': 8, 'sweet_berry_bush': 4, 'turtle_egg': 0, 'snow': 0, 'dirt': 0, 'grass_block': 0, 'dandelion': 0, 'mycelium': 0, 'infested_stone': 0}
    if what in ages:
        # (`fill .. replace` counts them and changes nothing that matters any more.)
        out = []
        for age in range(ages[what] or 1):
            state = f'{what}[age={age}]' if ages[what] else what
            out.append((f'{what}{f" age {age}" if ages[what] else ""}', f'fill ~-6 ~-1 ~-6 ~6 ~1 ~6 bedrock replace {state}'))
        return out
    if what == 'wool': return [('with wool', 'execute if entity @e[type=sheep,distance=..14,nbt={Sheared:0b}]')]
    if what == 'young': return [('grown', 'execute if entity @e[type=!item,type=!player,distance=..14,nbt={Age:0}]'), ('all', 'execute if entity @e[type=!item,type=!player,distance=..14]')]
    if what == 'honey': return [('honey', None)]
    if what == 'chests': return [('sorted', None)]
    return [(what, f'execute if entity @e[type={what},distance=..14]')]


def pack(world):
    base = f'{world}/datapacks/farm'
    os.makedirs(f'{base}/data/t/function', exist_ok=True)
    os.makedirs(f'{base}/data/minecraft/tags/function', exist_ok=True)
    open(f'{base}/pack.mcmeta', 'w').write('{"pack": {"description": "", "min_format": 48, "max_format": 1000, "supported_formats": [48, 1000]}}')
    open(f'{base}/data/minecraft/tags/function/tick.json', 'w').write('{"values": ["t:tick"]}')
    tick = ['execute unless score go go matches 1 run return 0']
    for i, k in enumerate(SCENES):
        at = f'execute positioned {i * APART + 8} {G} 8'
        tick.append(f'{at} as @e[type=item,tag=!seen,distance=..14] run function t:item{i}')
        if k == 'bees':
            for x in (-3, 3): tick += [f'{at} if block ~{x} ~2 ~ #beehives[honey_level=5] run scoreboard players add S{i} full 1', f'{at} if block ~{x} ~2 ~ bee_nest[honey_level=5] run setblock ~{x} ~2 ~ bee_nest[facing=south,honey_level=0]{{bees:[]}}' if x < 0 else f'{at} if block ~{x} ~2 ~ beehive[honey_level=5] run setblock ~{x} ~2 ~ beehive[facing=south,honey_level=0]{{bees:[]}}']
        lines = ['tag @s add seen', 'data modify storage t: e set value {}', 'data modify storage t: e.id set from entity @s Item.id', 'data modify storage t: e.n set from entity @s Item.count', f'data modify storage t:s{i} came append from storage t: e']
        open(f'{base}/data/t/function/item{i}.mcfunction', 'w').write('\n'.join(lines + ([] if PENS[k][2] else ['kill @s'])) + '\n')
        x = i * APART + 8
        floor = 'grass_block'
        build = [f'fill ~-8 ~-3 ~-8 ~8 ~8 ~8 stone hollow', f'fill ~-7 ~8 ~-7 ~7 ~8 ~7 glass', f'fill ~-7 ~-2 ~-7 ~7 ~-2 ~7 dirt', f'fill ~-7 ~-1 ~-7 ~7 ~-1 ~7 {floor}', 'fill ~-7 ~ ~-7 ~7 ~7 ~7 air', *PENS[k][0]]
        open(f'{base}/data/t/function/build{i}.mcfunction', 'w').write('\n'.join(build) + '\n')
    open(f'{base}/data/t/function/tick.mcfunction', 'w').write('\n'.join(tick) + '\n')


def run(kind, folder, where, out):
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(f'{folder}/world')
    pack(f'{folder}/world')
    s = ws.Server(kind, folder, where, 'flat', 'false', far=3)
    s.cmd('tick unfreeze')
    for o in ('go', 'full'): s.cmd(f'scoreboard objectives add {o} dummy')
    for c in ('gamerule respawn_radius 0', 'gamerule spawn_mobs false', 'gamerule advance_weather false', 'weather clear', 'time set 0', 'difficulty normal'): s.cmd(c)
    with ws.JOIN:
        ws.javabot.setup('127.0.0.1', ws.PORTS[kind][0], '/tmp/days', {})
        w = Sitter('P0', {})
        while not (w.pos and w.id): time.sleep(0.02)
    s.cmd('gamemode spectator P0')
    s.cmd('tp P0 0 100 -300')
    for i in range(len(SCENES)): s.cmd(f'forceload add {i * APART - 8} -8 {i * APART + 24} 24')
    for i in range(len(SCENES)):
        while 'passed' not in s.cmd(f'execute if loaded {i * APART + 8} {G} 8'): time.sleep(0.1)
    s.cmd('tick freeze')
    for i in range(len(SCENES)): s.cmd(f'execute positioned {i * APART + 8}.0 {G}.0 8.0 run function t:build{i}')
    s.cmd('scoreboard players set go go 1')
    s.cmd('tick unfreeze')
    now = lambda: int(re.search(r'is (\d+)', s.cmd('time query gametime'))[1])
    began, start = time.time(), now()
    s.cmd(f'tick sprint {TICKS}')
    while now() < start + TICKS:
        time.sleep(0.5)
        if s.run.poll() is not None: sys.exit(f'{kind} stopped')
    print(kind, 'took', round(time.time() - began), 's', flush=True)
    s.cmd('tick freeze')
    for i, k in enumerate(SCENES):
        o = out.setdefault(k, collections.Counter())
        said = s.cmd(f'data get storage t:s{i} came')
        for e in re.findall(r'\{[^{}]*\}', said):
            ident, n = re.search(r'id: "([\w:]+)"', e), re.search(r'\bn: (\d+)', e)
            if ident: o['came: ' + ident[1].replace('minecraft:', '')] += int(n[1]) if n else 1
        at = f'execute positioned {i * APART + 8}.0 {G}.0 8.0 run '
        for what in PENS[k][1]:
            for name, c in count(what):
                if name == 'honey':
                    m = re.search(r'has (-?\d+)', s.cmd(f'scoreboard players get S{i} full'))
                    o['nests filled'] += int(m[1]) if m else 0
                elif name == 'sorted':
                    for z in (-4, 0, 4): o['sorted'] += sum(int(v) for v in re.findall(r'count: (\d+)', s.cmd(f'data get block {i * APART + 11} {G} {8 + z} Items')))
                else:
                    m = re.search(r'(?:Count: |filled )(\d+)', s.cmd(at + c))
                    o['left: ' + name] += int(m[1]) if m else 0
    w.open = False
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
