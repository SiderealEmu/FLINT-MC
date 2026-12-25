#!/usr/bin/env python3
"""Random lamps, roofs, walls, slabs, stairs and holes on a vanilla server and on Flint, set one
after another across chunk borders. Then both save, and the light of every block is compared.

  light_fuzz.py VANILLA_RCON FLINT_RCON PASSWORD VANILLA_WORLD FLINT_WORLD [rounds] [first seed]

Both servers: a superflat world that does not pause when empty. The game is frozen, so that
nothing flows or grows. A round changes 400 places in 3 by 3 chunks of its own (use new seeds, or
fresh worlds: what flowed in between counts as a difference).
Known: `/fill` with thin snow standing on nothing leaves the last block of the box in vanilla and none
in Flint, and the light below differs with it (seed 112).
"""
import os
import random
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from vanilla_run import Chunk, Rcon, read_chunk

FULL = ['stone', 'glass', 'oak_leaves', 'tinted_glass', 'redstone_lamp[lit=false]', 'ice']
SHAPED = ['stone_slab[type=top]', 'stone_slab[type=bottom]', 'oak_stairs[half=bottom,facing=east]', 'oak_stairs[half=top,facing=north]',
          'oak_stairs[half=bottom,facing=south,shape=inner_left]', 'snow[layers=3]', 'piston[facing=down,extended=true]', 'stone_slab[type=bottom,waterlogged=true]',
          'farmland[moisture=0]', 'farmland[moisture=7]', 'daylight_detector[power=0]', 'daylight_detector[power=9]', 'sculk_sensor']
BRIGHT = ['glowstone', 'redstone_lamp[lit=true]', 'sea_lantern', 'magma_block', 'lava', 'crying_obsidian', 'end_rod', 'water']


def orders(seed):
    r = random.Random(seed)
    x0, z0 = seed % 16 * 64 + 1008, seed // 16 % 16 * 64 + 1008  # (a border every 16 blocks from there on)
    at = lambda: (x0 + r.randrange(16, 32) + r.choice([0, 0, -8, 8]), r.randrange(-61, -25), z0 + r.randrange(16, 32) + r.choice([0, 0, -8, 8]))
    for i in range(400):
        x, y, z = at()
        block = r.choice(r.choice([FULL, SHAPED, BRIGHT, ['air']]))
        if i % 8 == 0:  # a roof, a wall or a pit
            w, h, d = r.choice([(12, 0, 12), (0, 10, 9), (9, 10, 0), (3, 3, 3)])
            yield f'fill {x - w // 2} {y} {z - d // 2} {x + w - w // 2} {min(y + h, -20)} {z + d - d // 2} {r.choice(FULL + SHAPED + ["air", "air"])}'
        else:
            yield f'setblock {x} {y} {z} {block}'


def region(world):
    new = os.path.join(world, 'dimensions', 'minecraft', 'overworld', 'region')
    return new if os.path.isdir(new) else os.path.join(world, 'region')


def main():
    a = sys.argv
    rcons = [Rcon(int(p), a[3]) for p in a[1:3]]
    rounds, first = int(a[6]) if len(a) > 6 else 4, int(a[7]) if len(a) > 7 else 1
    seeds = range(first, first + rounds)
    for r in rcons:
        r.cmd('tick freeze')
        r.cmd('gamerule random_tick_speed 0')
    for seed in seeds:
        x0, z0 = seed % 16 * 64 + 1008, seed // 16 % 16 * 64 + 1008
        for r in rcons:
            r.cmd(f'forceload add {x0} {z0} {x0 + 47} {z0 + 47}')
        time.sleep(1)
        for o in orders(seed):
            for r in rcons:
                r.cmd(o)
    time.sleep(3)
    for r in rcons:
        r.cmd('save-all flush')
    time.sleep(3)
    worlds = [region(w) for w in a[4:6]]
    looked = lit = other = blocks = alone = 0
    for seed in seeds:
        cx, cz = (seed % 16 * 64 + 1008) >> 4, (seed // 16 % 16 * 64 + 1008) >> 4
        for i in range(9):
            both = [read_chunk(w, cx + i % 3, cz + i // 3) for w in worlds]
            if None in both:
                sys.exit(f'chunk {cx + i % 3} {cz + i // 3} is not saved')
            chunks = [Chunk(c) for c in both]
            secs = [{s['Y']: s for s in c['sections']} for c in both]
            for y in range(-5, 2):
                for k in range(4096) if y >= -4 else ():
                    at = (k & 15, y * 16 + (k >> 8), k >> 4 & 15)
                    v, f = (c.get(*at) for c in chunks)
                    blocks += v != f
                    if v != f and blocks <= 10:
                        print(f'seed {seed}: block at {(cx + i % 3) * 16 + at[0]} {at[1]} {(cz + i // 3) * 16 + at[2]}: vanilla {v}, flint {f}')
                for what in ('SkyLight', 'BlockLight'):
                    v, f = (s.get(y, {}).get(what) for s in secs)
                    if v is None or f is None:
                        one = v or f
                        # (What is dark, or open to the sky all through, need not be written down.)
                        alone += one is not None and len(set(one)) > 1
                        continue
                    for k in range(4096):
                        p, q = (b[k >> 1] >> (k & 1) * 4 & 15 for b in (v, f))
                        looked += 1
                        lit += 0 < p < 15
                        if p != q:
                            other += 1
                            if other <= 10:
                                print(f'seed {seed}: {what} at {(cx + i % 3) * 16 + (k & 15)} {y * 16 + (k >> 8)} {(cz + i // 3) * 16 + (k >> 4 & 15)}: vanilla {p}, flint {q}')
    for r in rcons:
        r.cmd('tick unfreeze')
    print(f'{rounds} rounds: {looked} levels compared ({lit} between dark and full), {other} differ; {blocks} blocks differ; {alone} sections lit on one side only')


if __name__ == '__main__':
    main()
