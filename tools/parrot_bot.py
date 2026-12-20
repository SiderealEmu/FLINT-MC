#!/usr/bin/env python3
# Scripted Java 26.4.1 test of parrots against a creative-mode Flint on a flat world: a
# parrot spawns with a variant; it flies up towards the top of a small tree (ParrotWanderGoal),
# flapping its wings (entity.parrot.fly); seeds tame it (entity event 7 after some smoke,
# 6, with eating sounds); a click sits it down while it is not flying, another stands it up;
# touching its owner it lands on their shoulder (player data 19) and leaves the world until
# the player turns spectator; a cookie kills a second parrot outright.
#
#   python3 tools/parrot_bot.py ops > <server folder>/ops.json
#   python3 tools/parrot_bot.py <host> <port> <out-dir>
#
# It also runs against vanilla 26.4.1 (offline mode, creative, flat): everything passes there
# except the two sound checks, because vanilla sends sound events by registry id and this
# test only reads Flint's named ones.
import hashlib, json, os, struct, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi, st

NAME = 'Pirate'
if sys.argv[1] == 'ops':
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + NAME.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    print(json.dumps([{'uuid': str(uuid.UUID(bytes=bytes(h))), 'name': NAME, 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
ITEM = {'parrot_spawn_egg': 1313, 'wheat_seeds': 1088, 'cookie': 1260, 'oak_log': 175, 'oak_leaves': 227}
PARROT = 101
javabot.setup(HOST, PORT, OUT, ITEM)

where = {}       # entity id -> position
data = {}        # entity id -> {index: value} (the simple types this test reads)
history = {}     # entity id -> [(index, value)] in arrival order
ent_events = []  # (entity id, event)
damage = []      # (victim, cause entity or None)
orig = javabot.Client.on_packet

def parse_data(d):
    eid, j = javabot.rvi(d, 0)
    vals = data.setdefault(eid, {})
    while j < len(d):
        idx = d[j]; j += 1
        if idx == 0xff:
            break
        ty, j = javabot.rvi(d, j)
        if ty in (0, 8):
            v = d[j]; j += 1
        elif ty == 3:
            v = struct.unpack('>f', d[j:j+4])[0]; j += 4
        elif ty in (1, 19) or ty >= 20:  # varints (19: optional unsigned int, 0 = none)
            v, j = javabot.rvi(d, j)
        else:
            break  # a type this test does not read: stop here
        vals[idx] = v
        history.setdefault(eid, []).append((idx, v))

def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; _, j = javabot.rvi(d, j)
            where[eid] = list(struct.unpack('>ddd', d[j:j+24]))
        elif pid in (55, 56):
            eid, j = javabot.rvi(d, 0)
            if eid in where:
                for k, v in enumerate(javabot.read_delta(d, j)[0]):
                    where[eid][k] += v
        elif pid == 36:
            eid, j = javabot.rvi(d, 0)
            where[eid] = javabot.read_path(d, j)[0]
        elif pid == 102:
            parse_data(d)
        elif pid == 35:
            ent_events.append((struct.unpack('>i', d[:4])[0], d[4]))
        elif pid == 26:
            eid, j = javabot.rvi(d, 0); _, j = javabot.rvi(d, j); cause, j = javabot.rvi(d, j)
            damage.append((eid, cause - 1 if cause else None))

    orig(self, pid, d)

javabot.Client.on_packet = on_packet

a = join(NAME)
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)

def run(cmd):
    a.send(7, st(cmd)); a.pump(0.5)

def mine(ty):
    gone = {i for e in a.events if e[0] == 'remove' for i in e[1]}
    return [e[1] for e in a.events if e[0] == 'add_entity' and e[2] == ty and e[1] not in gone]

def go(px, pz):
    a.move(px + 0.5, y, pz + 0.5); a.pump(0.1)

def spawn(item, dx, dz):
    # Spawn eggs only reach about 5 blocks: stand near the target first.
    go(x + dx, z + dz - 3)
    a.creative(36, item, 1); a.pump(0.2)
    a.use_on(x + dx, y - 1, z + dz, 1); a.pump(0.5)

def dist(eid, px, pz):
    if eid not in where:
        return 99.0
    return ((where[eid][0] - px) ** 2 + (where[eid][2] - pz) ** 2) ** 0.5

def heard():
    return [e[1] for e in a.events if e[0] == 'sound']

def interact(eid):
    if eid in where:
        px, py, pz = where[eid]
        a.move(px - 1.5, y, pz); a.pump(0.1)
    a.send(26, vi(eid) + vi(0) + b'\x00' + b'\x00'); a.pump(0.4)

def place(item, dx, dz, h):
    # On top of the block at height y - 1 + h (stand near it first).
    go(x + dx, z + dz - 3)
    a.creative(36, item, 1); a.pump(0.2)
    a.use_on(x + dx, y - 1 + h, z + dz, 1); a.pump(0.3)

ok = True
run('gamerule spawn_mobs false')
run('kill @e[type=!player]')

# A small tree: two logs and leaves; the free spot on the leaves is at height 3.
tx, tz = 5, 3
place('oak_log', tx, tz, 0)
place('oak_log', tx, tz, 1)
place('oak_leaves', tx, tz, 2)

spawn('parrot_spawn_egg', tx - 2, tz)
ps = mine(PARROT)
ok &= expect(len(ps) == 1, f'a parrot: {ps}')
p = ps[0] if ps else -1
v = data.get(p, {}).get(20, 0)  # red_blue (0) is the default: pairing leaves it out
ok &= expect(0 <= v <= 4, f'it has a variant (data 20): {v}')

# It flies up to the tree top (ParrotWanderGoal picks the free spot on the leaves). As in
# vanilla, the path ends a block short and "reached" allows a block of height, so it rises to
# about 2 blocks beside the trunk, stops flying and drops: vanilla 26.4.1 does the same here.
go(x, z)
rose = False
for _ in range(120):
    a.pump(0.5)
    q = where.get(p)
    if os.environ.get('PARROT_TRACE') and q:
        print('trace', [round(c - o, 2) for c, o in zip(q, (x, y, z))], flush=True)
    if q and abs(q[0] - (x + tx + 0.5)) < 1.6 and abs(q[2] - (z + tz + 0.5)) < 1.6 and q[1] - y >= 1.4:
        rose = True
        break
q = where.get(p)
ok &= expect(rose, f'it flies up beside the tree: at {[round(c, 2) for c in q] if q else None}')
ok &= expect(any(i == 5 and v == 1 for i, v in history.get(p, [])), 'it flies (no-gravity data 5 while flying)')
ok &= expect('minecraft:entity.parrot.fly' in heard(), f'wing flaps: {sorted(set(s for s in heard() if "parrot" in s))}')

# Seeds tame it.
a.creative(36, 'wheat_seeds', 1); a.pump(0.3)
tries = 0
while (p, 7) not in ent_events and tries < 80:
    interact(p); tries += 1
a.pump(0.5)
ok &= expect((p, 7) in ent_events, f'seeds tame it (entity event 7) after {tries} tries')
ok &= expect(tries == 1 or (p, 6) in ent_events, 'failed tries show smoke (entity event 6)')
ok &= expect('minecraft:entity.parrot.eat' in heard(), 'it eats the seeds (entity.parrot.eat)')
ok &= expect(data.get(p, {}).get(18, 0) & 4 != 0, f'tame flag: {data.get(p, {}).get(18)}')

# A click sits it down (only while it is not flying: try until it sits).
a.creative(36, 'wheat_seeds', 0); a.pump(0.3)
sat = False
for _ in range(40):
    interact(p)
    a.pump(0.3)
    if data.get(p, {}).get(18, 0) & 1:
        sat = True
        break
ok &= expect(sat, f'a click sits it down: flags {data.get(p, {}).get(18)}')

# Stood up again, it lands on the owner's shoulder when they touch (LandOnOwnersShoulderGoal):
# the parrot leaves the world and the player's left shoulder data (19) shows its variant.
for _ in range(10):
    interact(p)
    a.pump(0.3)
    if not data.get(p, {}).get(18, 0) & 1:
        break
ok &= expect(not data.get(p, {}).get(18, 0) & 1, f'a second click stands it up: flags {data.get(p, {}).get(18)}')
gone = lambda e: any(ev[0] == 'remove' and e in ev[1] for ev in a.events)
for _ in range(150):
    q = where.get(p)
    if gone(p) or data.get(a.id, {}).get(19):
        break
    if q and q[1] - y < 1.0:
        a.move(q[0], y, q[2])
    a.pump(0.2)
left = data.get(a.id, {}).get(19)
ok &= expect(left == v + 1, f'it lands on the left shoulder (player data 19 = variant + 1): {left}, variant {v}')
ok &= expect(gone(p), 'the parrot leaves the world while it rides')

# It is saved with the player: still on the shoulder after logging out and back in.
a.sock.close()
a = None
import time
time.sleep(1.5)
a = join(NAME)
a.pump(1.0)
ok &= expect(data.get(a.id, {}).get(19) == v + 1, f'still on the shoulder after logging back in: {data.get(a.id, {}).get(19)}')

# Turning spectator (a second after landing) puts it back, owned by the player.
a.pump(1.5)
before = set(mine(PARROT))
run('gamemode spectator')
a.pump(1.0)
back = [e for e in mine(PARROT) if e not in before]
ok &= expect(len(back) == 1 and data.get(a.id, {}).get(19) == 0, f'spectator mode puts it back: new parrot {back}, shoulder {data.get(a.id, {}).get(19)}')
ok &= expect(bool(back) and data.get(back[0], {}).get(18, 0) & 4 != 0, f'still tamed: flags {data.get(back[0], {}).get(18) if back else None}')
run('gamemode creative')
a.pump(0.5)

# A cookie kills a second parrot.
for step in range(1, 4):
    go(x - 4 * step, z + 8); a.pump(0.2)
spawn('parrot_spawn_egg', -12, 12)
other = [e for e in mine(PARROT) if e != p and e not in back]
ok &= expect(len(other) == 1, f'a second parrot: {other}')
o = other[0] if other else -2
a.creative(36, 'cookie', 1); a.pump(0.3)
interact(o)
a.pump(1.0)
ok &= expect((o, 3) in ent_events, f'a cookie kills it (entity event 3): {[e for i, e in ent_events if i == o]}')

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
