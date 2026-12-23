#!/usr/bin/env python3
"""Things sent through random Nether portals, on vanilla and on Flint: where do they come out?

  portal_fuzz.py WORK_DIR VANILLA_DIR FLINT_BINARY [SEED] [COUNT]

Portals of every size and both directions stand at random heights in both worlds, some with another near where they
lead, some with nothing (then one is made). Into each go things that move and look at random. Told is whatever ends up
in another place, turned or moving otherwise. SHOW=1: tell every journey. NEW_LAND=1: the Nether is not made beforehand.
"""
import os
import random
import re
import shutil
import sys
import threading
import time

import world_swap as ws

ws.PORTS.update({'vanilla': (29554, 29555), 'flint': (29556, 29557)})
SEED, COUNT = (int(sys.argv[n]) if len(sys.argv) > n else d for n, d in ((4, 1), (5, 40)))
KINDS = ['item', 'cow', 'chicken', 'horse', 'spider', 'slime', 'ghast', 'iron_golem', 'minecart', 'oak_boat', 'oak_chest_boat', 'armor_stand', 'arrow', 'tnt', 'experience_orb',
         'falling_block', 'zombie', 'villager', 'hoglin', 'silverfish', 'snowball', 'ender_pearl', 'cat', 'ravager', 'bee', 'camel', 'chest_minecart', 'splash_potion', 'trident']
MORE = {'item': 'Item:{id:stone}', 'falling_block': 'BlockState:{Name:sand}', 'slime': 'Size:3', 'tnt': 'fuse:400', 'experience_orb': 'Value:3'}
WORLDS = ('overworld', 'the_nether')


def plan():
    """[(which world, [portals: world, corner, along x, width, height], [things: kind, place, data])]"""
    r = random.Random(SEED)
    out = []
    for n in range(COUNT):
        here = r.random() < 0.4
        # (Lanes far enough apart that their portals don't find each other: 16 Nether blocks are searched.)
        nx, nz = (n % 8 - 4) * 60 + r.randrange(-6, 7), (n // 8 - 3) * 60 + r.randrange(-6, 7)
        place = lambda nether, dx, dz: (nx + dx, r.randrange(32, 112), nz + dz) if nether else ((nx + dx) * 8 + r.randrange(8), r.randrange(-58, 250), (nz + dz) * 8 + r.randrange(8))

        def portal(nether, dx=0, dz=0):
            x, y, z = place(nether, dx, dz)
            w = r.choice((2, 2, 2, 3, 4, 7, 21) if not nether else (2, 2, 3, 5))
            h = r.choice((3, 3, 3, 4, 5, 9))
            if nether: h = min(h, 5)
            return WORLDS[nether], (x, y, z), r.random() < 0.5, w, h
        ports = [portal(here)]
        for _ in range(r.choice((0, 0, 1, 1, 2, 3))): ports.append(portal(not here, r.randrange(-14, 15), r.randrange(-14, 15)))
        w0, (x, y, z), along, w, h = ports[0]
        things = []
        for k in range(r.choice((1, 1, 2))):
            kind = r.choice(KINDS)
            a, b = r.uniform(0.2, w - 0.2), r.uniform(0, max(0.1, h - 1.5)) if r.random() < 0.5 else 0
            off = r.uniform(0.2, 0.8)
            at = (x + a, y + b, z + off) if along else (x + off, y + b, z + a)
            data = f'Tags:[t{n}x{k},t],Rotation:[{r.uniform(-180, 180):.2f}f,{r.uniform(-60, 60):.2f}f],Motion:[{r.uniform(-.3, .3):.3f}d,{r.uniform(-.1, .3):.3f}d,{r.uniform(-.3, .3):.3f}d],NoAI:1b,Silent:1b'
            if kind in MORE: data += ',' + MORE[kind]
            if kind in ('horse', 'minecart', 'oak_boat', 'camel') and r.random() < 0.5: data += f',Passengers:[{{id:{r.choice(("pig", "zombie", "chicken"))},NoAI:1b,Tags:[t{n}x{k}p,t]}}]'
            things.append((kind, at, data))
        out.append((ports, things))
    return out


def run(kind, folder, where, out):
    shutil.rmtree(folder, ignore_errors=True)
    pack = f'{folder}/world/datapacks/s'
    os.makedirs(f'{pack}/data/s/function')
    open(f'{pack}/pack.mcmeta', 'w').write('{"pack": {"description": "", "min_format": 1, "max_format": 999}}')
    plans = plan()
    build, go, chunks = [], [], {w: set() for w in WORLDS}
    for ports, things in plans:
        for world, (x, y, z), along, w, h in ports:
            dx, dz = (w, 0) if along else (0, w)
            q = f'execute in {world} run '
            # Room around it, or it would be cut by the land.
            room = 1
            build.append(f'{q}fill {x - 1 - room * (not along)} {y - 1} {z - 1 - room * along} {x + dx + room * (not along)} {y + h} {z + dz + room * along} air')
            build.append(f'{q}fill {x - along} {y - 1} {z - (not along)} {x + (w if along else 0)} {y + h} {z + (0 if along else w)} obsidian')
            build.append(f'{q}fill {x} {y} {z} {x + (w - 1 if along else 0)} {y + h - 1} {z + (0 if along else w - 1)} nether_portal[axis={"x" if along else "z"}]')
            for cx in range((x - 2) >> 4, (x + dx + 2 >> 4) + 1):
                for cz in range((z - 2) >> 4, (z + dz + 2 >> 4) + 1): chunks[world].add((cx, cz))
        # Where it leads in the Nether is made beforehand: Flint's travellers wait for new land, vanilla's server does.
        (x, _, z), at_ = ports[0][1], ports[0][0]
        if at_ == WORLDS[0] and not os.environ.get('NEW_LAND'): chunks[WORLDS[1]] |= {((x >> 7) + dx, (z >> 7) + dz) for dx in range(-2, 3) for dz in range(-2, 3)}
        for what, at, data in things: go.append(f'execute in {ports[0][0]} run summon {what} {at[0]:.3f} {at[1]:.3f} {at[2]:.3f} {{{data}}}')
    for name, lines in (('build', build), ('go', go)): open(f'{pack}/data/s/function/{name}.mcfunction', 'w').write('\n'.join(lines) + '\n')
    s = ws.Server(kind, folder, where, 'flat', 'false')
    for c in ('spawn_mobs false', 'random_tick_speed 0', 'advance_time false', 'max_block_modifications 100000'): s.cmd(f'gamerule {c}')
    s.cmd('tick unfreeze')
    for w in WORLDS:
        for x, z in sorted(chunks[w]): s.cmd(f'execute in {w} run forceload add {x * 16} {z * 16}')
    # Till all is there: the last chunks are asked for.
    for w in WORLDS:
        for x, z in sorted(chunks[w]):
            for _ in range(200):
                if 'passed' in s.cmd(f'execute in {w} if loaded {x * 16} 0 {z * 16}'): break
                time.sleep(0.1)
    time.sleep(2)
    s.cmd('tick freeze')
    now = lambda: int(re.search(r'is (\d+)', s.cmd('time query gametime'))[1])

    def step(n):
        end = now() + n
        s.cmd(f'tick step {n}')
        while now() < end: time.sleep(0.02)
        time.sleep(0.1)
    if 'Failed to load function' in open(f'{folder}/server.log').read(): sys.exit(f'a function is wrong: {folder}/server.log')
    s.cmd('function s:build')
    step(1)
    s.cmd('function s:go')
    done = 0
    for n in (1, 1, 6):
        step(n)
        done += n
        for i, (ports, things) in enumerate(plans):
            for k in range(len(things)):
                for t in (f't{i}x{k}', f't{i}x{k}p'):
                    if t.endswith('p') and 'Passengers' not in things[k][2]: continue
                    for w in WORLDS:
                        got = s.cmd(f'execute in {w} run execute as @e[tag={t},x=0,distance=0..] run data get entity @s')
                        if ' data: ' not in got: continue
                        f = dict(ws.flat(ws.snbt(ws.data(got))))
                        nums = lambda p: ' '.join(f'{float(v):.4f}' for v in re.findall(r'-?\d+\.?\d*(?:E-?\d+)?(?=[dfDF]?\b)', f.get(p, '')))
                        out[(done, t)] = f'{w} at {nums(".Pos")} moving {nums(".Motion")} looking {nums(".Rotation")} cooldown {f.get(".PortalCooldown", "")}'
                        break
                    else: out[(done, t)] = 'gone'
    s.stop()


def near(x, y):
    a, b = re.split(r'(-?\d+\.\d+)', x), re.split(r'(-?\d+\.\d+)', y)
    return len(a) == len(b) and all(p == q or i % 2 and abs(float(p) - float(q)) < 0.002 for i, (p, q) in enumerate(zip(a, b)))


def main():
    work, vanilla, flint = sys.argv[1:4]
    a, b = {}, {}
    jobs = [threading.Thread(target=run, args=j) for j in (('vanilla', f'{work}/vanilla', vanilla, a), ('flint', f'{work}/flint', flint, b))]
    for j in jobs: j.start()
    for j in jobs: j.join()
    plans, odd, told = plan(), 0, set()
    for k in a:
        n, i = (int(v) for v in re.findall(r'\d+', k[1])[:2])
        same = near(a[k], b.get(k, 'nothing'))
        odd += not same
        if same and not os.environ.get('SHOW') or k[1] in told: continue
        told.add(k[1])
        print(f'{k[1]} after {k[0]}: {plans[n][1][i][0]} {" ".join(f"{v:.2f}" for v in plans[n][1][i][1])}, portals {plans[n][0]}\n    vanilla {a[k]}\n    flint   {b.get(k)}')
    print(f'seed {SEED}: {odd} of {len(a)} differ')


if __name__ == '__main__':
    main()
