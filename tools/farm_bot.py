#!/usr/bin/env python3
# Scripted Java 26.4.1 test of farm animals against a creative-mode Flint on a flat world:
# feeding two cows wheat makes them fall in love (entity event 18) and breed (a baby cow
# with the baby flag, an experience orb); a bucket on a cow gives a milk bucket; shears on a
# sheep shear it (sheared flag, wool drops, shear sound); dye colours another sheep; a pig
# follows a player holding a carrot.
#
#   python3 tools/farm_bot.py <host> <port> <out-dir>
import os, struct, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
ITEM = {'cow_spawn_egg': 1305, 'sheep_spawn_egg': 1307, 'pig_spawn_egg': 1306, 'wheat': 1089, 'bucket': 1151,
        'milk_bucket': 1158, 'shears': 1279, 'red_dye': 1237, 'white_wool': 262, 'carrot': 1403}
COW, SHEEP, PIG, ORB, ITEM_ENTITY = 30, 116, 103, 50, 74
javabot.setup(HOST, PORT, OUT, ITEM)

where = {}    # entity id -> position
data = {}     # entity id -> {index: value} (the simple types this test reads)
ent_events = []  # (entity id, event)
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
            vals[idx] = d[j]; j += 1
        elif ty == 3:
            vals[idx] = struct.unpack('>f', d[j:j+4])[0]; j += 4
        elif ty == 1 or ty >= 20:
            vals[idx], j = javabot.rvi(d, j)
        else:
            break  # a type this test does not read: stop here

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
    orig(self, pid, d)

javabot.Client.on_packet = on_packet

a = join('Farmer')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)

def near(eid, r=16):
    return eid not in where or (where[eid][0] - x) ** 2 + (where[eid][2] - z) ** 2 < r * r

def mine(ty):
    return [e[1] for e in a.events if e[0] == 'add_entity' and e[2] == ty and near(e[1])]

def spawn(egg, dx, dz):
    # Block clicks only reach about 5 blocks, and interact() may have left the bot anywhere.
    a.move(x + dx + 0.5, y, z + dz - 2.5); a.pump(0.1)
    a.creative(36, egg, 1); a.pump(0.2)
    before = sum(1 for e in a.events if e[0] == 'add_entity')
    a.use_on(x + dx, y - 1, z + dz, 1); a.pump(0.6)
    # A busy machine can be slow to answer: wait up to 3 more seconds for the new mob.
    for _ in range(15):
        if sum(1 for e in a.events if e[0] == 'add_entity') > before:
            break
        a.pump(0.2)

def hold(item):
    a.creative(36, item, 1); a.pump(0.3)

def interact(eid):
    if eid in where:
        px, py, pz = where[eid]
        a.move(px - 1.5, py, pz); a.pump(0.1)
    a.send(26, vi(eid) + vi(0) + b'\x00' + b'\x00'); a.pump(0.4)

ok = True

# Breeding.
spawn('cow_spawn_egg', 3, 0)
spawn('cow_spawn_egg', 3, 2)
a.pump(0.5)
cows = mine(COW)
ok &= expect(len(cows) == 2, f'two cows: {cows}')
hold('wheat')
for c in cows:
    interact(c)
a.pump(0.5)
loved = [c for c in cows if (c, 18) in ent_events]
ok &= expect(len(loved) == 2, f'both cows fall in love (entity event 18): {loved}')
baby = None
for _ in range(30):
    a.pump(0.5)
    extra = [c for c in mine(COW) if c not in cows]
    if extra:
        baby = extra[0]
        a.pump(0.5)
        break
ok &= expect(baby is not None, f'the cows breed: a third cow {baby}')
ok &= expect(baby is not None and data.get(baby, {}).get(16) == 1, f'it is a baby (data 16): {data.get(baby)}')
ok &= expect(len(mine(ORB)) >= 1, f'breeding drops experience: {mine(ORB)}')
ok &= expect(sum(1 for c in cows if (c, 18) in ent_events) == 2 and len([e for e in ent_events if e[1] == 18]) >= 3,
             f'hearts again when the baby is made: {[e for e in ent_events if e[1] == 18]}')

# Milking (creative: the bucket stays, a milk bucket is added).
hold('bucket')
interact(cows[0])
a.pump(0.5)
milk = [e for e in a.events if e[0] == 'set_slot' and e[3] == ITEM['milk_bucket']]
ok &= expect(len(milk) >= 1, f'a bucket on a cow gives milk: {milk}')
ok &= expect(not any(e[0] == 'sound' and e[1] == 'minecraft:entity.cow.milk' for e in a.events),
             'the milking player plays the milk sound itself (not sent to them)')

# Shearing and dyeing.
spawn('sheep_spawn_egg', -3, 0)
spawn('sheep_spawn_egg', -3, 3)
a.pump(0.5)
sheep = mine(SHEEP)
ok &= expect(len(sheep) == 2, f'two sheep: {sheep}')
items_before = len(mine(ITEM_ENTITY))
hold('shears')
if sheep:
    interact(sheep[0])
a.pump(0.6)
wool = data.get(sheep[0], {}).get(18, 0) if sheep else 0
ok &= expect(wool & 16 != 0, f'the sheep is sheared (wool byte {wool}, its entity events {[e[1] for e in ent_events if sheep and e[0] == sheep[0]]})')
ok &= expect(len(mine(ITEM_ENTITY)) > items_before, f'wool drops: {len(mine(ITEM_ENTITY)) - items_before} items')
ok &= expect(any(e[0] == 'sound' and e[1] == 'minecraft:entity.sheep.shear' for e in a.events), 'shear sound')
hold('red_dye')
if len(sheep) > 1:
    interact(sheep[1])
a.pump(0.5)
wool2 = data.get(sheep[1], {}).get(18, 0) if len(sheep) > 1 else 0
ok &= expect(wool2 & 15 == 14, f'red dye turns the other sheep red (wool byte {wool2})')

# Tempting: a pig walks towards a player holding a carrot.
spawn('pig_spawn_egg', 0, 7)
a.pump(0.5)
pigs = mine(PIG)
ok &= expect(len(pigs) == 1, f'a pig: {pigs}')
if pigs:
    p = pigs[0]
    a.move(x + 0.5, y, z + 0.5); a.pump(0.3)
    dist = lambda: ((where[p][0] - x - 0.5) ** 2 + (where[p][2] - z - 0.5) ** 2) ** 0.5
    d0 = dist()
    hold('carrot')
    a.pump(6)
    d1 = dist()
    # TemptGoal stops 2.5 blocks from the player.
    ok &= expect(d1 < d0 - 2 and d1 < 3.5, f'the pig follows the carrot: {d0:.1f} -> {d1:.1f} blocks')
print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
