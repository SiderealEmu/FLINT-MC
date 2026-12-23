#!/usr/bin/env python3
"""Where the mobs of a night stand around a player, and of which kinds they are, on vanilla and on Flint.

  mob_rings.py WORK_DIR VANILLA_DIR FLINT_BINARY [VIEW] [SIMULATION] [ROUNDS] [X_OF_MORE_PLAYERS...]

A flat land at midnight, looked at every 1,500 ticks. MOVE=0.3: the first player goes so many blocks east each tick. Told are the means, and the first numbers they come from.
"""
import collections
import os
import re
import shutil
import sys
import threading
import time

import world_swap as ws
from beside_sweep import Sitter

VIEW, TICKS, ROUNDS = (int(sys.argv[n]) if len(sys.argv) > n else d for n, d in ((4, 10), (5, 5), (6, 8)))
MOVE = os.environ.get('MOVE')
PLACES = [0, *map(int, sys.argv[7:])]
RINGS = ((0, 32), (32, 64), (64, 96), (96, 128), (128, 160), (160, 220))
ws.PORTS.update({'vanilla': (29542, 29543), 'flint': (29544, 29545)})


def run(kind, folder, where, out):
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(f'{folder}/world')
    if MOVE:
        base = f'{folder}/world/datapacks/move'
        os.makedirs(f'{base}/data/t/function')
        os.makedirs(f'{base}/data/minecraft/tags/function')
        open(f'{base}/pack.mcmeta', 'w').write('{"pack": {"description": "", "min_format": 48, "max_format": 1000, "supported_formats": [48, 1000]}}')
        open(f'{base}/data/minecraft/tags/function/tick.json', 'w').write('{"values": ["t:tick"]}')
        open(f'{base}/data/t/function/tick.mcfunction', 'w').write(f'execute as P0 at @s run tp @s ~{MOVE} -60 ~')
    s = ws.Server(kind, folder, where, 'flat', 'false', far=VIEW, ticks=TICKS)
    s.cmd('tick unfreeze')
    for c in ('gamerule respawn_radius 0', 'gamerule advance_time false', 'gamerule advance_weather false', 'weather clear', 'time set midnight', 'difficulty hard'): s.cmd(c)
    players = []
    for n, x in enumerate(PLACES):
        with ws.JOIN:
            ws.javabot.setup('127.0.0.1', ws.PORTS[kind][0], '/tmp/rings', {})
            w = Sitter(f'P{n}', {})
            while not (w.pos and w.id): time.sleep(0.02)
        players.append(w)
        s.cmd(f'gamemode creative P{n}')
        s.cmd(f'tp P{n} {x}.5 -60 0.5')
    time.sleep(3)
    now = lambda: int(re.search(r'is (\d+)', s.cmd('time query gametime'))[1])

    def count(what):
        m = re.search(r'Count: (\d+)', s.cmd(f'execute at P0 if entity @e[{what}]'))
        return int(m[1]) if m else 0
    for _ in range(ROUNDS):
        start = now()
        if MOVE: s.cmd('tick rate 200')
        else: s.cmd('tick sprint 1500')
        while now() < start + 1490: time.sleep(0.2)
        for ty in ('zombie', 'skeleton', 'creeper', 'spider', 'slime', 'enderman', 'witch', 'cow', 'sheep', 'pig', 'chicken'): out[ty].append(count(f'type={ty}'))
        for a, b in RINGS: out[f'{a} to {b} blocks'].append(count(f'type=!player,type=!item,distance={a}..{b}'))
    for w in players: w.open = False
    s.stop()


def main():
    work, vanilla, flint = sys.argv[1:4]
    a, b = collections.defaultdict(list), collections.defaultdict(list)
    jobs = [threading.Thread(target=run, args=j) for j in (('vanilla', f'{work}/vanilla', vanilla, a), ('flint', f'{work}/flint', flint, b))]
    for j in jobs: j.start()
    for j in jobs: j.join()
    for k in a: print(f'{k:18} vanilla {sum(a[k]) / len(a[k]):6.1f} flint {sum(b[k]) / len(b[k]):6.1f}   {a[k][:8]} {b[k][:8]}')


if __name__ == '__main__':
    main()
