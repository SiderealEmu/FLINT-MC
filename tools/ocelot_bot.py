#!/usr/bin/env python3
# Scripted Java 26.4.1 test of ocelots against a creative-mode Flint on a flat world: an
# ocelot spawns wary (trusting data false); a player holding raw cod who keeps still draws
# it in, stalking (crouching pose); feeding it at close range gives smoke (entity event 40)
# until it trusts the player (event 41, trusting data true); it hunts a chicken; a second,
# wild ocelot runs from a survival-mode player (sprinting).
#
#   python3 tools/ocelot_bot.py ops > <server folder>/ops.json
#   python3 tools/ocelot_bot.py <host> <port> <out-dir>
import hashlib, json, os, struct, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi, st

NAME = 'Hunter'
if sys.argv[1] == 'ops':
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + NAME.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    print(json.dumps([{'uuid': str(uuid.UUID(bytes=bytes(h))), 'name': NAME, 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
ITEM = {'cod': 1214, 'ocelot_spawn_egg': 1321, 'chicken_spawn_egg': 1304}
OCELOT, CHICKEN = 94, 26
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
        elif ty == 1 or ty >= 20:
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
            eid, j = javabot.rvi(d, 0); _, j = javabot.rvi(d, j)
            if eid in where:
                for k, v in enumerate(struct.unpack('>hhh', d[j:j+6])):
                    where[eid][k] += v / 4096
        elif pid == 36:
            eid, j = javabot.rvi(d, 0)
            where[eid] = list(struct.unpack('>ddd', d[j:j+24]))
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
    return [e[1] for e in a.events if e[0] == 'add_entity' and e[2] == ty]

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

ok = True
run('gamerule spawn_mobs false')
run('kill @e[type=!player]')

# A wary ocelot.
spawn('ocelot_spawn_egg', 4, 4)
oc = [e for e in mine(OCELOT)]
ok &= expect(len(oc) == 1, f'an ocelot: {oc}')
o = oc[0] if oc else -1
ok &= expect(data.get(o, {}).get(18, 0) == 0, f'it does not trust anyone yet (data 18): {data.get(o, {}).get(18)}')

# Holding cod and keeping still draws it in; it crouches while stalking. Feed it whenever it
# is within 3 blocks, without moving (moving scares it off).
go(x, z)
a.creative(36, 'cod', 1); a.pump(0.3)
px, pz = x + 0.5, z + 0.5
tries = 0
for _ in range(240):
    a.pump(0.25)
    if (o, 41) in ent_events:
        break
    if dist(o, px, pz) < 2.9:
        a.send(26, vi(o) + vi(0) + b'\x00' + b'\x00'); a.pump(0.25)
        tries += 1
a.pump(0.5)
crouched = any(i == 6 and v == 5 for i, v in history.get(o, []))
ok &= expect(crouched, f'it stalks the player (crouching pose, data 6 = 5): {[v for i, v in history.get(o, []) if i == 6]}')
ok &= expect((o, 41) in ent_events, f'cod wins its trust (entity event 41) after {tries} tries')
ok &= expect(tries == 1 or (o, 40) in ent_events, 'failed tries show smoke (entity event 40)')
ok &= expect(data.get(o, {}).get(18) == 1, f'trusting data: {data.get(o, {}).get(18)}')

# It hunts a chicken.
a.creative(36, 'cod', 0); a.pump(0.2)
cp = where.get(o, [x + 2, y, z + 2])
spawn('chicken_spawn_egg', int(cp[0] - x) + 3, int(cp[2] - z))
hens = mine(CHICKEN)
ok &= expect(len(hens) >= 1, f'a chicken: {hens}')
for _ in range(60):
    if any(c == o for _, c in damage):
        break
    a.pump(0.5)
ok &= expect(any(c == o for _, c in damage), f'the ocelot hunts the chicken: {[(v, c) for v, c in damage if c == o]}')

# A second, wild ocelot runs from a player in survival mode (sprinting when close); the
# trusting one does not.
for step in range(1, 5):
    go(x - 4 * step, z + 12); a.pump(0.2)
spawn('ocelot_spawn_egg', -16, 18)
wild = [e for e in mine(OCELOT) if e != o]
ok &= expect(len(wild) == 1, f'a wild ocelot: {wild}')
w = wild[0] if wild else -2
a.creative(36, 'cod', 0); a.pump(0.2)
run('gamemode survival')
# Walk up to it in small steps.
start = list(where.get(w, (x - 16, y, z + 18)))
fled = False
for k in range(60):
    if w in where:
        tx, tz = where[w][0], where[w][2]
        mx, mz = a.pos[0], a.pos[2]
        d = ((tx - mx) ** 2 + (tz - mz) ** 2) ** 0.5
        if d > 4:
            a.pos = (mx + (tx - mx) / d * 0.8, a.pos[1], mz + (tz - mz) / d * 0.8)
            a.move(a.pos[0], y, a.pos[2])
    a.pump(0.2)
    # (A short sprint can start and end between two looks: read the history.)
    if any(i == 0 and v & 8 for i, v in history.get(w, [])):
        fled = True
        break
moved = dist(w, start[0], start[2])
ok &= expect(fled, f'the wild ocelot sprints away (shared flag 8): flags {data.get(w, {}).get(0)}, moved {moved:.1f} blocks')
run('gamemode creative')

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
