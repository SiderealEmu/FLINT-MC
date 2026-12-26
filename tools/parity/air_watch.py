#!/usr/bin/env python3
"""Does a Java player see the same biomes with `plain_high_air` as without it?

  air_watch.py FLINT CACHE WORLD OUT [places] [seed] [port]

Two servers run the same saved world, one with the setting off, one with it on. A spectator goes to the same places on
both, low and high up, flies on up and down from there, and blocks are placed high in the air, near and far. Wherever the
game looks at biomes both clients have to know the same ones: within 32 blocks of the player's eyes, and up to 7 blocks
beside any block, at its height. CACHE: a server's `cache` folder.
"""
import os
import random
import shutil
import struct
import sys
import time

import numpy as np

import buried_watch as bw
from buried_watch import ALL, LOW, Looker, cells, rvi

CHUNK, BIOMES = 47, 14


class Biomes(Looker):
    """A client that keeps the biomes it is told of as well."""

    def __init__(self, name, out):
        self.biomes, self.again, self.sizes = {}, 0, []
        super().__init__(name, out)

    def read(self, x, z, data, i, blocks):
        c = np.empty((ALL * 16, 16, 16), np.uint16)
        for s in range(ALL):
            if blocks: _, i = cells(data, i + 4)
            v, i = cells(data, i)
            c[s * 16:s * 16 + 16] = v.reshape(16, 16, 16)
        self.biomes[x, z] = c
        return i

    def on_packet(self, pid, data):
        if self.state == 'play' and pid == CHUNK:
            x, z = struct.unpack('>ii', data[:8])
            n, i = rvi(data, 8)
            for _ in range(n):
                _, i = rvi(data, i)
                n, i = rvi(data, i)
                i += 8 * n
            _, i = rvi(data, i)
            self.read(x, z, data, i, True)
        if self.state == 'play' and pid == BIOMES:
            n, i = rvi(data, 0)
            for _ in range(n):
                z, x = struct.unpack('>ii', data[i:i + 8])
                _, i = rvi(data, i + 8)
                i = self.read(x, z, data, i, False)
                self.again += 1
            return
        super().on_packet(pid, data)

    def box(self, x0, z0, x1, z1):
        a = np.full((2, ALL * 16, (z1 - z0 + 1) * 16, (x1 - x0 + 1) * 16), 65535, np.uint16)
        for k, all_ in enumerate((self.land, self.biomes)):
            for (x, z), c in all_.items():
                if (x, z) in self.land and x0 <= x <= x1 and z0 <= z <= z1:
                    a[k][:, (z - z0) * 16:(z - z0) * 16 + 16, (x - x0) * 16:(x - x0) * 16 + 16] = c
        return a


def beside(there, r):
    """What is at most so far beside one of these, at the same height."""
    for axis in (1, 2):
        n = np.cumsum(np.pad(there.astype(np.int32), [(r + 1, r) if a == axis else (0, 0) for a in range(3)]), axis)
        size = there.shape[axis]
        there = np.take(n, range(2 * r + 1, 2 * r + 1 + size), axis) > np.take(n, range(size), axis)
    return there


def main():
    a = sys.argv
    flint, cache, world, out = a[1:5]
    places, seed, port = (int(a[i]) if len(a) > i else d for i, d in ((5, 20), (6, 1), (7, 27600)))
    r = random.Random(seed)
    shutil.rmtree(out, ignore_errors=True)
    both = [bw.Server(flint, cache, world, f'{out}/{how}', port + i * 10, 'true', f'plain_high_air = {how}\n', Biomes) for i, how in enumerate(['false', 'true'])]
    a, b = (s.c for s in both)
    wrong = looked = left = 0

    def pump(secs):
        end = time.time() + secs
        while time.time() < end:
            for s in both: s.c.pump(0)

    def say(c):
        for s in both:
            for _ in range(100):
                if 'not loaded' not in s.rc.cmd(c): break
                pump(0.05)

    def compare(what, all_=True):
        nonlocal wrong, looked, left
        x, y, z = (int(v // 1) for v in a.pos)
        y += 1
        d = 16 * bw.VIEW + 48 if all_ else 48
        at = (x - d) >> 4, (z - d) >> 4, (x + d) >> 4, (z + d) >> 4
        p, q = a.box(*at), b.box(*at)
        have = (p[1] != 65535) & (q[1] != 65535)
        ys, zs, xs = np.ogrid[:p.shape[1], :p.shape[2], :p.shape[3]]
        look = np.maximum(np.maximum(abs(ys + LOW - y), abs(zs + at[1] * 16 - z)), abs(xs + at[0] * 16 - x)) <= 32
        # (While blocks are on their way to one of them only, what both have counts.)
        if all_: look |= beside(((p[0] != 0) & (p[0] != 65535)) & ((q[0] != 0) & (q[0] != 65535)), 7)
        differ = (p[1] != q[1]) & have
        looked += int((look & have).sum())
        left += int((differ & ~look).sum())
        bad = np.argwhere(differ & look)
        if len(bad):
            wrong += 1
            i = tuple(bad[0])
            print(f'{what} at {x} {y} {z}: {len(bad)} biomes are another, such as at {i[2] + at[0] * 16} {i[0] + LOW} {i[1] + at[1] * 16}: {p[1][i]}, told {q[1][i]}', flush=True)

    for c in ('gamerule random_tick_speed 0', 'gamerule spawn_mobs false', 'tick freeze'): say(c)
    for n in range(places):
        x, y, z = r.randrange(-80, 80), r.choice([r.randrange(-60, 90), r.randrange(90, 300)]), r.randrange(-80, 80)
        say(f'tp Looker {x} {y} {z}')
        for _ in range(8):
            ax, ay, az = x + r.randrange(-70, 70), r.randrange(60, 300), z + r.randrange(-70, 70)
            say(f'fill {ax} {ay} {az} {ax + r.randrange(3)} {ay + r.randrange(2)} {az + r.randrange(3)} grass_block')
            pump(r.random() * 0.03)
        had = None
        while had != (had := (len(a.land), len(b.land), a.told, b.told, b.again)): pump(1.0)
        compare('standing')
        way = [r.uniform(-1.5, 1.5), r.uniform(-1.5, 1.5), r.uniform(-1.5, 1.5)]
        for step in range(60):
            for c in (a, b):
                px, py, pz = c.pos
                c.move(px + way[0], min(310, max(-60, py + way[1])), pz + way[2], False)
            pump(0.05)
            if step % 5 == 0: compare('flying', False)
        print(f'place {n}: {looked:,} places looked at, {left:,} others differ; {b.again} chunks told of again', flush=True)
    print(f'{places} places, {wrong} looks wrong')
    sys.exit(wrong > 0 or left == 0)


if __name__ == '__main__': main()
