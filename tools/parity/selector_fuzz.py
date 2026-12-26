#!/usr/bin/env python3
"""Entity selectors with random options, asked for from random places: do they find the same, in the same order, as vanilla's?

  selector_fuzz.py WORK_DIR VANILLA_DIR FLINT_BINARY [SEED] [COUNT]

Animals, items, stands, markers, displays and two players stand about, each with a number, tags, scores and a team of its
own. Told is every command whose answer differs. Some have everybody ask in turn and change what the next one finds.
"""
import os
import random
import re
import shutil
import sys
import threading
import time

import world_swap as ws
from beside_sweep import Sitter

ws.PORTS.update({'vanilla': (29524, 29525), 'flint': (29526, 29527)})
SEED, COUNT = (int(sys.argv[4]) if len(sys.argv) > 4 else 1), (int(sys.argv[5]) if len(sys.argv) > 5 else 1500)
TYPES = ['pig', 'cow', 'zombie', 'item', 'armor_stand', 'marker', 'block_display', 'slime', 'chest_minecart', 'end_crystal', 'item_frame', 'experience_orb', 'interaction', 'villager']
TAGS = ['a', 'b', 'c']
R = random.Random(SEED)


def crowd():
    """What stands about: the commands that make it."""
    out = []
    for i in range(40):
        ty = R.choice(TYPES)
        at = [round(R.uniform(-9, 9) * R.choice((1, 1, 1, 2)), R.choice((0, 1, 3))) for _ in range(2)]
        y = R.choice((-60, -60, -59.5, -57, -52))
        more = {'item': 'Item:{id:"stone",count:%d},Age:-32768,PickupDelay:32767' % R.randint(1, 9), 'slime': f'Size:{R.randint(0, 3)}', 'interaction': 'width:%sf,height:2f' % R.choice(('1', '3.5')),
                'item_frame': 'Fixed:1b,Facing:1b', 'experience_orb': 'Age:-32768,Value:3s'}.get(ty)
        nbt = ['NoGravity:1b', 'NoAI:1b', 'Silent:1b', f'Rotation:[{R.randint(-179, 180)}f,{R.randint(-90, 90)}f]', 'Tags:[%s]' % ','.join([f'"n{i}"'] + [f'"{t}"' for t in TAGS if R.random() < .4]),
               'UUID:[I;1,2,3,%d]' % (i + 1)]
        if R.random() < .3: nbt.append(f'CustomName:"{R.choice(("Bob", "Ann", "Two words"))}"')
        out.append(f'summon {ty} {at[0]} {y} {at[1]} {{{",".join(nbt + ([more] if more else []))}}}')
        out.append(f'scoreboard players set @e[tag=n{i},limit=1] nr {i + 1}')
        for o in ('s1', 's2'):
            if R.random() < .5: out.append(f'scoreboard players set @e[tag=n{i},limit=1] {o} {R.randint(-3, 9)}')
        if R.random() < .4: out.append(f'team join {R.choice(("red", "blue"))} @e[tag=n{i},limit=1]')
    return out


def span(vals):
    a, b = sorted(R.choices(vals, k=2))
    return R.choice((f'{a}', f'{a}..', f'..{b}', f'{a}..{b}'))


def option(players):
    no = lambda: R.choice(('', '', '!'))
    k = R.choice(('x', 'y', 'z', 'dx', 'dy', 'dz', 'distance', 'distance', 'tag', 'tag', 'type', 'name', 'scores', 'team', 'nbt', 'x_rotation', 'y_rotation', 'limit', 'sort', 'sort', 'level', 'gamemode', 'predicate'))
    v = {'x': lambda: R.choice((0, 0.5, -3, 7.25)), 'y': lambda: R.choice((-60, -59.2, -61, 0)), 'z': lambda: R.choice((0, 0.5, -4, 6)),
         'dx': lambda: R.choice((0, 1, -5, 8.5, 30)), 'dy': lambda: R.choice((0, 1, -0.5, 9)), 'dz': lambda: R.choice((0, 3, -7, 30)),
         'distance': lambda: span((0, 1, 2.5, 4, 8, 12, 30)), 'tag': lambda: no() + R.choice(TAGS + ['', 'zz']), 'type': lambda: no() + R.choice(TYPES + ['player', '#skeletons', '#undead', '#zombies']),
         'name': lambda: no() + R.choice(('Bob', '"Two words"', 'Pig', 'P0', 'Zombie', '""')), 'scores': lambda: '{%s}' % ','.join(f'{o}={span((-3, 0, 2, 5, 9))}' for o in R.sample(('s1', 's2', 'nr'), R.randint(0, 2))),
         'team': lambda: no() + R.choice(('red', 'blue', '')), 'nbt': lambda: no() + R.choice(('{NoAI:1b}', '{Tags:["a"]}', '{Tags:["b","c"]}', '{Item:{id:"minecraft:stone"}}', '{Size:1}', '{}', '{Invulnerable:0b}')),
         'x_rotation': lambda: span((-90, -45, 0, 30, 90)), 'y_rotation': lambda: span((-180, -90, 0, 45, 170, 270)), 'limit': lambda: R.randint(1, 6), 'sort': lambda: R.choice(('nearest', 'furthest', 'arbitrary')),
         'level': lambda: span((0, 3, 10)), 'gamemode': lambda: no() + R.choice(('creative', 'survival')), 'predicate': lambda: no() + R.choice(('t:small', 't:here'))}[k]()
    return k, f'{k}={v}'


def selector():
    who = R.choice('eeeesspan' + 'r' * (R.random() < .2))
    if R.random() < .1: return '@' + who
    opts, seen = [], set()
    for _ in range(R.choice((1, 1, 2, 2, 3, 4, 6))):
        k, o = option(who in 'pa')
        if k in seen and k not in ('tag', 'nbt', 'predicate'): continue
        if who == 'r' and k in ('sort', 'limit'): continue
        seen.add(k)
        opts.append(o)
    return f'@{who}[{",".join(opts)}]'


def question():
    how = R.choice(('', 'positioned 0 -60 0 ', 'positioned 3.5 -59 -2 ', f'as @e[tag=n{R.randint(0, 39)}] ', f'as @e[tag=n{R.randint(0, 39)}] at @s ', 'as P0 at @s ', 'as P1 ', 'at P1 ', 'as @e[tag=a] ', 'as @e[tag=c] at @s ',
                    'in the_nether ', 'as @e[tag=b] at @s positioned 0.0 ~ 0.0 '))
    s = selector()
    if R.random() < .3:  # Everybody asks in turn, and what they do changes what the next one finds.
        s = s.replace('@r', '@e')
        does = R.choice(('tag @s add {t}', 'tag @s remove {t}', 'tag {s} add {t}', 'tag {s} remove {t}', 'scoreboard players add @s s1 1', 'tp @s ~{n} ~ ~', 'tp @s ~ ~ ~-{n}', 'team join red', 'team leave {s}', 'rotate @s ~90 ~10'))
        does = does.format(t=R.choice(TAGS), n=R.choice((1, 3)), s=selector().replace('@r', '@a'))
        # (A player's own word on where they are would come in between, and an orb that passes one is picked up or not.)
        all = '[type=!player,type=!experience_orb]' if does[:2] in ('tp', 'ro') else R.choice(('', '[tag=a]', '[tag=!b]', '[type=!player]'))
        return f'execute as @e{all} at @s {R.choice(("if", "if", "unless"))} entity {s} run {does}'
    if R.random() < .35: return f'execute {how}{R.choice(("if", "unless"))} entity {s}'
    return f'execute {how}as {s} run scoreboard players get @s nr'


def run(kind, folder, where, scene, asks, out):
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(f'{folder}/world')
    d = f'{folder}/world/datapacks/sel/data/t/predicate'
    os.makedirs(d)
    open(f'{folder}/world/datapacks/sel/pack.mcmeta', 'w').write('{"pack": {"description": "", "min_format": 48, "max_format": 1000, "supported_formats": [48, 1000]}}')
    open(f'{d}/small.json', 'w').write('{"type": "minecraft:entity_scores", "entity": "this", "scores": {"nr": {"min": 0, "max": 15}}}')
    open(f'{d}/here.json', 'w').write('{"type": "minecraft:location_check", "predicate": {"position": {"x": {"min": -4}}}}')
    s = ws.Server(kind, folder, where, 'flat', 'false', far=5)
    s.cmd('tick unfreeze')
    who = []
    with ws.JOIN:
        ws.javabot.setup('127.0.0.1', ws.PORTS[kind][0], '/tmp/days', {})
        for i in range(2):
            w = Sitter(f'P{i}', {})
            who.append(w)
            while not (w.pos and w.id): time.sleep(0.02)
    for c in ('gamerule spawn_mobs false', 'forceload add -20 -20 20 20', 'gamemode creative P0', 'gamemode survival P1', 'tp P0 4 -60 4 30 10', 'tp P1 -6 -60 2.5 -100 -20', 'xp set P1 5 levels', 'team add red', 'team add blue',
              'team join red P0', 'scoreboard objectives add nr dummy', 'scoreboard objectives add s1 dummy', 'scoreboard objectives add s2 dummy', 'scoreboard players set P0 nr 100', 'scoreboard players set P1 nr 101',
              'scoreboard players set P1 s1 4'): s.cmd(c)
    # (A slime that spawned before the rule came leaves smaller ones.)
    while time.sleep(1.5) or 'passed' in s.cmd('execute if entity @e[type=!player]'): s.cmd('kill @e[type=!player]')
    time.sleep(2)
    s.cmd('tick freeze')
    for c in scene: s.cmd(c)
    time.sleep(0.5)  # (Players pick orbs beside them up in a frozen game, too.)
    out[kind] = [re.sub(r'\S* ?(\S*) has (-?\d+) \[nr\]', r' \2', s.cmd(a)) for a in asks]
    out[kind + ' there'] = s.cmd('execute as @e run scoreboard players get @s nr')
    for w in who: w.open = False
    s.stop()


def main():
    work, vanilla, flint = sys.argv[1:4]
    scene, asks, out = crowd(), [question() for _ in range(COUNT)], {}
    jobs = [threading.Thread(target=run, args=(*j, scene, asks, out)) for j in (('vanilla', f'{work}/vanilla', vanilla), ('flint', f'{work}/flint', flint))]
    for j in jobs: j.start()
    for j in jobs: j.join()
    n, some = 0, sum(bool(re.search(r'\d', a)) for a in out['vanilla'])
    for q, a, b in zip(asks, out['vanilla'], out['flint']):
        if '@r' in q: a, b = len(a) > 0, len(b) > 0
        if a == b: continue
        n += 1
        if n <= int(os.environ.get('SHOW', 20)): print(f'{q}\n    vanilla: {str(a)[:300]}\n    flint:   {str(b)[:300]}')
    print(len(asks), 'asked,', some, 'found somebody,', n, 'differ')


if __name__ == '__main__':
    main()
