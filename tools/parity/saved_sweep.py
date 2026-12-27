#!/usr/bin/env python3
"""What becomes of every kind of entity when its chunk goes to the disk and comes back: vanilla and Flint side by side over RCON.

  saved_sweep.py VANILLA_RCON FLINT_RCON [SEED]
  DYING=1 saved_sweep.py ...           the same for creatures that are dying at that moment

Some 380 entities with much data of their own (those of data_sweep.py and still/), half of them with somebody on their backs, are
summoned, saved, read back and asked for all of their data. Told is each that changes in another way on Flint than on vanilla.
Both servers need a flat world with nobody near; takes some 40 seconds.
"""
import os
import random
import re
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import data_sweep as ds
from still import mobs, things

CLOCKS = {'UUID', 'EggLayTime', 'LastGossipDecay', 'next_weather_age', 'Motion'}  # (chance, the world's clock, who pushed whom first)
RIDERS = ['', ',Passengers:[{{id:armor_stand,Tags:[{t}_r],UUID:{u},NoGravity:1b}}]',
          ',Passengers:[{{id:pig,NoAI:1b,Tags:[{t}_r],UUID:{u},Passengers:[{{id:item,NoGravity:1b,Item:{{id:stone,count:2}}}}]}}]']
LAND = 'forceload add 64 0 200 40'


def ids(t):
    return re.sub(r'\[I; ?-?\d+, -?\d+, -?\d+, -?\d+\]', 'U', t)


def fields(told):
    z = ds.split(re.sub('\u00a7.', '', told)) if 'has the following' in told else {'!': told[:100]}
    if 'attributes' in z:  # (in no order)
        z['attributes'] = str(sorted(re.findall(r'\{(?:[^{}]|\{[^{}]*\})*\}', z['attributes'])))
    return {k: ids(v) for k, v in z.items() if k not in CLOCKS}


def until(s, c, there):
    for _ in range(100):
        if all(('passed' in a) == there for a in s.ask(c)):
            return
        time.sleep(.1)
    print('! never:', c, there)


def main():
    seed = int(sys.argv[3]) if len(sys.argv) > 3 else 1
    dying = os.environ.get('DYING') == '1'
    s = ds.Sweep([int(x) for x in sys.argv[1:3]], seed)
    for m in (mobs, things):
        m.R.seed(seed)
    kinds = {k: ([v], k in ('blaze', 'witch', 'warden')) for k, v in ds.ENTITIES.items()}
    kinds.update({k: (list(v), False) for k, v in things.K.items()})
    kinds.update({k: ([v], True) for k, v in mobs.K.items()})
    if dying:
        kinds = {k: v for k, v in kinds.items() if v[1]}
    for c in ('tick freeze', 'gamerule random_tick_speed 0', 'gamerule spawn_mobs false', 'gamerule max_command_forks 65536', 'difficulty normal',
              'time set 18000', 'forceload remove all', LAND):
        s.ask(c)
    time.sleep(1)
    for ticks in (30, 30, 5):  # (what falls apart dies later)
        s.ask('kill @e[type=!player]')
        s.ask(f'tick step {ticks}')
        time.sleep(ticks / 20 + .3)
    rng = random.Random(seed)
    made = {}
    for n in range(2):
        for i, (kind, (vals, living)) in enumerate(kinds.items()):
            own = sorted({x() if callable(x) else x for x in vals} - {''})
            tag = f'e{n}_{i}'
            rich = [f'Tags:[{tag}],UUID:[I;9,9,{n},{i}],NoGravity:1b,NoAI:1b,PersistenceRequired:1b'] + ([ds.ANY] + [ds.LIVING] * living if n == 0 else []) + own
            rider = rng.choice(RIDERS).format(t=tag, u=f'[I;9,9,{n + 2},{i}]') if n else ''
            c = f'summon {kind} {66.5 + i % 30 * 4} -60 {3.5 + i // 30 * 4 + n * 20} {{{",".join(rich)}{rider}}}'
            a, b = s.plain(c)
            if a != b:
                print('!', c[:150], a[:80], b[:80])
            made[f'00000009-0000-0009-0000-{n:04x}{i:08x}'] = (kind, c)
            if rider:
                made[f'00000009-0000-0009-0000-{n + 2:04x}{i:08x}'] = (kind + "'s rider", c)
    if dying:
        s.ask('tick step 2')
        time.sleep(.4)
        s.ask('execute as @e[type=!player] run damage @s 100000 generic_kill')
        s.ask('tick step 5')
        time.sleep(.6)

    def looks():  # (By UUID: no selector finds who is dying.)
        return {u: [fields(t) for t in s.ask(f'data get entity {u}')] for u in made}

    before = looks()
    s.ask('forceload remove all')
    time.sleep(.7)
    s.ask('tick step 4')  # (Vanilla puts nobody away while its game stands still.)
    time.sleep(1.2)
    until(s, 'execute if loaded 100 -60 4', False)
    s.ask(LAND)
    for x in (64, 100, 199):
        until(s, f'execute if loaded {x} -60 40', True)
    time.sleep(.5)
    s.ask('tick step 2')
    time.sleep(.6)
    after = looks()
    other = 0
    for u, (kind, c) in made.items():
        new = [{k: a.get(k) for k in {*b, *a} if b.get(k) != a.get(k)} for b, a in zip(before[u], after[u])]
        if new[0] == new[1]:
            continue
        other += 1
        print(f'# {kind}: {c[:150]}')
        for k in sorted({*new[0], *new[1]}):
            if new[0].get(k, 0) != new[1].get(k, 0):
                v, f = (str(z[k]) if k in z else '(as before)' for z in new)
                at = max(next((i for i, (x, y) in enumerate(zip(v, f)) if x != y), 0) - 60, 0)
                print(f'     V {k}: {v[at:at + 130]}\n     F {k}: {f[at:at + 130]}')
    gone = sum('!' in after[u][0] for u in made)
    print(f'{len(made)} entities, {gone} of them gone on vanilla, {other} change in another way')


main()
