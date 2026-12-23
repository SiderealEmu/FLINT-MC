#!/usr/bin/env python3
"""Withers hunt, shoot, break walls and heal for a long time: do they do it as in vanilla?

  wither_fights.py WORK_DIR VANILLA_DIR FLINT_BINARY [TICKS]

Like dragon_fights.py: each scene has a wither and a player who holds still, a function counts every tick what goes on.
Told is each scene's numbers on both servers, * marks what is far apart. 12000 ticks (the default) take a minute or two.
SAME='in the rock' plays one scene eight times, for those that go one way or another by chance.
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

TICKS = int(sys.argv[4]) if len(sys.argv) > 4 else 12000
ws.PORTS.update({'vanilla': (29504, 29505), 'flint': (29506, 29507)})
G, APART, BLOW = -60, 320, 60
HERD = '{NoAI:1b,PersistenceRequired:1b,Tags:["herd"],attributes:[{id:"max_health",base:1024}],Health:1024f}'
# Name: is the player hunted, the wither's health at first, how hard it is hit each 3 seconds, what stands around.
SCENES = {
    'left alone': (False, 300, 0, None), 'hunting': (True, 300, 0, None), 'hunting, hit': (True, 300, 12, None), 'half dead': (True, 140, 0, None),
    'half dead, hit': (True, 140, 12, None), 'player behind walls': (True, 300, 12, 'walls'), 'half dead, walls': (True, 140, 0, 'walls'),
    'a herd': (False, 300, 0, 'herd'), 'in the rock': (True, 300, 12, 'rock'),
}
if os.environ.get('SAME'): SCENES = {f"{os.environ['SAME']} {i}": SCENES[os.environ['SAME']] for i in range(8)}
NUMBERS = ['y', 'far', 'fast', 'health', 'hits', 'withered', 'skulls', 'blue', 'flying']


def pack(world):
    base = f'{world}/datapacks/withers'
    os.makedirs(f'{base}/data/w/function', exist_ok=True)
    os.makedirs(f'{base}/data/minecraft/tags/function', exist_ok=True)
    json.dump({'pack': {'description': '', 'min_format': 48, 'max_format': 1000, 'supported_formats': [48, 1000]}}, open(f'{base}/pack.mcmeta', 'w'))
    json.dump({'values': ['w:tick']}, open(f'{base}/data/minecraft/tags/function/tick.json', 'w'))
    s = 'scoreboard players'
    tick, files = [], {}
    for i, (_, first, blow, _) in enumerate(SCENES.values()):
        me = f'@e[type=wither,tag=w{i}]'
        tick += [f'execute as {me} at @s run function w:one{i}',
                 f'execute if entity @a[name=P{i},nbt={{active_effects:[{{id:"minecraft:wither"}}]}}] run {s} add {me} withered 1',
                 f'execute positioned {i * APART} {G} 0 as @e[type=wither_skull,distance=..150] run {s} add {me} flying 1',
                 f'execute positioned {i * APART} {G} 0 as @e[type=wither_skull,distance=..150,tag=!old,nbt={{dangerous:1b}}] run {s} add {me} blue 1',
                 f'execute positioned {i * APART} {G} 0 as @e[type=wither_skull,distance=..150,tag=!old] run {s} add {me} skulls 1']
        one = [*(f'execute store result score @s {c} run data get entity @s Pos[{k}] 10' for k, c in enumerate(('x', 'yy', 'z'))),
               'execute store result score @s hp run data get entity @s Health', f'{s} operation @s y += @s yy', f'{s} operation @s health += @s hp', f'{s} add @s ticks 1',
               f'{s} operation @s ox -= @s x', f'{s} operation @s oz -= @s z', f'{s} operation @s ox *= @s ox', f'{s} operation @s oz *= @s oz',
               f'{s} operation @s fast += @s ox', f'{s} operation @s fast += @s oz', f'{s} operation @s ox = @s x', f'{s} operation @s oz = @s z',
               *(f'execute unless entity @a[name=P{i},distance=..{r}] run {s} add @s far 2' for r in range(1, 60, 2))]
        if blow:
            one += [f'{s} add @s since 1', f'execute if score @s since matches ..{BLOW - 1} run return 0', f'{s} set @s since 0',
                    f'execute if score @s hp matches ..{40 if first < 150 else 170} run data modify entity @s Health set value {first}f', f'damage @s {blow} minecraft:player_attack by P{i}']
        files[f'one{i}'] = one
    tick.append('tag @e[type=wither_skull] add old')
    for n, lines in {'tick': tick, **files}.items(): open(f'{base}/data/w/function/{n}.mcfunction', 'w').write('\n'.join(lines) + '\n')


def run(kind, folder, where, out):
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(f'{folder}/world')
    pack(f'{folder}/world')
    s = ws.Server(kind, folder, where, 'flat', 'false', far=8)
    s.cmd('tick unfreeze')
    for o in ('ticks', 'x', 'yy', 'z', 'hp', 'ox', 'oz', 'since', *(n for n in NUMBERS if n != 'hits')): s.cmd(f'scoreboard objectives add {o} dummy')
    s.cmd('scoreboard objectives add hits minecraft.custom:minecraft.damage_resisted')
    for c in ('gamerule respawn_radius 0', 'gamerule spawn_mobs false', 'gamerule random_tick_speed 0', 'gamerule mob_griefing true', 'gamerule block_drops false', 'difficulty normal'): s.cmd(c)
    who = []
    with ws.JOIN:
        ws.javabot.setup('127.0.0.1', ws.PORTS[kind][0], '/tmp/days', {})
        for i in range(len(SCENES)):
            w = Sitter(f'P{i}', {})
            who.append(w)
            while not (w.pos and w.id): time.sleep(0.02)
            s.cmd(f'gamemode creative P{i}')
            s.cmd(f'tp P{i} {i * APART} {G} 0')
    s.cmd('tick freeze')
    walls = {}
    for i, (hunted, first, blow, around) in enumerate(SCENES.values()):
        x = i * APART
        while 'passed' not in s.cmd(f'execute if loaded {x + 40} {G} 40') or 'passed' not in s.cmd(f'execute if loaded {x - 40} {G} -40'): time.sleep(0.1)
        s.cmd(f'fill {x - 40} {G - 1} -40 {x + 40} {G - 1} 40 bedrock')
        if around == 'walls':
            s.cmd(f'fill {x - 4} {G} -4 {x + 4} {G + 6} 4 stone hollow')
            walls[i] = f'{x - 4} {G} -4 {x + 4} {G + 6} 4'
        elif around == 'rock':
            s.cmd(f'fill {x - 15} {G} -15 {x + 15} {G + 24} 15 stone')
            s.cmd(f'fill {x} {G} 0 {x} {G + 1} 0 air')
            walls[i] = f'{x - 15} {G} -15 {x + 15} {G + 24} 15'
        elif around == 'herd':
            for k in range(8): s.cmd(f'summon cow {x + 12 * math.cos(k * math.pi / 4):.2f} {G} {12 * math.sin(k * math.pi / 4):.2f} {HERD}')
        if hunted:
            s.cmd(f'effect give P{i} resistance infinite 4 true')
            s.cmd(f'gamemode survival P{i}')
        s.cmd(f'summon wither {x + 8} {G + 8} 5 {{Health:{first}f,Tags:["w{i}"]}}')
    s.cmd('scoreboard players reset * hits')
    s.cmd('tick unfreeze')
    now = lambda: int(re.search(r'is (\d+)', s.cmd('time query gametime'))[1])
    start, began = now(), time.time()
    s.cmd(f'tick sprint {TICKS}')
    while now() < start + TICKS:
        time.sleep(0.5)
        if s.run.poll() is not None: sys.exit(f'{kind} stopped')
    print(kind, 'took', round(time.time() - began), 's', flush=True)
    s.cmd('tick freeze')

    def score(name, o):
        m = re.search(r' has (-?\d+) ', s.cmd(f'scoreboard players get {name} {o}'))
        return int(m[1]) if m else 0
    for i, name in enumerate(SCENES):
        w = f'@e[type=wither,tag=w{i},limit=1]'
        n = max(score(w, 'ticks'), 1)
        r = {'ticks (times)': n}
        for o in NUMBERS: r[o + ' (times)' * (o in ('skulls', 'blue'))] = score(f'P{i}' if o == 'hits' else w, o) / (1 if o in ('skulls', 'blue') else n)
        r['fast'], r['y'] = math.sqrt(r['fast']) * 2, r['y'] / 10 - G
        if i in walls:
            said = re.search(r'(\d+) block', s.cmd(f'fill {walls[i]} air replace stone'))
            r['stone left'] = int(said[1]) if said else 0
        if name == 'a herd': r['herd health'] = sum(float(v) for v in re.findall(r'data: ([\d.]+)f', s.cmd('execute as @e[tag=herd] run data get entity @s Health')))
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
    if os.environ.get('SAME'):
        for d in (a, b): d['all'] = {k: sum(r[k] for r in d.values()) / len(d) for k in list(d.values())[0]}
    for name in a:
        print(name)
        for k in a[name]:
            u, v = a[name][k], b[name][k]
            if not (u or v): continue
            if 'times' in k: far = abs(u - v) > 3 * math.sqrt(u + v)
            else: far = abs(u - v) > 0.2 * max(abs(u), abs(v)) and max(abs(u), abs(v)) > 0.02
            print(f'  {"*" if far else " "} {k:16} {u:10.4g} {v:10.4g}')


if __name__ == '__main__':
    main()
