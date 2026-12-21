#!/usr/bin/env python3
# How one Java player sees another move (vanilla `ServerEntity` for players): bot A walks a
# circle, jumps, lands and stands still; bot B rebuilds A's position from what it is sent
# (ADD_ENTITY, ENTITY_POSITION_SYNC and the relative MOVE_ENTITY packets) and checks it
# matches A's real position after each part. Also prints how many packets of each kind B
# got about A, to compare with a vanilla server.
#
# Use: player_moves_bot.py host port outdir   (offline mode, creative, flat world)
import sys, math, struct, time
sys.path.insert(0, __import__('os').path.dirname(__file__))
import javabot as jb
from javabot import rvi

host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
jb.setup(host, port, out, {})
NAMES = {1: 'add_entity', 36: 'position_sync', 55: 'move_pos', 56: 'move_pos_rot', 58: 'move_rot', 86: 'rotate_head'}
enc = lambda v: math.floor(v * 4096 + 0.5)

class Watcher(jb.Client):
    def __init__(self, name, outdir):
        super().__init__(name, outdir)
        self.at = {}
        self.counts = {}

    def on_packet(self, pid, data):
        super().on_packet(pid, data)
        if self.state != 'play' or pid not in NAMES:
            return
        eid, j = rvi(data, 0)
        c = self.counts.setdefault(eid, {})
        c[NAMES[pid]] = c.get(NAMES[pid], 0) + 1
        if pid == 1:
            j += 16
            _, j = rvi(data, j)
            self.at[eid] = [enc(v) for v in struct.unpack('>ddd', data[j:j + 24])]
        elif pid == 36:
            p, j = jb.read_path(data, j)
            self.at[eid] = [enc(v) for v in p]
        elif pid in (55, 56) and eid in self.at:
            d, _, j = jb.read_delta(data, j)
            self.at[eid] = [a + round(x * 4096) for a, x in zip(self.at[eid], d)]

def join(cls, name):
    c = cls(name, f'{out}/{name}')
    for _ in range(80):
        c.pump(0.05)
        if c.pos and c.id:
            break
    c.pump(0.4)
    return c

a = join(jb.Client, 'Walker')
b = join(Watcher, 'Watcher')
for _ in range(10):
    a.pump(0.05); b.pump(0.05)
x0, y0, z0 = a.pos

def step(x, y, z, yaw, ground=True):
    a.pos = [x, y, z]
    a.send(31, struct.pack('>dddffB', x, y, z, yaw, 0.0, 1 if ground else 0))
    a.send(13)
    a.pump(0.025); b.pump(0.025)

def settle():
    for _ in range(12):
        a.pump(0.025); b.pump(0.025)

def check(what):
    got = b.at.get(a.id)
    want = [enc(v) for v in a.pos]
    off = None if got is None else max(abs(g - w) for g, w in zip(got, want)) / 4096
    return jb.expect(off is not None and off <= 1 / 4096, f'{what}: watcher has the walker within 1/4096 block (off by {off})')

ok = check('joined')
before = dict(b.counts.get(a.id, {}))
t0 = time.time()
for i in range(120):  # 6 s walking a circle (about 4.3 blocks/s), turning as it goes
    ang = i * 0.07
    step(x0 + 3 * math.sin(ang), y0, z0 + 3 * (1 - math.cos(ang)), math.degrees(ang) % 360)
walk_s = time.time() - t0
settle()
ok &= check('walked a circle')
walked = {k: v - before.get(k, 0) for k, v in b.counts.get(a.id, {}).items()}
print('packets about the walker while walking', f'{walk_s:.1f} s:', dict(sorted(walked.items())))
x, z = a.pos[0], a.pos[2]
for i, dy in enumerate([0.42, 0.75, 1.0, 1.17, 1.25, 1.24, 1.17, 1.02, 0.8, 0.5, 0.15]):
    step(x, y0 + dy, z, 0.0, ground=False)
step(x, y0, z, 0.0, ground=True)
settle()
ok &= check('jumped and landed')
before = dict(b.counts.get(a.id, {}))
for _ in range(140):  # 7 s standing still
    a.send(13)
    a.pump(0.025); b.pump(0.025)
still = {k: v - before.get(k, 0) for k, v in b.counts.get(a.id, {}).items()}
print('packets about the walker while standing still 7 s:', dict(sorted(still.items())))
ok &= check('stood still')
print('RESULT', 'PASS' if ok else 'FAIL')
