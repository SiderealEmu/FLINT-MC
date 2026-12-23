#!/usr/bin/env python3
"""A crowd of every mob and thing of the game to which random things happen, for `bedrock_diff watch`.

  crowd.py FLINT_RCON PASSWORD REPORTS [seed] [seconds]

Two of each kind on a field at 0 61 0 to 100 61 60 (a flat test world: what lives in it is killed first): hurt,
under effects, dressed, named, made young or stiff, mounted, scaled, set on fire, put in teams, while their
minds run. Whoever watches from 50 75 30 sees all of them.
"""
import json
import os
import random
import sys
import time

sys.path[:0] = [os.path.dirname(os.path.abspath(__file__))]
from vanilla_run import Rcon

GEAR = ['iron_helmet', 'diamond_chestplate', 'golden_boots', 'iron_sword', 'bow', 'torch', 'carved_pumpkin', 'shield', 'elytra']
SLOTS = ['armor.head', 'armor.chest', 'armor.feet', 'armor.body', 'saddle', 'weapon.mainhand', 'weapon.offhand']
EFFECTS = ['speed', 'poison', 'invisibility', 'glowing', 'levitation', 'wither', 'slowness']
NOT = ('player', 'ender_dragon', 'wither', 'lightning_bolt', 'fishing_bobber', 'marker', 'interaction')
ONE = '@e[tag=crowd,sort=random,limit=1]'


def happening(r):
    return r.choices([
        [f'damage {ONE} {r.choice([1, 3, 8, 30])}'],
        [f'effect give {ONE} {r.choice(EFFECTS)} {r.choice([1, 5, 100])} {r.choice([0, 1, 3])}'],
        [f'item replace entity {ONE} {r.choice(SLOTS)} with {r.choice(GEAR)}'],
        [f'data merge entity {ONE} {{CustomName:"N{r.randint(1, 9)}",CustomNameVisible:{r.randint(0, 1)}b}}'],
        [f'data merge entity {ONE} {{Age:-{r.choice([1, 100, 6000])}}}'],
        [f'data merge entity {ONE} {{NoAI:{r.randint(0, 1)}b}}'],
        [f'data merge entity {ONE} {{Fire:{r.choice([0, 100])}s}}'],
        [f'ride {ONE} mount {ONE}'],
        [f'attribute {ONE} scale base set {r.choice([0.5, 1, 2])}'],
        ['team add crowd', f'team modify crowd color {r.choice(["red", "blue", "reset"])}', f'team join crowd {ONE}'],
    ], [20, 20, 15, 10, 7, 6, 4, 8, 6, 4])[0]


def main():
    port, password, reports, *rest = sys.argv[1:]
    r, seconds = random.Random(int(rest[0]) if rest else 1), float(rest[1]) if len(rest) > 1 else 20
    with open(os.path.join(reports, 'registries.json')) as f: kinds = [k.removeprefix('minecraft:') for k in json.load(f)['minecraft:entity_type']['entries']]
    c = Rcon(int(port), password).cmd
    for x in ('kill @e[type=!player]', 'tick unfreeze', 'tick rate 20', 'gamerule spawn_mobs false', f'time set {r.choice([1000, 18000])}', 'fill 0 60 0 100 60 60 grass_block', 'fill 0 61 0 100 65 60 air'): c(x)
    for k in kinds:
        if k in NOT: continue
        for _ in range(2): c(f'summon {k} {r.randint(2, 98)} 61 {r.randint(2, 58)} {{Tags:["crowd"]}}')
    steps = int(seconds * 5)
    for _ in range(steps):
        for x in happening(r): c(x)
        time.sleep(seconds / steps)


if __name__ == '__main__':
    main()
