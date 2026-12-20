#!/usr/bin/env python3
# Scripted Java 26.4.1 test of mobs riding mobs against a creative-mode Flint on a flat world:
# /summon with Passengers seats a pig on a cow and a baby zombie on a chicken (a chicken
# jockey) at their vanilla seats, each with SET_PASSENGERS; a passenger that dies leaves an
# empty seat; a vehicle that goes drops its rider (which is then synced on its own); and a
# stack put away with its chunk comes back riding when the player returns.
#
#   python3 tools/ride_bot.py ops > <server folder>/ops.json
#   python3 tools/ride_bot.py <host> <port> <out-dir>
import hashlib, json, math, os, struct, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, st

NAME = 'Rider'
if sys.argv[1] == 'ops':
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + NAME.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    print(json.dumps([{'uuid': str(uuid.UUID(bytes=bytes(h))), 'name': NAME, 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
javabot.setup(HOST, PORT, OUT, {})
CHICKEN, COW, PIG, ZOMBIE = 26, 30, 103, 156
SET_PASSENGERS, POSITION_SYNC = 110, 36
# Seats from the 26.4.1 entity types: cow 1.36875, chicken (0, 0.7, -0.1); a baby zombie's
# vehicle attachment is 0.1875.
COW_SEAT, CHICKEN_SEAT, BABY_ZOMBIE_POINT = 1.36875, 0.7, 0.1875

born = {}        # entity id -> position it was added at
rides = []       # (vehicle, [passengers]) in arrival order
syncs = []       # entity ids given an absolute position (ENTITY_POSITION_SYNC)
orig = javabot.Client.on_packet

def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; _, j = javabot.rvi(d, j)
            born[eid] = list(struct.unpack('>ddd', d[j:j+24]))
        elif pid == SET_PASSENGERS:
            v, j = javabot.rvi(d, 0); n, j = javabot.rvi(d, j); ps = []
            for _ in range(n):
                p, j = javabot.rvi(d, j); ps.append(p)
            rides.append((v, ps))
        elif pid == POSITION_SYNC:
            eid, j = javabot.rvi(d, 0)
            syncs.append(eid)
    orig(self, pid, d)

javabot.Client.on_packet = on_packet

a = join(NAME)
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)

def run(cmd):
    a.send(7, st(cmd)); a.pump(0.5)

def added(ty, since=0):
    return [e[1] for e in a.events[since:] if e[0] == 'add_entity' and e[2] == ty]

def removed(eid):
    return any(e[0] == 'remove' and eid in e[1] for e in a.events)

def wait(cond, secs):
    for _ in range(int(secs / 0.25)):
        if cond():
            return True
        a.pump(0.25)
    return cond()

def riders(v):
    last = [ps for vv, ps in rides if vv == v]
    return last[-1] if last else None

ok = True
run('gamerule spawn_mobs false')
run('kill @e[type=!player]')
run('time set midnight')  # zombies burn in daylight

# A pig on a cow, at the cow's seat (the pig's own attachment point is its feet).
n0 = len(a.events)
run(f'summon minecraft:cow {x + 4.5} {y} {z + 0.5} {{Passengers:[{{id:"minecraft:pig"}}]}}')
a.pump(0.5)
cows, pigs = added(COW, n0), added(PIG, n0)
ok &= expect(len(cows) == 1 and len(pigs) == 1, f'a cow and a pig: {cows} {pigs}')
cow, pig = (cows + [-1])[0], (pigs + [-1])[0]
ok &= expect(riders(cow) == [pig], f'SET_PASSENGERS seats the pig on the cow: {rides}')
dy = born.get(pig, [0, 0, 0])[1] - born.get(cow, [0, 0, 0])[1]
ok &= expect(abs(dy - COW_SEAT) < 1e-3, f'at the cow seat height {COW_SEAT}: {dy:.5f}')

# A chicken jockey: a baby zombie on a chicken, 0.1 behind the chicken's middle.
n0 = len(a.events)
run(f'summon minecraft:chicken {x - 4.5} {y} {z + 0.5} {{Passengers:[{{id:"minecraft:zombie",IsBaby:1b}}]}}')
a.pump(0.5)
chickens, zombies = added(CHICKEN, n0), added(ZOMBIE, n0)
ok &= expect(len(chickens) == 1 and len(zombies) == 1, f'a chicken and a zombie: {chickens} {zombies}')
chicken, zombie = (chickens + [-1])[0], (zombies + [-1])[0]
ok &= expect(riders(chicken) == [zombie], f'the zombie rides the chicken: {rides}')
c, zz = born.get(chicken, [0, 0, 0]), born.get(zombie, [0, 0, 0])
dy, dh = zz[1] - c[1], math.hypot(zz[0] - c[0], zz[2] - c[2])
ok &= expect(abs(dy - (CHICKEN_SEAT - BABY_ZOMBIE_POINT)) < 1e-3 and abs(dh - 0.1) < 1e-3, f'seat 0.5125 up and 0.1 back: {dy:.5f} {dh:.5f}')

# The pig dies: once it is gone the cow's seat is empty.
run('kill @e[type=pig]')
emptied = wait(lambda: riders(cow) == [], 4)
ok &= expect(emptied and removed(pig), f'the cow carries nobody after the pig is gone: {riders(cow)}, pig removed {removed(pig)}')

# The chicken goes: the zombie stays (not removed) and gets its own absolute position.
s0 = len(syncs)
run('kill @e[type=chicken]')
gone = wait(lambda: removed(chicken), 4)
synced = wait(lambda: zombie in syncs[s0:], 3)
ok &= expect(gone and not removed(zombie), f'the chicken is gone and the zombie is not: {removed(chicken)}, {removed(zombie)}')
ok &= expect(synced, f'the zombie, off its mount, is synced on its own: {syncs[s0:]}')
run('kill @e[type=!player]')

# A stack saved with its chunk: far away and back, it comes back riding.
n0 = len(a.events)
run(f'summon minecraft:cow {x + 4.5} {y} {z + 4.5} {{Passengers:[{{id:"minecraft:pig"}}]}}')
a.pump(0.5)
old = added(COW, n0) + added(PIG, n0)
run(f'tp @s {x + 600} {y} {z}')
a.pump(4)
gone = all(removed(e) for e in old)
n1 = len(a.events)
run(f'tp @s {x} {y} {z}')
back = wait(lambda: added(COW, n1) and added(PIG, n1), 10)
a.pump(1)
cow2, pig2 = (added(COW, n1) + [-1])[0], (added(PIG, n1) + [-1])[0]
ok &= expect(gone and back, f'the stack went with its chunk and came back: gone {gone}, back {added(COW, n1)} {added(PIG, n1)}')
ok &= expect(riders(cow2) == [pig2], f'still riding: {riders(cow2)} for pig {pig2}')
run('kill @e[type=!player]')

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
