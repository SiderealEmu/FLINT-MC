#!/usr/bin/env python3
# Scripted Java 26.4.1 test of spiders against a creative-mode Flint on a flat world: at
# night a spider climbs a pillar (the climbing bit of its data 16) and bites the survival
# player standing on it; a cave spider's bite poisons for 7 seconds on normal difficulty; a
# spider jockey (a spider with a skeleton passenger) seats the skeleton with its legs down
# the spider's sides (SET_PASSENGERS, 0.065 up) and the skeleton shoots the player.
#
#   python3 tools/spider_bot.py ops > <server folder>/ops.json
#   python3 tools/spider_bot.py <host> <port> <out-dir>
import hashlib, json, os, struct, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, st

NAME = 'Weaver'
if sys.argv[1] == 'ops':
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + NAME.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    print(json.dumps([{'uuid': str(uuid.UUID(bytes=bytes(h))), 'name': NAME, 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
javabot.setup(HOST, PORT, OUT, {})
CAVE_SPIDER, SKELETON, SPIDER = 22, 120, 129
SET_PASSENGERS = 110
POISON = 18
# Spider seat 0.765 up; a skeleton's riding point is 0.7 up its legs.
JOCKEY_DY = 0.765 - 0.7

history = {}     # entity id -> [(index, value)] in arrival order (byte data values)
born = {}        # entity id -> position it was added at
rides = []       # (vehicle, [passengers]) in arrival order
damage = []      # (victim, cause entity or None)
effects = []     # (effect, amplifier, duration) on the player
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
        elif ty == 1 or ty >= 20:
            v, j = javabot.rvi(d, j)
        else:
            break  # a type this test does not read: stop here
        history.setdefault(eid, []).append((idx, v))

def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; _, j = javabot.rvi(d, j)
            born[eid] = list(struct.unpack('>ddd', d[j:j+24]))
        elif pid == 102:
            parse_data(d)
        elif pid == SET_PASSENGERS:
            v, j = javabot.rvi(d, 0); n, j = javabot.rvi(d, j); ps = []
            for _ in range(n):
                p, j = javabot.rvi(d, j); ps.append(p)
            rides.append((v, ps))
        elif pid == 26:
            eid, j = javabot.rvi(d, 0); _, j = javabot.rvi(d, j); cause, j = javabot.rvi(d, j)
            damage.append((eid, cause - 1 if cause else None))
        elif pid == 136:
            e, j = javabot.rvi(d, 0); eff, j = javabot.rvi(d, j); amp, j = javabot.rvi(d, j); dur, j = javabot.rvi(d, j)
            if e == self.id:
                effects.append((eff, amp, dur))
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

def flag_seen(eid, idx, bit):
    return any(i == idx and v & bit for i, v in history.get(eid, []))

def bitten_by(eid):
    return any(v == a.id and c == eid for v, c in damage)

def riders(v):
    last = [ps for vv, ps in rides if vv == v]
    return last[-1] if last else None

def wait(cond, secs):
    for _ in range(int(secs / 0.25)):
        if cond():
            return True
        a.pump(0.25)
    return cond()

ok = True
run('gamerule spawn_mobs false')
run('kill @e[type=!player]')
run('difficulty normal')
run('time set midnight')

# The player stands on a pillar four blocks high, in sight of a spider (targets need line
# of sight): it climbs the pillar and bites.
run(f'fill {x - 1} {y} {z - 1} {x + 1} {y + 3} {z + 1} stone')
run(f'tp @s {x + 0.5} {y + 4} {z + 0.5}')
sp = summon('spider', SPIDER, x + 5.5, y, z + 0.5)
run('gamemode survival')
climbed = wait(lambda: flag_seen(sp, 16, 1), 20)
ok &= expect(climbed, f'the spider climbs (data 16 bit 1): {[v for i, v in history.get(sp, []) if i == 16]}')
bit = wait(lambda: bitten_by(sp), 30)
ok &= expect(bit, f'it gets out and bites the player: damage {[d for d in damage if d[0] == a.id]}')
flags = [v for i, v in history.get(sp, []) if i == 16]
ok &= expect(1 in flags and 0 in flags[flags.index(1):], f'and stops climbing on flat ground: {flags}')
run('gamemode creative')
run('kill @e[type=!player]')
run(f'fill {x - 1} {y} {z - 1} {x + 1} {y + 3} {z + 1} air')
run(f'tp @s {x + 0.5} {y} {z + 0.5}')
run('effect clear @s')

# A cave spider's bite poisons for 7 seconds on normal difficulty.
effects.clear()
cs = summon('cave_spider', CAVE_SPIDER, x + 3.5, y, z + 0.5)
run('gamemode survival')
poisoned = wait(lambda: any(e[0] == POISON for e in effects), 20)
ok &= expect(poisoned and (POISON, 0, 140) in effects and bitten_by(cs), f'a cave spider bite poisons for 140 ticks: {effects}')
run('gamemode creative')
run('kill @e[type=!player]')
run('effect clear @s')

# A spider jockey: the skeleton sits low on the spider and shoots.
n0 = len(a.events)
run(f'summon minecraft:spider {x + 9.5} {y} {z + 0.5} {{Passengers:[{{id:"minecraft:skeleton",equipment:{{mainhand:{{id:"minecraft:bow",count:1}}}}}}]}}')
a.pump(0.5)
spiders, skeletons = added(SPIDER, n0), added(SKELETON, n0)
ok &= expect(len(spiders) == 1 and len(skeletons) == 1, f'a spider and a skeleton: {spiders} {skeletons}')
spider, sk = (spiders + [-1])[0], (skeletons + [-1])[0]
ok &= expect(riders(spider) == [sk], f'SET_PASSENGERS seats the skeleton on the spider: {rides}')
dy = born.get(sk, [0, 0, 0])[1] - born.get(spider, [0, 0, 0])[1]
ok &= expect(abs(dy - JOCKEY_DY) < 1e-3, f'at {JOCKEY_DY:.3f} above the spider: {dy:.5f}')
run('gamemode survival')
shot = wait(lambda: bitten_by(sk), 30)
ok &= expect(shot, f'the skeleton shoots from the spider: damage {[d for d in damage if d[0] == a.id]}')
run('gamemode creative')
run('kill @e[type=!player]')
run('effect clear @s')

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
