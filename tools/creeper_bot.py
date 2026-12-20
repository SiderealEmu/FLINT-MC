#!/usr/bin/env python3
# Scripted Java 26.4.1 test of creepers against a creative-mode Flint on a flat world: at
# night a creeper walks up to a survival player, hisses (entity.creeper.primed), swells
# (data 16 = 1) and explodes (EXPLODE, radius 3), hurting the player; a creeper lit with
# flint and steel (data 18) blows up beside a creative player; a lightning bolt charges a
# creeper (data 17), and a charged creeper's blast has radius 6.
#
#   python3 tools/creeper_bot.py ops > <server folder>/ops.json
#   python3 tools/creeper_bot.py <host> <port> <out-dir>
import hashlib, json, os, struct, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, st, vi

NAME = 'Sapper'
if sys.argv[1] == 'ops':
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + NAME.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    print(json.dumps([{'uuid': str(uuid.UUID(bytes=bytes(h))), 'name': NAME, 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
javabot.setup(HOST, PORT, OUT, {'flint_and_steel': 1028})
CREEPER = 32
EXPLODE = 37

history = {}     # entity id -> [(index, value)] in arrival order
damage = []      # (victim, cause entity or None)
blasts = []      # (x, y, z, radius)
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
            if ty == 1 and v >= 1 << 31:
                v -= 1 << 32
        else:
            break  # a type this test does not read: stop here
        history.setdefault(eid, []).append((idx, v))

def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 102:
            parse_data(d)
        elif pid == 26:
            eid, j = javabot.rvi(d, 0); _, j = javabot.rvi(d, j); cause, j = javabot.rvi(d, j)
            damage.append((eid, cause - 1 if cause else None))
        elif pid == EXPLODE:
            blasts.append(struct.unpack('>dddf', d[:28]))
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

ok = True
run('gamerule spawn_mobs false')
run('gamerule mob_griefing false')
run('kill @e[type=!player]')
run('difficulty normal')
run('time set midnight')

# A creeper walks up to a survival player, hisses, swells and blows up.
run('effect give @s resistance 120 2 true')
s0, b0 = len(a.sounds), len(blasts)
c = summon('creeper', CREEPER, x + 6.5, y, z + 0.5)
run('gamemode survival')
boom = wait(lambda: removed(c), 30)
hisses = [s for s in a.sounds[s0:] if s[0] == 'minecraft:entity.creeper.primed']
ok &= expect(1 in values(c, 16), f'it swells (data 16 = 1): {values(c, 16)}')
ok &= expect(bool(hisses) and hisses[0][3:] == (1.0, 0.5), f'with a hiss at pitch 0.5: {hisses[:1]}')
ok &= expect(boom and len(blasts) > b0 and blasts[b0][3] == 3.0, f'then a radius 3 blast: {blasts[b0:]}')
ok &= expect(any(v == a.id and k == c for v, k in damage), f'that hurts the player: {[d for d in damage if d[0] == a.id]}')
run('gamemode creative')
run('effect clear @s')
run('kill @e[type=!player]')

# Flint and steel lights a creeper next to a creative player, who is no target.
a.creative(36, 'flint_and_steel', 1); a.pump(0.3)
s0, b0 = len(a.sounds), len(blasts)
lit = summon('creeper', CREEPER, x + 2.5, y, z + 0.5)
a.send(26, vi(lit) + vi(0) + b'\x00' + b'\x00'); a.pump(0.4)
gone = wait(lambda: removed(lit), 5)
ok &= expect(1 in values(lit, 18), f'it is lit (data 18): {values(lit, 18)}')
ok &= expect(any(s[0] == 'minecraft:item.flintandsteel.use' for s in a.sounds[s0:]), 'with the flint and steel sound')
ok &= expect(gone and len(blasts) > b0, f'and blows up: {blasts[b0:]}')
run('kill @e[type=!player]')

# Lightning charges a creeper; a charged blast has twice the radius.
ch = summon('creeper', CREEPER, x + 8.5, y, z + 0.5)
run(f'summon minecraft:lightning_bolt {x + 8.5} {y} {z + 0.5}')
charged = wait(lambda: 1 in values(ch, 17), 3)
ok &= expect(charged, f'lightning charges it (data 17): {values(ch, 17)}')
run('kill @e[type=!player]')
b0 = len(blasts)
big = summon('creeper', CREEPER, x + 8.5, y, z + 0.5, '{powered:1b,ignited:1b}')
wait(lambda: removed(big), 5)
ok &= expect(len(blasts) > b0 and blasts[b0][3] == 6.0, f'a charged blast has radius 6: {blasts[b0:]}')
run('kill @e[type=!player]')

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
