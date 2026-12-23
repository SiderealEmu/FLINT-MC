#!/usr/bin/env python3
"""Hoppers and the machines beside them, disturbed at random, on a vanilla server and on Flint.

  sleep_fuzz.py VANILLA_RCON FLINT_RCON PASSWORD [rounds] [first seed]

Flint lets a hopper, furnace or brewing stand with nothing to do sleep until something beside it
changes (src/game/sim/tickers.rs). Here clusters of them stand around for a while, and then
something happens to them: an item falls on one, a cart with a chest comes and goes, a block is
put next to one or taken away, a chest is filled or emptied, redstone is switched, a wait is
written anew. After one to twenty ticks all blocks have to hold the same on both servers, waits
included. Both servers: a fresh superflat world, `pause_when_empty_seconds` 0. A round is the
same for the same seed.
"""
import os
import random
import sys
import threading

sys.path[:0] = [os.path.dirname(os.path.abspath(__file__))]
from machine_fuzz import FUEL, SMELT, Side, listed, tidy

# (Nothing that rolls dice: composters, droppers with power, two carts in one place; what broken
# chests throw about is taken away before the next tick.)
BOXES = ['chest', 'barrel', 'trapped_chest', 'blast_furnace', 'furnace', 'smoker', 'brewing_stand', 'decorated_pot', 'shulker_box']
SIZE = {'chest': 27, 'barrel': 27, 'trapped_chest': 27, 'blast_furnace': 3, 'furnace': 3, 'smoker': 3, 'brewing_stand': 5, 'decorated_pot': 1, 'shulker_box': 27, 'hopper': 5}
OTHERS = ['air', 'air', 'stone', 'glass', 'smooth_stone_slab', 'beehive', 'soul_sand', 'oak_leaves']
ITEMS = ['dirt', 'stone', 'coal', 'raw_iron', 'beef', 'bucket', 'stick', 'ender_pearl', 'iron_sword', 'bundle', 'blaze_powder', 'shulker_box'] + SMELT[:3] + FUEL[:3]
FACES = ['down', 'down', 'down', 'north', 'south', 'east', 'west']
W, H, D = 3, 4, 3
STEPS = [1, 1, 1, 2, 3, 5, 8, 9, 13, 20]


def block(r):
    kind = r.random()
    if kind < 0.5:
        return 'hopper[facing=%s]' % r.choice(FACES), 'hopper'
    if kind < 0.85:
        name = r.choice(BOXES)
        if name in ('chest', 'trapped_chest') and r.random() < 0.5:
            return f'{name}[facing=north,type={r.choice(["left", "right"])}]', name
        return name, name
    return r.choice(OTHERS), None


def held(r, name, most=0.3):
    """What it holds at first: often nothing, now and then as much as goes in."""
    n = SIZE[name]
    how = r.random()
    if how < 0.45 or name == 'decorated_pot':
        return ''
    slots = {}
    for s in range(n):
        if how > 0.85 or r.random() < most:
            item = r.choice(ITEMS[:6])
            slots[s] = (item, 16 if item == 'bucket' else r.choice([64, 64, 1, 3]))
    return listed(slots)


def doing(r, x0, z0):
    """One thing that happens to a cluster."""
    x, y, z = r.randrange(W), r.randrange(H), r.randrange(D)
    at = f'{x0 + x} {-60 + y} {z0 + z}'
    mid = f'{x0 + x}.5 {-60 + y}.0 {z0 + z}.5'
    gone = f'kill @e[type=item,x={x0 - 1},y=-60,z={z0 - 1},dx={W + 2},dy=9,dz={D + 2}]'
    what = r.randrange(12)
    if what < 2:
        # (Where it has room: one inside a block is pushed out some way or other.)
        up = f'{x0 + x}.5 {-60 + y + 0.7:.1f} {z0 + z}.5'
        return [f'execute if block {at} {r.choice(["air", "hopper", "hopper"])} run summon item {up} {{Item:{{id:"{r.choice(ITEMS)}",count:{r.choice([1, 1, 5, 16])}}},NoGravity:1b,Tags:[own]}}']
    if what == 2:
        cart = r.choice(['chest_minecart', 'chest_minecart', 'hopper_minecart', 'oak_chest_boat', 'minecart'])
        items = '' if cart == 'minecart' or r.random() < 0.3 else ',Items:[{Slot:0b,id:"%s",count:%d}]' % (r.choice(ITEMS[:6]), r.choice([1, 9]))
        return [f'kill @e[type=!item,x={x0 - 1},y=-60,z={z0 - 1},dx={W + 2},dy=9,dz={D + 2}]', f'summon {cart} {mid} {{NoGravity:1b{items}}}']
    if what == 3:
        return [f'kill @e[x={x0 - 1},y=-60,z={z0 - 1},dx={W + 2},dy=9,dz={D + 2}]']
    if what < 6:
        state, name = block(r)
        data = held(r, name) if name else ''
        return [gone, f'setblock {at} {state}{"{" + data + "}" if data else ""}{r.choice(["", "", " destroy", " strict"])}']
    if what < 9:
        slot = r.randrange(6)
        return [f'item replace block {at} container.{slot} with {r.choice(ITEMS + ["air"] * 5)} {1 if r.random() < 0.4 else ""}'.strip()]
    if what == 9:
        return [f'data modify block {at} TransferCooldown set value {r.choice([0, 1, 5, 8, 9, 30])}']
    if what == 10:
        return [gone, f'setblock {at} {r.choice(["redstone_block", "redstone_block", "air"])}']
    other = f'{x0 + r.randrange(W)} {-60 + r.randrange(H)} {z0 + r.randrange(D)}'
    return [gone, f'clone {at} {at} {other}'] if r.random() < 0.5 else [f'data modify block {at} Items set value []']


def plan(seed):
    r = random.Random(seed)
    spots = [(3 + 8 * i, 3 + 8 * k) for i in range(7) for k in range(7)]
    build = ['kill @e[type=!player]'] + [f'fill 0 {y} 0 63 {y} 63 air strict' for y in range(-60, -50)] + ['kill @e[type=!player]']
    for x0, z0 in spots:
        for y in range(H):
            for x in range(W):
                for z in range(D):
                    if r.random() < 0.75:
                        state, name = block(r)
                        data = held(r, name) if name else ''
                        build.append(f'setblock {x0 + x} {-60 + y} {z0 + z} {state}{"{" + data + "}" if data else ""}')
    rounds = []
    for n in range(24):
        cmds = [] if n == 0 else [c for x0, z0 in spots if r.random() < 0.6 for c in doing(r, x0, z0)]
        rounds.append((cmds, r.choice([1, 40]) if n == 0 else r.choice(STEPS)))
    return spots, build, rounds


def main():
    a = sys.argv
    sides = [Side(int(p), a[3]) for p in a[1:3]]
    count, first = int(a[4]) if len(a) > 4 else 1, int(a[5]) if len(a) > 5 else 1
    bad = seen = 0
    for seed in range(first, first + count):
        spots, build, rounds = plan(seed)
        got = [None, None]

        def go(i):
            s, out = sides[i], []
            for c in build:
                s.rcon.cmd(c)
            for cmds, steps in rounds:
                said = [s.rcon.cmd(c) for c in cmds]
                s.rcon.cmd('kill @e[type=item,tag=!own]')
                s.step(steps)
                holds = {}
                for x0, z0 in spots:
                    for y in range(H):
                        for x in range(W):
                            for z in range(D):
                                at = f'{x0 + x} {-60 + y} {z0 + z}'
                                holds[at] = tidy(s.rcon.cmd(f'data get block {at}'))
                out.append((said, holds))
            got[i] = out

        ts = [threading.Thread(target=go, args=(i,)) for i in (0, 1)]
        [t.start() for t in ts]
        [t.join() for t in ts]
        told = set()
        for n, ((vs, vh), (fs, fh)) in enumerate(zip(*got)):
            cmds, steps = rounds[n]
            for at in vh:
                spot = tuple((int(v) - 3) // 8 for v in at.split()[::2])
                seen += 1
                if vh[at] != fh[at] and spot not in told:
                    told.add(spot)
                    bad += 1
                    near = [c for c in cmds if any(spot == tuple((int(float(v)) - 3) // 8 for v in (w[i], w[i + 2])) for w in [c.split()] for i in range(len(w) - 2) if all(k.lstrip('-').replace('.', '', 1).isdigit() for k in w[i:i + 3]))]
                    print(f'seed {seed} round {n} ({steps} ticks) {at}:\n   vanilla {vh[at]}\n   flint   {fh[at]}\n   just before {near}')
            for c, v, f in zip(cmds, vs, fs):
                if v != f and 'data' not in c:
                    print(f'seed {seed} round {n} {c}:\n   vanilla {v}\n   flint   {f}')
    for s in sides:
        s.rcon.cmd('tick rate 20')
    print(f'{count} rounds, {seen} answers: {bad} clusters differ')


if __name__ == '__main__':
    main()
