#!/usr/bin/env python3
# Scripted Java 26.4.1 test of slimes and magma cubes against a creative-mode Flint on a
# flat world: a size-4 slime shows its size (data 18), hops (rising, with jump and squish
# sounds), hurts a survival player it touches (health drops, entity.slime.attack), and on
# death splits into two to four size-2 slimes; tiny slimes drop slime balls; magma cubes
# appear as type 83 with their size.
#
#   python3 tools/slime_bot.py ops > <server folder>/ops.json
#   python3 tools/slime_bot.py <host> <port> <out-dir>
import hashlib, json, os, struct, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, st

NAME = 'Squisher'
if sys.argv[1] == 'ops':
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + NAME.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    print(json.dumps([{'uuid': str(uuid.UUID(bytes=bytes(h))), 'name': NAME, 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
javabot.setup(HOST, PORT, OUT, {})
SLIME, MAGMA_CUBE, ITEM = 122, 83, 74
SLIME_BALL = 1171
SIZE = 18

history = {}     # entity id -> [(index, value)] in arrival order
pos = {}         # entity id -> [x, y, z]
orig = javabot.Client.on_packet

def parse_data(d):
    eid, j = javabot.rvi(d, 0)
    while j < len(d):
        idx = d[j]; j += 1
        if idx == 0xff:
            break
        ty, j = javabot.rvi(d, j)
        if ty in (0, 8):
            v = d[j]; j += 1
        elif ty == 3:
            v = struct.unpack('>f', d[j:j+4])[0]; j += 4
        elif ty == 7:
            cnt, j = javabot.rvi(d, j); v = 0
            if cnt:
                v, j = javabot.rvi(d, j)
            history.setdefault(eid, []).append((idx, v))
            break  # components follow: not read here
        elif ty in (1, 14, 15) or ty >= 20:
            v, j = javabot.rvi(d, j)
            if ty == 1 and v >= 1 << 31:
                v -= 1 << 32
        else:
            break  # a type this test does not read: stop here
        history.setdefault(eid, []).append((idx, v))

def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 102:
            parse_data(d)
        elif pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; _, j = javabot.rvi(d, j)
            pos[eid] = list(struct.unpack('>ddd', d[j:j+24]))
        elif pid == 36:
            eid, j = javabot.rvi(d, 0)
            pos[eid] = javabot.read_path(d, j)[0]
        elif pid in (55, 56):
            eid, j = javabot.rvi(d, 0)
            if eid in pos:
                for k, v in enumerate(javabot.read_delta(d, j)[0]):
                    pos[eid][k] += v
    orig(self, pid, d)

javabot.Client.on_packet = on_packet

a = join(NAME)
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)

def run(cmd):
    a.send(7, st(cmd)); a.pump(0.5)

def added(ty, since=0):
    return [e[1] for e in a.events[since:] if e[0] == 'add_entity' and e[2] == ty]

def summon(name, ty, px, py, pz, nbt=''):
    n = len(a.events)
    run(f'summon minecraft:{name} {px} {py} {pz} {nbt}'.strip())
    new = added(ty, n)
    return new[0] if new else -1

def values(eid, idx):
    return [v for i, v in history.get(eid, []) if i == idx]

def wait(cond, secs):
    for _ in range(int(secs / 0.25)):
        if cond():
            return True
        a.pump(0.25)
    return cond()

def heard(since, name):
    return any(s[0] == 'minecraft:' + name for s in a.sounds[since:])

ok = True
run('gamerule spawn_mobs false')
run('difficulty normal')
run('time set midnight')
# A flat world is low enough for slimes to spawn in every slime chunk before the rule is
# off, and each kill splits them: clear until the halves are gone too.
for _ in range(5):
    run('kill @e[type=!player]')
    a.pump(1.3)

# Size, hopping and its sounds (the creative player is no target: it hops about).
s0 = len(a.sounds)
s = summon('slime', SLIME, x + 4.5, y, z + 0.5, '{Size:3}')
ok &= expect(4 in values(s, SIZE), f'a size-4 slime (type {SLIME}, data {SIZE}): {values(s, SIZE)}')
y0 = y  # the ground (it may be mid-hop by now)
top = [y0]
def hopped():
    top[0] = max(top[0], pos.get(s, [0, y0, 0])[1])
    return top[0] > y0 + 0.3 and heard(s0, 'entity.slime.jump') and heard(s0, 'entity.slime.squish')
wait(hopped, 8)
ok &= expect(hopped(), f'it hops: up {top[0] - y0:.2f}, jump and squish sounds: {[q[0] for q in a.sounds[s0:]][:6]}')

# A survival player it reaches gets hurt.
s0 = len(a.sounds)
run('gamemode survival')
hurt = wait(lambda: a.health is not None and a.health < 20, 15)
ok &= expect(hurt, f'its touch hurts a survival player: health {a.health}')
ok &= expect(heard(s0, 'entity.slime.attack'), 'with the attack sound')
run('gamemode creative')
run('effect give @s instant_health 1 5 true')

# Death splits it in two to four size-2 slimes.
n0 = len(a.events)
run('kill @e[type=minecraft:slime]')
wait(lambda: len(added(SLIME, n0)) >= 2, 4)
a.pump(1.0)
kids = added(SLIME, n0)
sizes = [values(k, SIZE) for k in kids]
ok &= expect(2 <= len(kids) <= 4 and all(2 in v for v in sizes), f'it splits into 2 to 4 size-2 slimes: {sizes}')
for _ in range(3):
    run('kill @e[type=minecraft:slime]')
    a.pump(1.5)

# Tiny slimes drop slime balls (0 to 2 each).
n0 = len(a.events)
for i in range(8):
    summon('slime', SLIME, x + 3.5 + i, y, z + 2.5, '{Size:0}')
run('kill @e[type=minecraft:slime]')
wait(lambda: any(SLIME_BALL in values(i, 8) for i in added(ITEM, n0)), 4)
drops = [values(i, 8) for i in added(ITEM, n0)]
ok &= expect(any(SLIME_BALL in d for d in drops), f'tiny slimes drop slime balls (item {SLIME_BALL}): {drops}')
run('kill @e[type=!player]')

# Magma cubes.
g = summon('magma_cube', MAGMA_CUBE, x + 3.5, y, z + 0.5, '{Size:1}')
ok &= expect(g != -1 and 2 in values(g, SIZE), f'a size-2 magma cube (type {MAGMA_CUBE}): {values(g, SIZE)}')
a.pump(1.5)
run('kill @e[type=!player]')

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
