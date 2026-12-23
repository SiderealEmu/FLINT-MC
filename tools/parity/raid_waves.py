#!/usr/bin/env python3
"""Raid after raid on eight small villages: do the same raiders come, wave by wave, as late and as far out as in vanilla?

  raid_waves.py WORK_DIR VANILLA_DIR FLINT_BINARY [RAIDS]

Villagers that nothing harms sleep in a flat world, a player with Bad Omen (I to V) stands among them, and each wave is
killed five seconds after it came. Told is who came in which wave, * marks what is far apart. RAIDS (4) is how many each
village sees, 6000 ticks each: with 4 a minute or two.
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

RAIDS = int(sys.argv[4]) if len(sys.argv) > 4 else 4
ws.PORTS.update({'vanilla': (29508, 29509), 'flint': (29514, 29515)})
G, APART, SITES, ROUND, WAVES = -60, 400, 8, 6000, 9
TYPES = ('pillager', 'vindicator', 'evoker', 'witch', 'ravager')
MORE = ('captains', 'riders', 'enchanted', 'gap', 'out')
DIFFICULTY = os.environ.get('DIFFICULTY', 'hard')


def pack(world):
    base = f'{world}/datapacks/raids'
    os.makedirs(f'{base}/data/r/function', exist_ok=True)
    os.makedirs(f'{base}/data/minecraft/tags/function', exist_ok=True)
    json.dump({'pack': {'description': '', 'min_format': 48, 'max_format': 1000, 'supported_formats': [48, 1000]}}, open(f'{base}/pack.mcmeta', 'w'))
    json.dump({'values': ['r:tick']}, open(f'{base}/data/minecraft/tags/function/tick.json', 'w'))
    s, tick, files = 'scoreboard players', ['execute unless score go go matches 1 run return 0', 'scoreboard players add clock go 1'], {}
    for i in range(SITES):
        me, at = f'S{i}', f'positioned {i * APART} {G} 0'
        new = f'@e[type=#minecraft:raiders,distance=..160,tag=!old]'
        tick += [f'execute if score clock go matches 1 run function r:start{i}', f'{s} add {me} quiet 1',
                 f'execute {at} if entity {new} if score {me} quiet matches 90.. run {s} add {me} wave 1',
                 *(f'execute {at} if entity {new} if score {me} quiet matches 90.. if score {me} wave matches {w} run {s} operation {me} gap{w} += {me} quiet' for w in range(1, WAVES + 1)),
                 f'execute {at} if entity {new} run {s} set {me} quiet 0', f'execute {at} as {new} run function r:born{i}',
                 f'execute if score {me} quiet matches 100 {at} run kill @e[type=#minecraft:raiders,distance=..160]',
                 f'execute if score clock go matches {ROUND} if entity @a[name=P{i},nbt={{active_effects:[{{id:"minecraft:hero_of_the_village"}}]}}] run {s} add {me} heroes 1']
        files[f'start{i}'] = [f'{s} set {me} wave 0', f'{s} set {me} quiet 100', f'effect clear P{i}', f'effect give P{i} bad_omen 60 {i % 5}']
        born = ['tag @s add old']
        for w in range(1, WAVES + 1):
            on = f'execute if score {me} wave matches {w} '
            born += [f'{on}if entity @s[type={t}] run {s} add {me} {t}{w} 1' for t in TYPES]
            born += [f'{on}if items entity @s armor.head *[banner_patterns] run {s} add {me} captains{w} 1', f'{on}on vehicle run {s} add {me} riders{w} 1',
                     f'{on}if items entity @s weapon.mainhand *[enchantments~[{{}}]] run {s} add {me} enchanted{w} 1',
                     *(f'{on}unless entity @s[distance=..{d}] run {s} add {me} out{w} 8' for d in range(4, 130, 8))]
        files[f'born{i}'] = born
    tick.append(f'execute if score clock go matches {ROUND}.. run {s} set clock go 0')
    for n, lines in {'tick': tick, **files}.items(): open(f'{base}/data/r/function/{n}.mcfunction', 'w').write('\n'.join(lines) + '\n')


def run(kind, folder, where, out):
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(f'{folder}/world')
    pack(f'{folder}/world')
    s = ws.Server(kind, folder, where, 'flat', 'false', far=8)
    s.cmd('tick unfreeze')
    for o in ('go', 'wave', 'quiet', 'heroes', *(f'{c}{w}' for c in (*TYPES, *MORE) for w in range(1, WAVES + 1))): s.cmd(f'scoreboard objectives add {o} dummy')
    for c in ('gamerule respawn_radius 0', 'gamerule spawn_mobs false', 'gamerule random_tick_speed 0', 'gamerule mob_drops false', 'gamerule mob_griefing false', f'difficulty {DIFFICULTY}', 'gamerule advance_time false', 'time set 15000'): s.cmd(c)
    who = []
    with ws.JOIN:
        ws.javabot.setup('127.0.0.1', ws.PORTS[kind][0], '/tmp/days', {})
        for i in range(SITES):
            w = Sitter(f'P{i}', {})
            who.append(w)
            while not (w.pos and w.id): time.sleep(0.02)
            s.cmd(f'gamemode creative P{i}')
            s.cmd(f'tp P{i} {i * APART} {G + 4} 0')
    for i in range(SITES):
        x = i * APART
        while not all('passed' in s.cmd(f'execute if loaded {x + dx} {G} {dz}') for dx in (-40, 40) for dz in (-40, 40)): time.sleep(0.1)
        for k in range(6):
            a, b = x - 9 + 3 * k, 3 + k % 2 * 4
            s.cmd(f'setblock {a} {G} {b} red_bed[part=foot,facing=south]')
            s.cmd(f'setblock {a} {G} {b + 1} red_bed[part=head,facing=south]')
            s.cmd(f'summon villager {a + 1.5} {G} {b} {{Invulnerable:1b,PersistenceRequired:1b}}')
    s.cmd('tick sprint 3000')
    now = lambda: int(re.search(r'is (\d+)', s.cmd('time query gametime'))[1])
    start = now()
    while now() < start + 3000: time.sleep(0.3)
    began, start = time.time(), now()
    s.cmd('scoreboard players set clock go 0')
    s.cmd('scoreboard players set go go 1')
    s.cmd(f'tick sprint {RAIDS * ROUND}')
    while now() < start + RAIDS * ROUND:
        time.sleep(0.5)
        if s.run.poll() is not None: sys.exit(f'{kind} stopped')
    print(kind, 'took', round(time.time() - began), 's', flush=True)
    s.cmd('tick freeze')
    for i in range(SITES):
        for o, v in re.findall(r'\[?([a-z]+\d*)\]?: (-?\d+)', s.cmd(f'scoreboard players list S{i}')): out[i, o] = int(v)
    for w in who: w.open = False
    s.stop()


def main():
    work, vanilla, flint = sys.argv[1:4]
    a, b = {}, {}
    jobs = [threading.Thread(target=run, args=j) for j in (('vanilla', f'{work}/vanilla', vanilla, a), ('flint', f'{work}/flint', flint, b))]
    for j in jobs: j.start()
    for j in jobs: j.join()
    for title, sites in (('Bad Omen I', [i for i in range(SITES) if i % 5 == 0]), ('Bad Omen II to V', [i for i in range(SITES) if i % 5])):
        total = lambda d, o: sum(d.get((i, o), 0) for i in sites)
        print(f'{title}: raids won {total(a, "heroes")} in vanilla, {total(b, "heroes")} in Flint, of {len(sites) * RAIDS}')
        for w in range(1, WAVES + 1):
            if not any(total(d, f'{t}{w}') for d in (a, b) for t in TYPES): continue
            row = []
            for o in (*TYPES, *MORE):
                u, v = total(a, f'{o}{w}'), total(b, f'{o}{w}')
                if o == 'gap': u, v = u / len(sites) / RAIDS, v / len(sites) / RAIDS
                if o == 'out': u, v = (n / max(1, sum(total(d, f'{t}{w}') for t in TYPES)) for n, d in ((u, a), (v, b)))
                far = abs(u - v) > (0.15 * max(u, v) if o in ('gap', 'out') else 3 * math.sqrt(u + v))
                if u or v: row.append(f'{"*" if far else ""}{o} {u:.4g}/{v:.4g}')
            print(f'  wave {w}:', ', '.join(row))


if __name__ == '__main__':
    main()
