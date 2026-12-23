#!/usr/bin/env python3
# The locator bar between two Java players: bot A flies off until bot B is only told its
# chunk, leaves and joins again far away, where B is only told its direction, and comes back.
# After each part B's bar (rebuilt from the `waypoint` packets) must show A where A is.
# Prints the changes of kind B was sent, to compare with a vanilla server.
#
# Use: locator_bot.py host port outdir   (offline mode, creative, flat world)
import sys, math, struct, uuid
sys.path.insert(0, __import__('os').path.dirname(__file__))
import javabot as jb
from javabot import rvi

host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
jb.setup(host, port, out, {})
WAYPOINT, REALLY_FAR = 142, 332
KIND = ['none', 'block', 'chunk', 'azimuth']

def signed(v):
    return v - (1 << 32) if v >> 31 else v

class Watcher(jb.Client):
    def __init__(self, name, outdir):
        super().__init__(name, outdir)
        self.bar, self.log, self.n = {}, [], 0

    def on_packet(self, pid, data):
        super().on_packet(pid, data)
        if self.state != 'play' or pid != WAYPOINT:
            return
        op, j = rvi(data, 0)
        assert data[j] == 1, 'a UUID'
        who = uuid.UUID(bytes=bytes(data[j + 1:j + 17])); j += 17
        n, j = rvi(data, j)
        style = bytes(data[j:j + n]).decode(); j += n
        if ':' not in style: style = 'minecraft:' + style  # as the game reads it
        colour = None
        if data[j]:
            colour = bytes(data[j + 1:j + 4]).hex(); j += 3
        kind, j = rvi(data, j + 1)
        at = []
        if kind == 3:
            at = [struct.unpack('>f', data[j:j + 4])[0]]; j += 4
        else:
            for _ in range((0, 3, 2)[kind]):
                v, j = rvi(data, j)
                at.append(signed(v & 0xFFFFFFFF))
        assert j == len(data), f'{len(data) - j} bytes left over'
        self.n += 1
        if op == 1:
            self.bar.pop(who, None)
        elif op == 0:
            self.bar[who] = (KIND[kind], at, style, colour)
        else:
            # As the game (`TrackedWaypoint.update`): the same kind of waypoint, of which only
            # the place is taken. The icon stays the one it was tracked with.
            assert who in self.bar, 'an update of something not tracked'
            assert self.bar[who][0] == KIND[kind], 'an update of another kind'
            self.bar[who] = (KIND[kind], at) + self.bar[who][2:]
        step = ('track', 'untrack', 'update')[op] + ' ' + KIND[kind]
        if not self.log or self.log[-1] != step:
            self.log.append(step)

def join(cls, name):
    c = cls(name, f'{out}/{name}')
    for _ in range(80):
        c.pump(0.05)
        if c.pos and c.id:
            break
    c.pump(0.4)
    c.send(40, bytes([2]))  # flying: nothing pulls it down
    return c

a = join(jb.Client, 'Walker')
b = join(Watcher, 'Watcher')
for _ in range(20):
    a.pump(0.05); b.pump(0.05)
x0, y0, z0 = a.pos

def go(x, z, step=6.0):
    while True:
        dx, dz = x - a.pos[0], z - a.pos[2]
        d = math.hypot(dx, dz)
        k = min(1.0, step / d) if d else 1.0
        a.pos = [a.pos[0] + dx * k, y0 + 1, a.pos[2] + dz * k]
        a.send(31, struct.pack('>dddffB', *a.pos, 0.0, 0.0, 0))
        a.send(13)
        a.pump(0.025); b.pump(0.025)
        if k == 1.0:
            break
    for _ in range(14):
        a.pump(0.025); b.pump(0.025)

def check(what, kind):
    steps, b.log = b.log, []
    print(f'{what}: {" > ".join(steps)}')
    got = list(b.bar.values())
    if kind is None:
        return jb.expect(not got, f'{what}: nobody on the bar ({got})')
    if len(got) != 1:
        return jb.expect(False, f'{what}: one player on the bar ({got})')
    k, at, style, colour = got[0]
    if k == 'block':
        want = [math.floor(v) for v in a.pos]
    elif k == 'chunk':
        want = [math.floor(a.pos[0]) >> 4, math.floor(a.pos[2]) >> 4]
    else:
        w = math.atan2(b.pos[0] - a.pos[0], -(b.pos[2] - a.pos[2]))
        want = [at[0] if abs(at[0] - w) < 0.0098 else w]
    return jb.expect(k in kind.split('/') and at == want and style == 'minecraft:default' and colour is None, f'{what}: {kind} {want} (got {got[0]})')

ok = check('joined', 'block')
go(x0 + 30, z0 + 10, 0.4); ok &= check('walked', 'block/chunk')
go(x0 + 250, z0 + 40); ok &= check('out of view', 'chunk')
# (A chunk stays a chunk however far it goes, as long as it goes there on foot.)
go(x0 + 420, z0 + 90); ok &= check('far away', 'chunk')

def leave():
    a.sock.close()
    for _ in range(40):
        b.pump(0.05)

leave(); ok &= check('left', None)
a = join(jb.Client, 'Walker')
for _ in range(20):
    a.pump(0.05); b.pump(0.05)
ok &= check('joined far away', 'azimuth')
go(x0 + 400, z0 + 260); ok &= check('moved round', 'azimuth')
go(x0 + 200, z0 + 40); ok &= check('nearer', 'chunk')
go(x0 + 4, z0); ok &= check('back', 'block')
leave(); ok &= check('left again', None)
print('waypoint packets:', b.n)
print('RESULT', 'PASS' if ok else 'FAIL')
