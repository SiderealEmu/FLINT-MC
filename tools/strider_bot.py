#!/usr/bin/env python3
# Scripted Java 26.4.1 test of striders against a creative-mode Flint on a flat world: a
# strider on grass is cold (its suffocating data), walks to lava within eight blocks, warms
# up and stands on the lava's surface unhurt; it follows a warped fungus on a stick out of
# the lava; a saddle goes on it (set equipment, the saddle sound), the player gets on (set
# passengers) and off by sneaking; warped fungus is its food; a zombified piglin rides one
# summoned with it, and a baby on a warm strider's back stays warm. A saddle goes on a pig too.
#
#   python3 tools/strider_bot.py ops > <server folder>/ops.json
#   python3 tools/strider_bot.py <host> <port> <out-dir>
import hashlib, json, os, struct, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, st, vi

NAME = 'Emberly'
if sys.argv[1] == 'ops':
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + NAME.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    print(json.dumps([{'uuid': str(uuid.UUID(bytes=bytes(h))), 'name': NAME, 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
javabot.setup(HOST, PORT, OUT, {'air': 0, 'warped_fungus': 333, 'saddle': 972, 'warped_fungus_on_a_stick': 995})
STRIDER, PIG, ZOMBIFIED_PIGLIN = 134, 103, 160
SUFFOCATING = 19
SET_PASSENGERS, SET_EQUIPMENT, SADDLE_SLOT = 110, 105, 7

history = {}     # entity id -> [(index, value)] in arrival order
where = {}       # entity id -> position
rides = []       # (vehicle, [passengers]) in arrival order
equipment = []   # (entity id, slot, item count) of each slot in a set equipment packet
ent_events = []  # (entity id, event)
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
        elif ty in (1, 14, 15) or ty >= 20:
            v, j = javabot.rvi(d, j)
        else:
            break  # a type this test does not read (items, text...): stop here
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
        elif pid == SET_PASSENGERS:
            v, j = javabot.rvi(d, 0); n, j = javabot.rvi(d, j); ps = []
            for _ in range(n):
                p, j = javabot.rvi(d, j); ps.append(p)
            rides.append((v, ps))
        elif pid == SET_EQUIPMENT:
            # Every slot listed with its item count (items without components, which is all
            # this test puts on).
            eid, j = javabot.rvi(d, 0)
            while j < len(d):
                slot = d[j]; j += 1
                cnt, j = javabot.rvi(d, j)
                equipment.append((eid, slot & 0x7f, cnt))
                if cnt > 0:
                    _, j = javabot.rvi(d, j)
                    add, j = javabot.rvi(d, j)
                    rem, j = javabot.rvi(d, j)
                    if add or rem:
                        break
                if not slot & 0x80:
                    break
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

def after(seq, first, then):
    return first in seq and then in seq[seq.index(first):]

def heard(since, name):
    return any(s[0] == 'minecraft:' + name for s in a.sounds[since:])

def riders(v):
    last = [ps for vv, ps in rides if vv == v]
    return last[-1] if last else None

def hold(item):
    a.creative(36, item, 1 if item != 'air' else 0); a.pump(0.3)

def interact(eid):
    # Next to it first: a survival player reaches three blocks.
    if eid in where:
        px, py, pz = where[eid]
        a.move(px - 1.5, y, pz); a.pump(0.3)
    a.send(26, vi(eid) + vi(0) + b'\x00' + b'\x00'); a.pump(0.5)

def in_pool(eid):
    p = where.get(eid)
    return p is not None and x + 3 <= p[0] < x + 10 and z - 3 <= p[2] < z + 4

ok = True
run('gamerule spawn_mobs false')
run('difficulty normal')
run('time set noon')
run('gamemode creative')
for _ in range(3):
    run('kill @e[type=!player]')
    a.pump(1.0)
# A lava pool one deep, its surface level with the ground, three blocks east of the player.
# (Out of lava two deep a strider finds no way up a bank as high as the surface, in vanilla
# too: the path search measures the step from the pool's floor.)
run(f'fill {x + 3} {y - 1} {z - 3} {x + 9} {y - 1} {z + 3} minecraft:lava')
a.move(x + 0.5, y, z + 0.5); a.pump(0.5)

# A strider on the grass is cold; it walks to the lava, warms up and stands on its surface.
s0 = len(a.sounds)
s = summon('strider', STRIDER, x + 1.5, y, z + 0.5, '{PersistenceRequired:1b}')
wait(lambda: 1 in values(s, SUFFOCATING), 3)
ok &= expect(s != -1 and 1 in values(s, SUFFOCATING), f'a strider (type {STRIDER}) on grass is cold (suffocating, data {SUFFOCATING}): {values(s, SUFFOCATING)}')
wait(lambda: in_pool(s) and after(values(s, SUFFOCATING), 1, 0), 40)
ok &= expect(in_pool(s), f'it walks to the lava nearby: {where.get(s)} (pool from {x + 3})')
ok &= expect(after(values(s, SUFFOCATING), 1, 0), f'and warms up there: {values(s, SUFFOCATING)}')
a.pump(3.0)
sy = where.get(s, [0, 0, 0])[1]
ok &= expect(abs(sy - (y - 0.5)) < 0.05, f'it stands on the lower half of the top lava block ({y - 0.5}): {sy:.4f}')
ok &= expect(not heard(s0, 'entity.strider.hurt'), f'unhurt by the lava: {sorted(set(q[0] for q in a.sounds[s0:]))[:6]}')

# It follows a warped fungus on a stick out of the lava (and is cold again on the grass).
# (The player lures it from the north-west: a second client watching from the spawn point,
# as the Bedrock test does, would stand in the way of a straight walk west.)
a.move(x - 0.5, y, z - 4.5); a.pump(0.3)
hold('warped_fungus_on_a_stick')
n = len(values(s, SUFFOCATING))
came = wait(lambda: s in where and (where[s][0] - x + 0.5) ** 2 + (where[s][2] - z + 4.5) ** 2 < 3.5 ** 2, 40)
ok &= expect(came, f'it follows a warped fungus on a stick to the player: {where.get(s)} (player {a.pos})')
wait(lambda: 1 in values(s, SUFFOCATING)[n:], 4)
ok &= expect(1 in values(s, SUFFOCATING)[n:], f'cold again out of the lava: {values(s, SUFFOCATING)[n:]}')

# A saddle goes on it, with the strider's saddle sound; a click with an empty hand gets the
# player on, sneaking gets them off.
hold('saddle')
run('gamemode survival')
s0 = len(a.sounds)
interact(s)
wait(lambda: (s, SADDLE_SLOT, 1) in equipment, 3)
ok &= expect((s, SADDLE_SLOT, 1) in equipment, f'a saddle used on it shows on it (set equipment, slot {SADDLE_SLOT}): {[q for q in equipment if q[0] == s]}')
ok &= expect(heard(s0, 'entity.strider.saddle'), f'with the saddle sound: {sorted(set(q[0] for q in a.sounds[s0:]))[:6]}')
ok &= expect(riders(s) is None, f'saddling it is not getting on: {riders(s)}')
run('gamemode creative')
hold('air')
interact(s)
wait(lambda: riders(s) == [a.id], 3)
ok &= expect(riders(s) == [a.id], f'an empty hand on a saddled strider gets the player on (set passengers): {riders(s)}')
a.sneak(True); a.pump(0.6)
wait(lambda: riders(s) == [], 3)
ok &= expect(riders(s) == [], f'sneaking gets them off: {riders(s)}')
a.sneak(False); a.pump(0.3)

# Warped fungus is its food: fed, it falls in love instead of taking a rider.
hold('warped_fungus')
s0 = len(a.sounds)
interact(s)
wait(lambda: (s, 18) in ent_events, 3)
ok &= expect((s, 18) in ent_events and riders(s) == [], f'warped fungus puts it in love (entity event 18), nobody gets on: {[e for e in ent_events if e[0] == s][:4]} {riders(s)}')
ok &= expect(heard(s0, 'entity.strider.eat'), f'with its eating sound: {sorted(set(q[0] for q in a.sounds[s0:]))[:6]}')
hold('air')
run('kill @e[type=minecraft:strider]')
a.pump(1.0)

# A zombified piglin summoned on a strider rides it; a baby on a warm strider stays warm.
n0 = len(a.events)
run(f'summon minecraft:strider {x + 6.5} {y} {z + 0.5} {{PersistenceRequired:1b,Passengers:[{{id:"minecraft:zombified_piglin"}}]}}')
a.pump(0.5)
mounts, piglins = added(STRIDER, n0), added(ZOMBIFIED_PIGLIN, n0)
ok &= expect(len(mounts) == 1 and len(piglins) == 1 and riders(mounts[0]) == piglins, f'a zombified piglin rides a strider: {mounts} {piglins} {rides[-2:]}')
n0 = len(a.events)
run(f'summon minecraft:strider {x + 6.5} {y} {z - 2.5} {{PersistenceRequired:1b,NoAI:0b,Passengers:[{{id:"minecraft:strider",Age:-24000}}]}}')
a.pump(4.0)
pair = added(STRIDER, n0)
ok &= expect(len(pair) == 2 and riders(pair[0]) == [pair[1]], f'a baby strider rides a grown one: {pair} {rides[-2:]}')
warm = [values(e, SUFFOCATING) for e in pair]
ok &= expect(len(pair) == 2 and all(not v or v[-1] == 0 for v in warm), f'on a strider warm in the lava, the baby is warm too: {warm}')
run('kill @e[type=!player]')
a.pump(1.0)

# A pig takes a saddle too, and then a rider.
a.move(x + 0.5, y, z + 0.5); a.pump(0.3)
pig = summon('pig', PIG, x + 1.5, y, z + 0.5, '{NoAI:1b}')
hold('saddle')
run('gamemode survival')
s0 = len(a.sounds)
interact(pig)
wait(lambda: (pig, SADDLE_SLOT, 1) in equipment, 3)
ok &= expect((pig, SADDLE_SLOT, 1) in equipment and heard(s0, 'entity.pig.saddle'), f'a saddle goes on a pig, with its sound: {[q for q in equipment if q[0] == pig]}')
run('gamemode creative')
hold('air')
interact(pig)
wait(lambda: riders(pig) == [a.id], 3)
ok &= expect(riders(pig) == [a.id], f'and the saddled pig takes the player: {riders(pig)}')
a.sneak(True); a.pump(0.6)
a.sneak(False); a.pump(0.3)

# The end of the test, for the Bedrock watcher.
run(f'fill {x + 3} {y - 2} {z - 3} {x + 9} {y - 2} {z + 3} minecraft:dirt')
run(f'fill {x + 3} {y - 1} {z - 3} {x + 9} {y - 1} {z + 3} minecraft:grass_block')
run('kill @e[type=!player]')
run(f'summon minecraft:armor_stand {x + 2.5} {y} {z + 2.5}')
a.pump(1.0)

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
