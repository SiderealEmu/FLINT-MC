#!/usr/bin/env python3
"""Players who leave their line in the water for a long time: does the fish bite as often as in vanilla?

  long_fishing.py WORK_DIR VANILLA_DIR FLINT_BINARY [TICKS]

Pools under the open sky, under a roof, with Lure I to III, with a current, too small, in the sun and in the rain, two
of each. A bite is seen by the bobber going down all at once. Told is the number of bites, the mean wait between them and
its spread, and how high the bobber floats; * marks what is far apart.
"""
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
ws.PORTS.update({'vanilla': (29520, 29521), 'flint': (29522, 29523)})
G, APART, EACH = -60, 48, 2
POOLS = [('open sky', 0), ('roof', 0), ('Lure I', 1), ('Lure II', 2), ('Lure III', 3), ('Lure III, roof', 3), ('current', 0), ('one block', 0), ('kelp', 0)]
ONLY = os.environ.get('ONLY')
SCENES = [p for p in POOLS for _ in range(EACH * len(POOLS) if ONLY else EACH) if ONLY in (None, p[0])]


def pack(world):
    base = f'{world}/datapacks/fishing'
    os.makedirs(f'{base}/data/t/function', exist_ok=True)
    os.makedirs(f'{base}/data/minecraft/tags/function', exist_ok=True)
    open(f'{base}/pack.mcmeta', 'w').write('{"pack": {"description": "", "min_format": 48, "max_format": 1000, "supported_formats": [48, 1000]}}')
    open(f'{base}/data/minecraft/tags/function/tick.json', 'w').write('{"values": ["t:tick"]}')
    s = 'scoreboard players'
    tick = ['execute unless score go go matches 1 run return 0', f'{s} add now go 1']
    for i in range(len(SCENES)): tick.append(f'execute positioned {i * APART} {G} 0 as @e[type=fishing_bobber,distance=..20] run function t:at{i}')
    for i in range(len(SCENES)):
        open(f'{base}/data/t/function/at{i}.mcfunction', 'w').write('\n'.join([
            'execute store result score @s vy run data get entity @s Motion[1] 1000', 'execute store result score @s y run data get entity @s Pos[1] 1000',
            # (How high it floats is asked while no fish pulls at it.)
            f'{s} add S{i} seen 1', f'{s} remove @s rest 1', f'execute unless score @s rest matches -40.. run {s} operation S{i} high += @s y', f'execute unless score @s rest matches -40.. run {s} add S{i} calm 1',
            f'execute if score @s vy matches ..-180 unless score @s rest matches 1.. run function t:bite{i}']) + '\n')
        open(f'{base}/data/t/function/bite{i}.mcfunction', 'w').write(f'{s} set @s rest 45\ndata modify storage t:s{i} at append value 0\nexecute store result storage t:s{i} at[-1] int 1 run {s} get now go\n')
    open(f'{base}/data/t/function/tick.mcfunction', 'w').write('\n'.join(tick) + '\n')


def run(kind, folder, where, out):
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(f'{folder}/world')
    pack(f'{folder}/world')
    s = ws.Server(kind, folder, where, 'flat', 'false', far=5)
    s.cmd('tick unfreeze')
    for o in ('go', 'vy', 'y', 'rest', 'seen', 'calm', 'high'): s.cmd(f'scoreboard objectives add {o} dummy')
    for c in ('gamerule respawn_radius 0', 'gamerule random_tick_speed 0', 'gamerule advance_time false', 'gamerule advance_weather false', 'time set 6000', 'weather clear'): s.cmd(c)
    who = []
    with ws.JOIN:
        ws.javabot.setup('127.0.0.1', ws.PORTS[kind][0], '/tmp/days', {})
        for i in range(len(SCENES)):
            w = Sitter(f'P{i}', {})
            who.append(w)
            while not (w.pos and w.id): time.sleep(0.02)
            s.cmd(f'gamemode creative P{i}')
            s.cmd(f'tp P{i} {i * APART} {G} 0 0 20')
    for i, (name, lure) in enumerate(SCENES):
        x = i * APART
        while 'passed' not in s.cmd(f'execute if loaded {x} {G} 14'): time.sleep(0.1)
        s.cmd(f'fill {x - 7} {G} 1 {x + 7} {G + 2} 14 stone')
        w = 0 if name == 'one block' else 5
        s.cmd(f'fill {x - w} {G} {6 - w + 1} {x + w} {G + 2} {7 + w} {"air" if name == "current" else "water"}')
        if name == 'one block': s.cmd(f'fill {x} {G} 2 {x} {G + 2} 13 water')
        if name == 'kelp': s.cmd(f'fill {x - 5} {G} 2 {x + 5} {G + 1} 12 kelp_plant')
        if name == 'current': s.cmd(f'fill {x - 5} {G} 2 {x + 5} {G + 2} 2 water')
        s.cmd(f'fill {x - 1} {G} 0 {x + 1} {G + 3} 0 stone')
        if 'roof' in name: s.cmd(f'fill {x - 7} {G + 8} -2 {x + 7} {G + 8} 14 stone')
        s.cmd(f'tp P{i} {x} {G + 4} 0 0 20')
        s.cmd(f'item replace entity P{i} weapon.mainhand with fishing_rod' + (f'[enchantments={{lure:{lure}}}]' if lure else ''))
        s.cmd(f'gamemode adventure P{i}')
    time.sleep(4)
    for w in who: w.use_item(0, 20)
    time.sleep(4)
    print(kind, 'bobbers', re.findall(r'\d+', s.cmd('execute if entity @e[type=fishing_bobber]')), flush=True)
    s.cmd('scoreboard players set go go 1')
    now = lambda: int(re.search(r'is (\d+)', s.cmd('time query gametime'))[1])
    begin = time.time()
    for wet in range(2):
        s.cmd('tick freeze')
        for i in range(len(SCENES)):
            s.cmd(f'data modify storage t:s{i} at set value []')
            for o in ('seen', 'calm', 'high'): s.cmd(f'scoreboard players set S{i} {o} 0')
        if wet: s.cmd('weather rain')
        s.cmd('tick unfreeze')
        start = now()
        for step in range(1, 9):
            # (In steps: the numbers added up would not fit any more, and a client has to be heard from.)
            s.cmd(f'tick sprint {TICKS // 16}')
            while now() < start + TICKS // 16 * step:
                time.sleep(0.2)
                if s.run.poll() is not None: sys.exit(f'{kind} stopped')
        for i, (name, _) in enumerate(SCENES):
            at = [int(v) for v in re.findall(r'-?\d+', s.cmd(f'data get storage t:s{i} at').split('contents:')[-1])]
            got = {k: int(v) for k, v in re.findall(r'\[?(seen|calm|high)\]?: (-?\d+)', s.cmd(f'scoreboard players list S{i}'))}
            o = out.setdefault((name, wet), [[], 0, 0, 0, 0])
            o[0] += [b - a for a, b in zip(at, at[1:])]
            o[1] += len(at)
            o[2] += got.get('seen', 0)
            o[3] += got.get('high', 0)
            o[4] += got.get('calm', 0)
    print(kind, 'took', round(time.time() - begin), 's', flush=True)
    for w in who: w.open = False
    s.stop()


def main():
    work, vanilla, flint = sys.argv[1:4]
    a, b = {}, {}
    jobs = [threading.Thread(target=run, args=j) for j in (('vanilla', f'{work}/vanilla', vanilla, a), ('flint', f'{work}/flint', flint, b))]
    for j in jobs: j.start()
    for j in jobs: j.join()

    def told(o):
        n, m = len(o[0]), sum(o[0]) / max(len(o[0]), 1)
        sd = math.sqrt(sum((v - m) ** 2 for v in o[0]) / max(n - 1, 1))
        return n, m, sd, o[1], o[2], o[3] / 1000 / max(o[4], 1)
    print(f'{"":25} {"bites":>13} {"wait":>15} {"spread":>13} {"ticks seen":>15} {"height":>17}')
    for (name, wet) in sorted(a, key=lambda k: (k[1], [p[0] for p in POOLS].index(k[0]))):
        u, v = told(a[name, wet]), told(b[name, wet])
        far = abs(u[1] - v[1]) > 3 * math.sqrt(u[2] ** 2 / max(u[0], 1) + v[2] ** 2 / max(v[0], 1)) or abs(u[5] - v[5]) > 0.02 or abs(u[4] - v[4]) > 100
        print(f'{"*" if far else " "} {name + (", rain" if wet else ""):23} {u[3]:6}/{v[3]:<6} {u[1]:7.1f}/{v[1]:<7.1f} {u[2]:6.1f}/{v[2]:<6.1f} {u[4]:7}/{v[4]:<7} {u[5]:8.3f}/{v[5]:<8.3f}')


if __name__ == '__main__':
    main()
