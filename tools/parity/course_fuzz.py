#!/usr/bin/env python3
"""Random tracks, streams and pistons and what they carry, on vanilla and on Flint: is everything where it should be?

  course_fuzz.py WORK_DIR VANILLA_DIR FLINT_BINARY [SEED] [COUNT]

A lane is a rail track that wanders, climbs and falls (plain, powered, detector and activator rails over all kinds of
ground), a stream with a ground that slows, throws or pulls, or a row of pistons that go in and out. In it are carts of
every kind, boats, items, stands, TNT and mobs without a will, moving at random, some with riders. Few of them roll dice (items stuck in blocks do): a second vanilla runs beside,
and what those two disagree on is left out.
ONLY=track,stream,pistons: only these. LANE=7: only that one, tick by tick, SHOW=1 with what is the same,
RAW=inGround|life with more of their data. NEW_CARTS=1: with the experiment for carts.
"""
import os
import random
import re
import shutil
import sys
import threading
import time

import world_swap as ws

ws.PORTS.update({'vanilla': (29558, 29559), 'flint': (29560, 29561), 'twin': (29562, 29563)})
SEED, COUNT = (int(sys.argv[n]) if len(sys.argv) > n else d for n, d in ((4, 1), (5, 64)))
SCENES = os.environ.get('ONLY', 'track,stream,pistons').split(',')
LANE = os.environ.get('LANE')
W, H, APART, BASE = 14, 9, 32, -58
CARTS = ['minecart'] * 3 + ['chest_minecart', 'hopper_minecart', 'furnace_minecart', 'tnt_minecart', 'command_block_minecart']
LOOSE = ['item', 'item', 'armor_stand', 'cow', 'chicken', 'zombie', 'oak_boat', 'bamboo_raft', 'tnt', 'experience_orb', 'slime', 'falling_block', 'spider', 'iron_golem', 'arrow', 'snowball', 'turtle', 'cod', 'minecart', 'shulker']
MORE = {'item': 'Item:{id:stone},PickupDelay:32767s,Age:-32768s', 'falling_block': 'BlockState:{Name:sand},Time:1,DropItem:0b', 'slime': 'Size:1', 'tnt': 'fuse:400', 'experience_orb': 'Value:3',
        'furnace_minecart': 'Fuel:200s,PushX:0.5d,PushZ:0.2d', 'shulker': 'AttachFace:0b'}
GROUND = ['stone', 'stone', 'soul_sand', 'magma_block', 'slime_block', 'honey_block', 'ice', 'blue_ice', 'packed_ice', 'sand', 'mud', 'dirt_path', 'farmland', 'stone_slab', 'oak_stairs[facing=east]',
          'oak_stairs[facing=north]', 'cobweb', 'hay_block', 'white_bed', 'soul_soil', 'iron_bars', 'oak_fence', 'azalea', 'white_carpet', 'snow[layers=3]', 'cactus', 'lily_pad', 'scaffolding', 'chest',
          'pointed_dripstone', 'hopper', 'anvil', 'cauldron', 'composter', 'lantern', 'bamboo', 'sea_pickle', 'conduit', 'end_rod', 'bell', 'oak_trapdoor[half=top]', 'oak_trapdoor[open=true]',
          'oak_fence_gate[open=true]', 'big_dripleaf', 'powder_snow', 'sweet_berry_bush', 'candle', 'chorus_plant', 'moss_carpet', 'lectern', 'stonecutter', 'flower_pot', 'heavy_core']


def thing(r, name, kind, at, speed, rider=None):
    data = f'Tags:[{name},t],Rotation:[{r.uniform(-180, 180):.2f}f,0f],Motion:[{",".join(f"{v:.4f}d" for v in speed)}],NoAI:1b,Silent:1b,Invulnerable:1b'
    if kind in MORE: data += ',' + MORE[kind]
    if rider: data += f',Passengers:[{{id:{rider},NoAI:1b,Silent:1b,Tags:[{name}p,t]}}]'
    return name, f'summon {kind} {at[0]:.4f} {at[1]:.4f} {at[2]:.4f} {{{data}}}'


def track(r, n):
    """A track that wanders through the box."""
    x, z, y = r.randrange(2, W - 2), r.randrange(2, W - 2), r.randrange(1, H - 3)
    d = r.choice(((1, 0), (-1, 0), (0, 1), (0, -1)))
    blocks, cells = {}, []
    for _ in range(r.randrange(8, 45)):
        if any((x, y + dy, z) in blocks for dy in (-2, -1, 0, 1, 2)) and r.random() < 0.8: break
        rail = r.choice(('rail',) * 8 + ('powered_rail',) * 3 + ('detector_rail', 'activator_rail'))
        under = r.choice(('stone',) * 7 + ('redstone_block', 'redstone_block', 'slime_block', 'soul_sand', 'ice', 'honey_block', 'oak_stairs[half=top]'))
        blocks[(x, y, z)] = rail
        blocks[(x, y - 1, z)] = under
        cells.append((x, y, z))
        if r.random() < 0.25: d = r.choice(((d[1], d[0]), (-d[1], -d[0])))
        if not 0 <= x + d[0] < W or not 0 <= z + d[1] < W: d = (d[1], d[0]) if 0 <= x + d[1] < W and 0 <= z + d[0] < W else (-d[1], -d[0])
        x, z = x + d[0], z + d[1]
        if r.random() < 0.25: y = min(H - 3, max(1, y + r.choice((-1, 1))))
    for _ in range(r.choice((0, 0, 0, 1, 2))): blocks.setdefault((r.randrange(W), r.randrange(1, H - 2), r.randrange(W)), r.choice(('stone', 'water', 'slime_block', 'hopper', 'cobweb', 'lava')))
    things = []
    for k in range(r.choice((1, 1, 2, 2, 3, 4))):
        cx, cy, cz = r.choice(cells)
        at = (cx + 0.5, cy + 0.0625, cz + 0.5) if r.random() < 0.6 else (cx + r.uniform(0.1, 0.9), cy + r.uniform(0, 0.6), cz + r.uniform(0.1, 0.9))
        kind = r.choice(CARTS) if r.random() < 0.85 else r.choice(LOOSE)
        rider = r.choice((None, None, 'pig', 'zombie', 'chicken', 'armor_stand')) if kind == 'minecart' else None
        things.append(thing(r, f't{n}x{k}', kind, at, (r.uniform(-.6, .6), r.choice((0, 0, r.uniform(-.2, .3))), r.uniform(-.6, .6)), rider))
    # First all that carries, then the rails: each looks at those that are there when it comes.
    return [(p, b) for p, b in blocks.items() if 'rail' not in b] + [(p, b) for p, b in blocks.items() if 'rail' in b], things, []


def stream(r, n):
    """A channel with water or lava at one end and whatever as its ground."""
    blocks, y = [], 1
    along = r.random() < 0.5
    turn = lambda a, b, c: (a, b, c) if along else (c, b, a)
    wide = r.choice((1, 1, 2, 3))
    grounds = [r.choice(GROUND) for _ in range(r.randrange(1, 5))]
    for a in range(W):
        if r.random() < 0.12 and y < 3: y += 1
        for c in range(-1, wide + 1):
            if c in (-1, wide):
                for h in range(6): blocks.append((turn(a, h, 5 + c), 'glass'))
            else:
                for h in range(y): blocks.append((turn(a, h, 5 + c), 'stone'))
                g = r.choice(grounds)
                blocks.append((turn(a, y, 5 + c), g))
                if r.random() < 0.15: blocks.append((turn(a, y + 1, 5 + c), r.choice(GROUND)))
    wet = r.choice(('water',) * 4 + ('lava', None))
    after = []
    if wet:
        for _ in range(r.choice((1, 1, 2, 4))): after.append((turn(r.randrange(W), min(y + r.randrange(1, 3), 5), 5 + r.randrange(wide)), wet))
    things = []
    for k in range(r.choice((1, 2, 3, 4))):
        at = turn(r.uniform(0.6, W - 0.6), y + r.uniform(1.1, 3.5), 5 + wide / 2 + r.uniform(-.2, .2))
        kind = r.choice(LOOSE)
        rider = r.choice((None, None, 'pig', 'chicken')) if kind in ('oak_boat', 'bamboo_raft') else None
        things.append(thing(r, f't{n}x{k}', kind, at, turn(r.uniform(-.8, .8), r.uniform(-.4, .4), r.uniform(-.1, .1)), rider))
    return blocks + after, things, []


def pistons(r, n):
    """Pistons that push at things, or at blocks with things on them."""
    blocks, clock, things = {}, [], []
    way = {'east': (1, 0, 0), 'west': (-1, 0, 0), 'south': (0, 0, 1), 'north': (0, 0, -1), 'up': (0, 1, 0), 'down': (0, -1, 0)}
    for x in range(W):
        for z in range(W): blocks[(x, 0, z)] = r.choice(('stone', 'stone', 'ice', 'slime_block')) if r.random() < 0.2 else 'stone'
    for k in range(r.choice((1, 2, 3, 4))):
        face = r.choice(('east', 'west', 'south', 'north', 'up', 'up', 'down'))
        d = way[face]
        p = (r.randrange(3, W - 3), r.randrange(1, 4) + 2 * (face == 'down'), r.randrange(3, W - 3))
        blocks[p] = f'{r.choice(("piston", "sticky_piston"))}[facing={face}]'
        load = [r.choice((None, 'stone', 'slime_block', 'slime_block', 'honey_block', 'honey_block', 'oak_slab', 'glass', 'tnt', 'white_carpet', 'oak_stairs')) for _ in range(r.choice((1, 1, 2, 3)))]
        for i, b in enumerate(load):
            if b: blocks[tuple(p[j] + d[j] * (i + 1) for j in range(3))] = b
        if r.random() < 0.4: blocks.setdefault((p[0] + d[0], p[1] + d[1] + (d[1] == 0), p[2] + d[2]), r.choice(('slime_block', 'honey_block', 'stone', 'oak_slab')))
        back = tuple(p[j] - d[j] for j in range(3))
        if back[1] < 0 or blocks.get(back, 'x').startswith(('piston', 'sticky')): back = (p[0], p[1], p[2] + 1) if d[2] != 1 else (p[0] + 1, p[1], p[2])
        on = r.randrange(1, 6)
        while on < 60:
            clock.append((on, back, 'redstone_block'))
            on += r.choice((1, 2, 3, 4, 7))
            clock.append((on, back, 'air'))
            on += r.choice((1, 2, 3, 5, 9))
        for i in range(r.choice((1, 2, 3))):
            far = r.randrange(1, 4)
            at = tuple(p[j] + d[j] * far + r.uniform(0.1, 0.9) for j in range(3))
            kind = r.choice([k for k in LOOSE if k not in ('item', 'experience_orb')] + CARTS)
            things.append(thing(r, f't{n}x{len(things)}', kind, (at[0], max(1.0, p[1] + d[1] * far + r.choice((0, 0, 1, 0.5))), at[2]), (0, 0, 0) if r.random() < 0.6 else (r.uniform(-.3, .3), 0.1, r.uniform(-.3, .3))))
    return list(blocks.items()), things, clock


SCENE_OF = {'track': track, 'stream': stream, 'pistons': pistons}


def plan():
    out = []
    for n in range(COUNT):
        r = random.Random(SEED * 100000 + n)
        out.append((SCENE_OF[SCENES[n % len(SCENES)]](r, n), SCENES[n % len(SCENES)]))
    return out


def run(kind, folder, where, out):
    shutil.rmtree(folder, ignore_errors=True)
    pack = f'{folder}/world/datapacks/s'
    os.makedirs(f'{pack}/data/s/function')
    open(f'{pack}/pack.mcmeta', 'w').write('{"pack": {"description": "", "min_format": 1, "max_format": 999}}')
    plans = plan()
    corner = lambda n: (n % 8 * APART + 1, BASE, n // 8 * APART + 1)
    build, go, clock = [], [], {}
    for n, ((blocks, things, beats), _) in enumerate(plans):
        if LANE and n != int(LANE): continue
        x, y, z = corner(n)
        build += [f'fill {x - 1} {y - 1} {z - 1} {x + W} {y + H} {z + W} barrier', f'fill {x} {y} {z} {x + W - 1} {y + H - 1} {z + W - 1} air']
        put = lambda p, b: f'setblock {x + p[0]} {y + p[1]} {z + p[2]} {b}'
        build += [put(p, b) for p, b in blocks if 0 <= p[0] < W and 0 <= p[1] < H and 0 <= p[2] < W]
        go += [f'execute positioned {x}.0 {y}.0 {z}.0 run ' + re.sub(r'(summon \w+) (\S+) (\S+) (\S+)', r'\1 ~\2 ~\3 ~\4', s) for _, s in things]
        for t, p, b in beats: clock.setdefault(t, []).append(put(p, b))
    files = [('build', build), ('go', go)] + [(f'at{t}', c) for t, c in clock.items()]
    for name, lines in files: open(f'{pack}/data/s/function/{name}.mcfunction', 'w').write('\n'.join(lines) + '\n')
    s = ws.Server(kind, folder, where, 'flat', 'false', packs='vanilla,minecart_improvements' if os.environ.get('NEW_CARTS') else 'vanilla')
    for c in ('spawn_mobs false', 'random_tick_speed 0', 'advance_time false', 'max_block_modifications 100000', 'max_entity_cramming 0', 'command_block_output false'): s.cmd(f'gamerule {c}')
    s.cmd('tick unfreeze')
    rows = (COUNT + 7) // 8
    for row in range(rows): s.cmd(f'forceload add 0 {row * APART} 255 {row * APART + 31}')
    for i in range(16 * rows * 2):
        for _ in range(200):
            if 'passed' in s.cmd(f'execute if loaded {i % 16 * 16} 0 {i // 16 * 16}'): break
            time.sleep(0.1)
    time.sleep(2)
    s.cmd('tick freeze')
    now = lambda: int(re.search(r'is (\d+)', s.cmd('time query gametime'))[1])

    def step(n):
        end = now() + n
        s.cmd(f'tick step {n}')
        while now() < end: time.sleep(0.005)
        time.sleep(0.02)
    if 'Failed to load function' in open(f'{folder}/server.log').read(): sys.exit(f'a function is wrong: {folder}/server.log')
    s.cmd('function s:build')
    # Water runs, sand falls and pistons rest before anything comes.
    step(60)
    s.cmd('function s:go')
    looks = range(1, 90) if LANE else (1, 2, 4, 7, 12, 20, 30, 45, 70, 110)
    for t in range(1, max(looks) + 1):
        if t in clock: s.cmd(f'function s:at{t}')
        step(1)
        if t not in looks: continue
        for i, ((_, things, _), _) in enumerate(plans):
            if LANE and i != int(LANE): continue
            for name, said in things:
                for who in (name, name + 'p') if 'Passengers' in said else (name,):
                    got = s.cmd(f'data get entity @e[tag={who},limit=1]')
                    if ' data: ' not in got:
                        out[(t, who)] = 'gone'
                        continue
                    f = dict(ws.flat(ws.snbt(ws.data(got))))
                    x, y, z = corner(i)
                    nums = lambda p, but=(0, 0, 0): ' '.join(f'{float(v) - b:.5f}' for v, b in zip(re.findall(r'-?\d+\.?\d*(?:E-?\d+)?(?=[dfDF]?\b)', f.get(p, '')), but))
                    out[(t, who)] = f'at {nums(".Pos", (x, y, z))} moving {nums(".Motion")} looking {nums(".Rotation")} ground {f.get(".OnGround", "")} fallen {nums(".fall_distance", (0,))}'
                    if os.environ.get('RAW'): out[(t, who)] += ' ' + ' '.join(f'{k[1:]}={v}' for k, v in f.items() if re.match(os.environ['RAW'], k[1:]))
    s.stop()


def near(x, y):
    x, y = (v.replace('looking -180.00000', 'looking 180.00000') for v in (x, y))
    a, b = re.split(r'(-?\d+\.\d+)', x), re.split(r'(-?\d+\.\d+)', y)
    return len(a) == len(b) and all(p == q or i % 2 and abs(float(p) - float(q)) < 0.0002 for i, (p, q) in enumerate(zip(a, b)))


def main():
    work, vanilla, flint = sys.argv[1:4]
    a, b, twin = {}, {}, {}
    jobs = [threading.Thread(target=run, args=j) for j in (('vanilla', f'{work}/vanilla', vanilla, a), ('twin', f'{work}/twin', vanilla, twin), ('flint', f'{work}/flint', flint, b))]
    for j in jobs: j.start()
    for j in jobs: j.join()
    plans, lanes, dice = plan(), {}, set()
    for k in a:
        n = int(re.findall(r'\d+', k[1])[0])
        # (One that rolled dice may have shoved the others of its lane.)
        if not near(a[k], twin.get(k, 'nothing')): dice.add(n)
        if n in dice: continue
        if not near(a[k], b.get(k, 'nothing')) or LANE and os.environ.get('SHOW'): lanes.setdefault(n, []).append(k)
    for n, ks in lanes.items():
        (blocks, things, beats), scene = plans[n]
        first = ks[0][0]
        print(f'lane {n} ({scene}), from tick {first}')
        for t, who in ks:
            if t != first and not LANE: continue
            print(f'  {t} {who} {dict(things)[who.rstrip("p")].split()[1]}\n    vanilla {a[(t, who)]}\n    flint   {b.get((t, who))}')
    if LANE and lanes: print(*plans[int(LANE)][0], sep='\n')
    print(f'seed {SEED}: {len(lanes)} of {COUNT} lanes differ, dice in {len(dice)}, {len(a)} looks')


if __name__ == '__main__':
    main()
