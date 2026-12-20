#!/usr/bin/env python3
# Scripted Java 26.4.1 test of cats against a creative-mode Flint on a flat world: a cat
# spawns with a variant and a red collar; raw cod tames it (entity event 7 after some
# smoke, 6), and it sits; a click stands it up; blue dye makes its collar blue; it walks
# over to sit on a chest (sitting pose without being told to sit); it climbs to lie down
# on a raised bed (lying data) and purrs; cat sounds play; a wild cat hunts a rabbit by itself;
# walking cats play the grass block's step sound.
#
#   python3 tools/cat_bot.py <host> <port> <out-dir>
import os, struct, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
ITEM = {'stone': 1, 'cat_spawn_egg': 1312, 'rabbit_spawn_egg': 1324, 'cod': 1214, 'blue_dye': 1234, 'chest': 416, 'white_bed': 1243}
CAT, RABBIT = 21, 113
javabot.setup(HOST, PORT, OUT, ITEM)

where = {}       # entity id -> position
data = {}        # entity id -> {index: value} (the simple types this test reads)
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

a = join('Felix')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)

def near(eid, r=48):
    return eid not in where or (where[eid][0] - x) ** 2 + (where[eid][2] - z) ** 2 < r * r

def mine(ty):
    return [e[1] for e in a.events if e[0] == 'add_entity' and e[2] == ty and near(e[1])]

def go(px, pz):
    a.move(px + 0.5, y, pz + 0.5); a.pump(0.1)

def use_on(item, dx, dz, dy=0):
    # Block clicks only reach about 5 blocks: stand next to the target first. Places on
    # top of the block at height y - 1 + dy.
    go(x + dx, z + dz - 2)
    a.creative(36, item, 1); a.pump(0.2)
    a.use_on(x + dx, y - 1 + dy, z + dz, 1); a.pump(0.4)

def hold(item):
    a.creative(36, item or 'cod', 1 if item else 0)
    a.pump(0.3)

def interact(eid):
    if eid in where:
        px, py, pz = where[eid]
        a.move(px - 1.5, py, pz); a.pump(0.1)
    a.send(26, vi(eid) + vi(0) + b'\x00' + b'\x00'); a.pump(0.4)

# Cats have two sound variants: entity.cat.* (classic) and entity.cat_royal.*.
def sounds(prefix):
    return [e[1] for e in a.events if e[0] == 'sound' and e[1].startswith(prefix)]

ok = True

# A cat with a variant and the default red collar.
use_on('cat_spawn_egg', 3, 0)
a.pump(0.5)
cats = mine(CAT)
ok &= expect(len(cats) == 1, f'a cat: {cats}')
c = cats[0] if cats else -1
ok &= expect(data.get(c, {}).get(20) is not None and data.get(c, {}).get(23) == 14,
             f'variant and red collar (data 20, 23): {data.get(c)}')

# Taming with raw cod.
hold('cod')
tries = 0
while (c, 7) not in ent_events and tries < 40:
    interact(c); tries += 1
a.pump(0.5)
ok &= expect((c, 7) in ent_events, f'cod tames the cat (entity event 7) after {tries} tries')
ok &= expect(tries == 1 or (c, 6) in ent_events, 'failed tries show smoke (entity event 6)')
flags = data.get(c, {}).get(18, 0)
ok &= expect(flags & 4 and flags & 1, f'tame and sitting flags: {flags}')
ok &= expect(data.get(c, {}).get(19) is not None, f'owner set: {data.get(c, {}).get(19)}')

# A click stands it up; blue dye colours its collar.
hold(None)
interact(c)
a.pump(0.5)
flags = data.get(c, {}).get(18, 0)
ok &= expect(flags & 4 and not flags & 1, f'a click stands it up: flags {flags}')
hold('blue_dye')
interact(c)
a.pump(0.5)
ok &= expect(data.get(c, {}).get(23) == 11, f'blue dye makes the collar blue: {data.get(c, {}).get(23)}')

# It sits on a chest of its own accord (CatSitOnBlockGoal).
cx_, cz_ = 3, 4
use_on('chest', cx_, cz_)
go(x, z)
sat = False
for _ in range(90):
    a.pump(0.5)
    p = where.get(c)
    if p and abs(p[0] - (x + cx_ + 0.5)) < 0.8 and abs(p[2] - (z + cz_ + 0.5)) < 0.8 and p[1] > y + 0.5 and data.get(c, {}).get(18, 0) & 1:
        sat = True
        break
p = where.get(c)
ok &= expect(sat, f'the cat sits on the chest: at {[round(v, 2) for v in p] if p else None}, flags {data.get(c, {}).get(18)}')

# A bed draws it to lie down (CatLieOnBlockGoal), and it purrs. Vanilla's search for a
# bed to lie on starts two layers down and skips the cat's own layers (-2, 3, -3, 4...),
# so the bed goes on a two-block column, with steps up to its foot. The goal walks to the
# block above the bed and paths end one block short of it, so with both halves free the
# cat can stop on the other half and never count as there (vanilla does the same). A stone
# on the head leaves the foot as the only place to lie.
bx, bz = -3, 2
for dx, height in ((bx - 2, 1), (bx - 1, 2), (bx, 2)):
    for h in range(height):
        use_on('stone', dx, bz, h)
use_on('stone', bx, bz + 1, 0)
use_on('stone', bx, bz + 1, 1)
use_on('white_bed', bx, bz, 2)
a.sneak(True); a.pump(0.2)
use_on('stone', bx, bz + 1, 3)
a.sneak(False); a.pump(0.2)
go(x, z)
lay = False
for _ in range(60):
    a.pump(0.5)
    if data.get(c, {}).get(21) == 1:
        lay = True
        break
ok &= expect(lay, f'the cat lies on the bed (data 21): {data.get(c, {}).get(21)}, at {where.get(c)}')
a.pump(1.0)
ok &= expect(any(s.endswith('.purr') for s in sounds('minecraft:entity.cat')), f'a lying cat purrs: {set(sounds("minecraft:entity.cat"))}')

# A wild cat hunts a rabbit on its own.
for step in range(1, 4):
    go(x - 17, z + step * 3); a.pump(0.3)
a.creative(36, 'cat_spawn_egg', 1); a.pump(0.2)
a.use_on(x - 18, y - 1, z + 11, 1); a.pump(0.6)
a.creative(36, 'rabbit_spawn_egg', 1); a.pump(0.2)
a.use_on(x - 15, y - 1, z + 11, 1); a.pump(0.6)
a.pump(0.5)
wild = [e for e in mine(CAT) if e != c]
prey = mine(RABBIT)
ok &= expect(len(wild) == 1 and len(prey) >= 1, f'a wild cat {wild} and a rabbit {prey}')
wild_id = wild[0] if wild else -2
for _ in range(60):
    if any(cause == wild_id for _, cause in damage):
        break
    a.pump(0.5)
ok &= expect(any(cause == wild_id for _, cause in damage), f'the wild cat hunts: {[(v, k) for v, k in damage if k == wild_id]}')
ok &= expect(len(sounds('minecraft:entity.cat')) > 0, f'cat sounds: {set(sounds("minecraft:entity.cat"))}')
# Cats have no step sound of their own: they play the block's (grass: 0.15 volume, neutral source).
grass = [x for x in a.sounds if x[0] == 'minecraft:block.grass.step']
ok &= expect(len(grass) >= 2 and all(x[1] == 6 and x[3] == 0.15 and x[4] == 1.0 for x in grass), f'cats step on grass with its sound: {grass[:3]} ({len(grass)})')

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
