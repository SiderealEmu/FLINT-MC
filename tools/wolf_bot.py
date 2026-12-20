#!/usr/bin/env python3
# Scripted Java 26.4.1 test of wolves against a creative-mode Flint on a flat world:
# bones tame a wolf (entity event 7 after some smoke, event 6), which then sits (tame and
# sitting flags, 40 health); a click stands it up; it follows its owner and teleports to
# them when left 12+ blocks behind; it attacks a sheep its owner hit (damage events from
# the wolf, swing packets); dye changes its collar; a wild wolf hunts a sheep by itself.
#
#   python3 tools/wolf_bot.py <host> <port> <out-dir>
import os, struct, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
ITEM = {'wolf_spawn_egg': 1314, 'sheep_spawn_egg': 1307, 'bone': 1240, 'blue_dye': 1234, 'beef': 1284}
WOLF, SHEEP = 154, 116
javabot.setup(HOST, PORT, OUT, ITEM)

where = {}       # entity id -> position
data = {}        # entity id -> {index: value} (the simple types this test reads)
ent_events = []  # (entity id, event)
damage = []      # (victim, cause entity or None)
swings = []      # entity ids
orig = javabot.Client.on_packet

phase = ['start']
history = []  # (phase, entity id, tame flags) for debugging

def parse_data(d):
    eid, j = javabot.rvi(d, 0)
    vals = data.setdefault(eid, {})
    before = vals.get(18)
    while j < len(d):
        idx = d[j]; j += 1
        if idx == 0xff:
            break
        ty, j = javabot.rvi(d, j)
        if ty in (0, 8):
            vals[idx] = d[j]; j += 1
        elif ty == 3:
            vals[idx] = struct.unpack('>f', d[j:j+4])[0]; j += 4
        elif ty == 2:
            vals[idx], j = javabot.rvi(d, j)  # varlong: small values only
        elif ty == 13:
            present = d[j]; j += 1
            vals[idx] = d[j:j+16].hex() if present else None
            j += 16 if present else 0
        elif ty == 1 or ty >= 20:
            vals[idx], j = javabot.rvi(d, j)
        else:
            break  # a type this test does not read: stop here
    if vals.get(18) != before:
        history.append((phase[0], eid, vals.get(18)))

def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; _, j = javabot.rvi(d, j)
            where[eid] = list(struct.unpack('>ddd', d[j:j+24]))
        elif pid in (55, 56):
            eid, j = javabot.rvi(d, 0); _, j = javabot.rvi(d, j)
            if eid in where:
                for k, v in enumerate(struct.unpack('>hhh', d[j:j+6])):
                    where[eid][k] += v / 4096
        elif pid == 36:
            eid, j = javabot.rvi(d, 0); _, j = javabot.rvi(d, j)
            where[eid] = list(struct.unpack('>ddd', d[j:j+24]))
        elif pid == 102:
            parse_data(d)
        elif pid == 35:
            ent_events.append((struct.unpack('>i', d[:4])[0], d[4]))
        elif pid == 26:
            eid, j = javabot.rvi(d, 0); _, j = javabot.rvi(d, j); cause, j = javabot.rvi(d, j)
            damage.append((eid, cause - 1 if cause else None))
        elif pid == 124:
            eid, _ = javabot.rvi(d, 0)
            swings.append(eid)
    orig(self, pid, d)

javabot.Client.on_packet = on_packet

a = join('Ranger')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)

def near(eid, r=48):
    return eid not in where or (where[eid][0] - x) ** 2 + (where[eid][2] - z) ** 2 < r * r

def mine(ty):
    return [e[1] for e in a.events if e[0] == 'add_entity' and e[2] == ty and near(e[1])]

def spawn(egg, dx, dz):
    a.creative(36, egg, 1); a.pump(0.2)
    a.use_on(x + dx, y - 1, z + dz, 1); a.pump(0.6)

def hold(item):
    a.creative(36, item or 'bone', 1 if item else 0)
    a.pump(0.3)

def go(px, pz):
    a.move(px + 0.5, y, pz + 0.5); a.pump(0.1)

def interact(eid):
    if eid in where:
        px, py, pz = where[eid]
        a.move(px - 1.5, py, pz); a.pump(0.1)
    a.send(26, vi(eid) + vi(0) + b'\x00' + b'\x00'); a.pump(0.4)

def dist(eid, px, pz):
    if eid not in where:
        return 99.0
    return ((where[eid][0] - px) ** 2 + (where[eid][2] - pz) ** 2) ** 0.5

ok = True

# Taming.
spawn('wolf_spawn_egg', 3, 0)
a.pump(0.5)
wolves = mine(WOLF)
ok &= expect(len(wolves) == 1, f'a wolf: {wolves}')
w = wolves[0] if wolves else -1
hold('bone')
tries = 0
while (w, 7) not in ent_events and tries < 40:
    interact(w); tries += 1
a.pump(0.5)
ok &= expect((w, 7) in ent_events, f'bones tame the wolf (entity event 7) after {tries} bones')
ok &= expect(tries == 1 or (w, 6) in ent_events, 'failed tries show smoke (entity event 6)')
flags = data.get(w, {}).get(18, 0)
ok &= expect(flags & 4 and flags & 1, f'tame and sitting flags: {flags}')
ok &= expect(data.get(w, {}).get(19) is not None, f'owner set: {data.get(w, {}).get(19)}')
ok &= expect(data.get(w, {}).get(9) == 40.0, f'tamed wolf has 40 health: {data.get(w, {}).get(9)}')

# Sitting stays put while the owner walks off; a click stands it up.
# (A wild wolf wanders between failed tries, so measure from where it sat down.)
phase[0] = 'sit'
sat_at = list(where.get(w, (x + 3.5, y, z + 0.5)))
go(x - 6, z); a.pump(2.0)
ok &= expect(dist(w, sat_at[0], sat_at[2]) < 1.0, f'the sitting wolf stays: {dist(w, sat_at[0], sat_at[2]):.1f} blocks from where it sat')
go(x, z); a.pump(0.3)
hold(None)
interact(w)
a.pump(0.5)
flags = data.get(w, {}).get(18, 0)
ok &= expect(flags & 4 and not flags & 1, f'a click stands it up: flags {flags}')

# Following and teleporting.
phase[0] = 'follow'
for step in range(1, 5):
    go(x + 3 - step * 5, z); a.pump(0.3)
px = x + 3 - 20 + 0.5
track = []
for _ in range(20):
    a.pump(0.5)
    track.append(round(dist(w, px, z + 0.5), 1))
    if track[-1] < 4.0:
        break
# FollowOwnerGoal starts 10 blocks away and ends when its path does (a teleport ends it
# too), so a wolf chasing a walking owner stops somewhere within those 10 blocks.
moved = dist(w, x + 3.5, z + 0.5)
ok &= expect(track[-1] < 10.0 and moved > 8.0, f'the wolf follows or teleports to its owner: {track} blocks away, {moved:.1f} from where it stood')

# Defending: the owner hits a sheep, the wolf attacks it.
phase[0] = 'defend'
spawn('sheep_spawn_egg', 3 - 20 + 3, 3)
a.pump(0.5)
sheep = [s for s in mine(SHEEP)]
ok &= expect(len(sheep) >= 1, f'a sheep: {sheep}')
s = sheep[-1] if sheep else -1
if s in where:
    sx, sy, sz = where[s]
    a.move(sx - 1.5, sy, sz); a.pump(0.2)
a.send(1, vi(s)); a.pump(0.3)
for _ in range(20):
    if any(v == s and c == w for v, c in damage):
        break
    a.pump(0.5)
ok &= expect(any(v == s and c == w for v, c in damage), f'the wolf attacks what its owner hit: damage {[(v, c) for v, c in damage if v == s]}')
ok &= expect(w in swings, f'the wolf swings at it (SWING_ANIMATION): {swings.count(w)}')

# Collar dye.
phase[0] = 'dye'
hold('blue_dye')
interact(w)
a.pump(0.5)
ok &= expect(data.get(w, {}).get(21) == 11, f'blue dye makes the collar blue: {data.get(w, {}).get(21)}')

# A wild wolf hunts a sheep on its own.
# Spawn eggs only reach a few blocks, so walk over first.
for step in range(1, 4):
    go(x - 17, z + step * 3); a.pump(0.3)
spawn('wolf_spawn_egg', -20, 9)
spawn('sheep_spawn_egg', -14, 9)
a.pump(0.5)
wild = [e for e in mine(WOLF) if e != w]
prey = [e for e in mine(SHEEP) if e != s]
ok &= expect(len(wild) == 1 and len(prey) >= 1, f'a wild wolf {wild} and a sheep {prey}')
wild_id = wild[0] if wild else -2
for _ in range(60):
    if any(c == wild_id for _, c in damage):
        break
    a.pump(0.5)
rnd = lambda e: [round(v, 1) for v in where[e]] if e in where else None
ok &= expect(any(c == wild_id for _, c in damage), f'the wild wolf hunts: {[(v, c) for v, c in damage if c == wild_id]} '
             f'(wolf at {rnd(wild_id)}, sheep at {[rnd(e) for e in prey]}, wolf data {data.get(wild_id)})')

if not ok or os.environ.get('WOLF_HISTORY'):
    print('flag history:', [h for h in history if h[1] == w])
print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
