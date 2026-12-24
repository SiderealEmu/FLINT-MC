#!/usr/bin/env python3
"""Does a Java player who goes about know the same land, and see the same light, as one who has just come?

  roam_watch.py PORT:RCON PASSWORD OUT CLASSPATH [seed] [seconds] [far]

A player flies to and fro around one place, over chunk borders and back, now and then further away (`far`: a
chance in percent, 3 as a rule), while blocks and lamps come and go around them, in view and just out of it.
Then all stands still, a second one joins at the same place, and ClientLight.java works out with vanilla's own light
engine what each of them sees: blocks and light have to be the same. CLASSPATH: vanilla's server jar, its libraries
and the folder ClientLight.java and HashItems.java were compiled to.

The server: creative, offline, no spawn protection, a small view distance (4: the edge is near), RCON. Works with
vanilla as well, whose players get some light wrong at the edge too: compare with that.
FORCE=1 keeps all the land around loaded, so that blocks also change where the server would have let go of it.
"""
import os
import random
import shutil
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, '..')]
import javabot
from vanilla_run import Rcon

VIEW = 10
BRIGHT = ['glowstone', 'sea_lantern', 'torch', 'lava', 'redstone_lamp[lit=true]', 'end_rod']
PLAIN = ['stone', 'glass', 'oak_leaves[persistent=true]', 'stone_slab', 'air', 'air', 'air']


class Client(javabot.Client):
    """One that says how far it sees, as every real one does (vanilla takes 2 otherwise)."""

    def on_packet(self, pid, data):
        joins = self.state == 'login' and pid == 2
        super().on_packet(pid, data)
        if joins: self.send(0, javabot.st('en_us') + bytes([VIEW]) + b'\0\1\x7f\1\0\1\0')


def main():
    a = sys.argv
    (port, rcon), password, out, cp = a[1].split(':'), a[2], a[3], a[4]
    seed, secs, far = (int(a[i]) if len(a) > i else d for i, d in ((5, 1), (6, 60), (7, 3)))
    r = random.Random(seed)
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out)
    rc = Rcon(int(rcon), password)
    for c in ('tick unfreeze', 'gamerule spawn_mobs false', 'kill @e[type=!player]', 'weather clear'): rc.cmd(c)
    javabot.setup('127.0.0.1', int(port), out, {})
    who = Client('Roamer', out + '/roamer')
    who.pump(4)
    hx, hz, y = seed * 1000 % 7 * 160 + 8, 0, 140
    if os.environ.get('FORCE'):
        for i in range(4): rc.cmd(f'forceload add {hx - 160 + i % 2 * 160} {hz - 160 + i // 2 * 160} {hx - 1 + i % 2 * 160} {hz - 1 + i // 2 * 160}')
    rc.cmd(f'tp Roamer {hx} {y} {hz}')
    who.pump(6)
    goal, end, n = (hx, hz), time.time() + secs, 0
    while time.time() < end:
        x, _, z = who.pos  # (A server may have put it back.)
        d = ((goal[0] - x) ** 2 + (goal[1] - z) ** 2) ** 0.5
        if d < 0.5:
            w = 120 if r.randrange(100) < far else 24
            goal = hx + r.uniform(-w, w), hz + r.uniform(-w, w)
            if r.randrange(100) < far:  # as with a pearl or a command
                rc.cmd(f'tp Roamer {goal[0]!r} {y} {goal[1]!r}')
                who.pump(0.3)
        else:
            x, z = x + (goal[0] - x) / d * min(d, 0.5), z + (goal[1] - z) / d * min(d, 0.5)
            who.move(x, y, z, False)
        n += 1
        if n % 3 == 0:
            bx, bz = (int(v) + r.choice([-1, 1]) * r.randrange(0, 140) for v in (x, z))
            by, what = r.randrange(62, 130), r.choice(r.choice([BRIGHT, PLAIN]))
            if r.randrange(4) == 0:
                w, h, l = r.choice([(12, 0, 12), (0, 20, 12), (12, 20, 0), (4, 4, 4)])
                rc.cmd(f'fill {bx} {by} {bz} {bx + w} {by + h} {bz + l} {r.choice(PLAIN)}')
            else: rc.cmd(f'setblock {bx} {by} {bz} {what}')
        who.pump(0.05)
    rc.cmd('tick freeze')
    who.pump(3)
    x, _, z = who.pos
    other = Client('Newcomer', out + '/newcomer')
    other.pump(1)
    rc.cmd(f'tp Newcomer {x!r} {y} {z!r}')
    who.pump(0.5)
    other.pump(8)
    who.pump(1)
    who.close()
    other.close()
    sys.exit(subprocess.run([os.environ.get('JAVA', 'java'), '-Xmx3G', '-cp', cp, 'ClientLight', out + '/roamer', out + '/newcomer'], stderr=subprocess.DEVNULL).returncode)


main()
