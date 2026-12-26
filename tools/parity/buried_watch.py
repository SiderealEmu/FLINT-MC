#!/usr/bin/env python3
"""Does a Java player see the same world with `plain_buried_rock` as without it?

  buried_watch.py FLINT CACHE WORLD BLOCKS.JSON OUT [places] [seed] [port]

Two servers run the same saved world, one with the setting off, one with it on. A spectator goes to the same places on
both, in the air and in the rock, while the same holes are made and filled around them, and flies on through whatever is
there. Every block both clients hold is compared: within 10 blocks of the player all of them have to be the same, also
while they fly; further away rock may differ where nothing but rock is around it. CACHE: a server's `cache` folder;
BLOCKS.JSON: the block report of vanilla's data generator.
"""
import atexit
import json
import os
import random
import re
import shutil
import socket
import struct
import subprocess
import sys
import time

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import javabot
from javabot import rvi
from vanilla_run import Rcon

VIEW, LOW, HIGH = 5, -64, 320
ALL = (HIGH - LOW) // 16


def rock_states(report):
    """What a server may leave out: the list of src/world/buried.rs."""
    src = open(os.path.join(HERE, '../../src/world/buried.rs')).read()
    names = re.findall(r'"(\w+)"', re.search(r'const ROCK: &\[&str\] = &\[(.*?)\];', src, re.S)[1])
    blocks = json.load(open(report))
    rock = np.zeros(1 << 16, bool)
    for n in names:
        for s in blocks['minecraft:' + n]['states']: rock[s['id']] = True
    return rock, {s['id']: n for n, b in blocks.items() for s in b['states']}


def cells(b, i, count=4096):
    bits = b[i]
    i += 1
    if bits == 0:
        v, i = rvi(b, i)
        return np.full(count, v, np.uint16), i
    pal = None
    if bits <= 8:
        n, i = rvi(b, i)
        pal = []
        for _ in range(n):
            v, i = rvi(b, i)
            pal.append(v)
    per = 64 // bits
    n = (count + per - 1) // per
    longs = np.frombuffer(b, '>u8', n, i).astype(np.uint64)
    at = np.arange(per, dtype=np.uint64) * np.uint64(bits)
    v = ((longs[:, None] >> at) & np.uint64((1 << bits) - 1)).reshape(-1)[:count].astype(np.uint16)
    return (np.array(pal, np.uint16)[v] if pal else v), i + 8 * n


class Looker(javabot.Client):
    """A client that keeps the blocks it is told of, and no packets."""

    def __init__(self, name, out):
        self.land, self.told = {}, 0
        super().__init__(name, out)

    def pump(self, secs):
        end = time.time() + secs
        while True:
            try:
                d = self.sock.recv(1 << 18)
                if not d: raise EOFError
                self.buf += d
            except socket.timeout: pass
            for pid, data in self.frames(): self.on_packet(pid, data)
            if time.time() >= end: return

    def set(self, p, state):
        c = self.land.get((p[0] >> 4, p[2] >> 4))
        if c is not None:
            c[p[1] - LOW, p[2] & 15, p[0] & 15] = state
            self.told += 1

    def on_packet(self, pid, data):
        joins = self.state == 'login' and pid == 2
        if self.state == 'play' and pid == 47:
            x, z = struct.unpack('>ii', data[:8])
            n, i = rvi(data, 8)
            for _ in range(n):
                _, i = rvi(data, i)
                n, i = rvi(data, i)
                i += 8 * n
            _, i = rvi(data, i)
            c = np.empty((ALL * 16, 16, 16), np.uint16)
            for s in range(ALL):
                v, i = cells(data, i + 4)
                c[s * 16:s * 16 + 16] = v.reshape(16, 16, 16)
                _, i = cells(data, i)
            self.land[x, z] = c
            return
        if self.state == 'play' and pid == 39:
            z, x = struct.unpack('>ii', data[:8])
            self.land.pop((x, z), None)
            return
        super().on_packet(pid, data)
        if joins: self.send(0, javabot.st('en_us') + bytes([VIEW]) + b'\0\1\x7f\1\0\1\0')
        for e in self.events:
            if e[0] == 'block_update': self.set(e[1], e[2])
        self.events.clear()

    def box(self, x0, z0, x1, z1):
        """The blocks of these chunks, in one piece; 65535 where there are none."""
        a = np.full((ALL * 16, (z1 - z0 + 1) * 16, (x1 - x0 + 1) * 16), 65535, np.uint16)
        for (x, z), c in self.land.items():
            if x0 <= x <= x1 and z0 <= z <= z1: a[:, (z - z0) * 16:(z - z0) * 16 + 16, (x - x0) * 16:(x - x0) * 16 + 16] = c
        return a


def hidden(a, rock):
    r = rock[a] | (a == 65535)
    r = np.pad(r, 1, constant_values=True)
    return r[1:-1, 1:-1, 1:-1] & r[:-2, 1:-1, 1:-1] & r[2:, 1:-1, 1:-1] & r[1:-1, :-2, 1:-1] & r[1:-1, 2:, 1:-1] & r[1:-1, 1:-1, :-2] & r[1:-1, 1:-1, 2:]


class Server:
    def __init__(self, flint, cache, world, out, port, how, java='', looker=Looker):
        self.dir = out
        os.makedirs(out)
        os.symlink(os.path.abspath(cache), out + '/cache')
        shutil.copytree(world, out + '/world')
        # (`BEFORE=1`: the server is older than the setting and does not know it.)
        line = '' if os.environ.get('BEFORE') and how == 'false' else f'plain_buried_rock = {how}\n'
        with open(out + '/flint.toml', 'w') as f:
            f.write(f'online_mode = false\nlevel_type = "normal"\nseed = "12345"\ngamemode = "spectator"\nview_distance = {VIEW}\n'
                    f'allow_flight = true\nfit_to_machine = false\n{line}[java]\nbind = "127.0.0.1:{port}"\n{java}[bedrock]\nenabled = false\n[tuning]\nadaptive = false\n[anticheat]\nenabled = false\n[far_terrain]\nenabled = false\n'
                    f'[rcon]\nenabled = true\nbind = "127.0.0.1:{port + 1}"\npassword = "watch"\n')
        self.p = subprocess.Popen([os.path.abspath(flint)], cwd=out, stdin=subprocess.DEVNULL, stdout=open(out + '/log', 'w'), stderr=subprocess.STDOUT)
        atexit.register(self.p.terminate)
        for _ in range(100):
            time.sleep(0.2)
            try: self.rc = Rcon(port + 1, 'watch')
            except OSError: continue
            break
        javabot.setup('127.0.0.1', port, out, {})
        self.c = looker('Looker', out)
        self.c.pump(2)


def main():
    a = sys.argv
    flint, cache, world, report, out = a[1:6]
    places, seed, port = (int(a[i]) if len(a) > i else d for i, d in ((6, 20), (7, 1), (8, 27500)))
    rock, names = rock_states(report)
    r = random.Random(seed)
    shutil.rmtree(out, ignore_errors=True)
    both = [Server(flint, cache, world, f'{out}/{how}', port + i * 10, how) for i, how in enumerate(['false', os.environ.get('SECOND', 'true')])]
    a, b = (s.c for s in both)
    wrong = left = seen = near = 0
    pairs = {}

    def say(c):
        """On both; again on one whose land there is not loaded yet."""
        for s in both:
            for _ in range(100):
                if 'not loaded' not in s.rc.cmd(c): break
                pump(0.05)
            else: print('never loaded:', c)

    def pump(secs):
        end = time.time() + secs
        while time.time() < end:
            for s in both: s.c.pump(0)

    def compare(what, around=None):
        """All blocks, or those within so many blocks of the player."""
        nonlocal wrong, left, seen, near
        x, y, z = (int(v // 1) for v in a.pos)
        d = (around or 16 * VIEW + 48) + 16
        at = (x - d) >> 4, (z - d) >> 4, (x + d) >> 4, (z + d) >> 4
        p, q = a.box(*at), b.box(*at)
        both_have = (p != 65535) & (q != 65535)
        differ = (p != q) & both_have
        ys, zs, xs = np.ogrid[:p.shape[0], :p.shape[1], :p.shape[2]]
        off = np.maximum(np.maximum(abs(ys + LOW - y), abs(zs + at[1] * 16 - z)), abs(xs + at[0] * 16 - x))
        if around:
            both_have &= off <= around
            differ &= off <= around
            near += int(both_have.sum())
        else: seen += int(both_have.sum())
        if not differ.any(): return
        both_rock = rock[p] & rock[q]
        for i in np.argwhere(differ & ~both_rock):
            k = names[p[tuple(i)]], names[q[tuple(i)]]
            pairs[k] = pairs.get(k, 0) + 1
        ok = (off > 10) & hidden(p, rock) & hidden(q, rock)
        left += int((differ & both_rock & ok).sum())
        bad = np.argwhere(differ & both_rock & ~ok)
        if len(bad):
            wrong += 1
            i = tuple(bad[0])
            print(f'{what} at {x} {y} {z}: {len(bad)} blocks are seen as they are not, such as {i[2] + at[0] * 16} {i[0] + LOW} {i[1] + at[1] * 16} '
                  f'({off[i]} blocks away): {names[p[i]]}, told {names[q[i]]}', flush=True)

    for c in ('gamerule random_tick_speed 0', 'gamerule spawn_mobs false', 'tick freeze'): say(c)
    for n in range(places):
        x, y, z = r.randrange(-80, 80), r.randrange(-60, 90), r.randrange(-80, 80)
        say(f'tp Looker {x} {y} {z}')
        for _ in range(30):
            ax, ay, az = x + r.randrange(-30, 30), max(-64, y + r.randrange(-15, 15)), z + r.randrange(-30, 30)
            say(f'fill {ax} {ay} {az} {ax + r.randrange(5)} {ay + r.randrange(5)} {az + r.randrange(5)} {r.choice(["air", "air", "glass", "iron_ore", "stone"])}')
            pump(r.random() * 0.03)
        had = None
        while had != (had := (len(a.land), len(b.land), a.told, b.told)): pump(1.0)
        compare('standing')
        # On through whatever is there, as fast as a spectator flies: what is near is right all the while.
        way = [r.uniform(-1, 1), r.uniform(-0.4, 0.4), r.uniform(-1, 1)]
        for step in range(60):
            for c in (a, b):
                px, py, pz = c.pos
                c.move(px + way[0], min(200, max(-60, py + way[1])), pz + way[2], False)
            pump(0.05)
            if step % 5 == 0: compare('flying', 6)
        print(f'place {n}: {seen:,} blocks compared, {near:,} while flying, {left:,} hidden ones differ', flush=True)
    print(f'{places} places, {wrong} looks wrong; differs for other reasons: {sorted(pairs.items(), key=lambda v: -v[1])[:12]}')
    sys.exit(wrong > 0)


if __name__ == '__main__': main()
