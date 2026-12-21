#!/usr/bin/env python3
# Scripted Java 26.4.1 test of blazes and ghasts against a creative-mode Flint on a flat
# world: a blaze burns (its charged flag), looses three small fireballs at a survival player
# (level event 1018 each) and stops burning, and water hurts it; a ghast opens its mouth
# (charging data), cries (level event 1015) and spits a large fireball (1016); a fireball the
# player punches back kills a ghast.
#
#   python3 tools/nether_bot.py ops > <server folder>/ops.json
#   python3 tools/nether_bot.py <host> <port> <out-dir>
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
javabot.setup(HOST, PORT, OUT, {})
BLAZE, GHAST, FIREBALL, SMALL_FIREBALL = 14, 59, 53, 123
BLAZE_FLAGS, GHAST_IS_CHARGING = 16, 16

history = {}     # entity id -> [(index, value)] in arrival order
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
        elif ty == 17:  # effect particles: each an entity_effect type and its colour
            cnt, j = javabot.rvi(d, j)
            for _ in range(cnt):
                _, j = javabot.rvi(d, j); j += 4
            v = cnt
        elif ty in (1, 14, 15) or ty >= 20:
            v, j = javabot.rvi(d, j)
        else:
            break  # a type this test does not read (items, text...): stop here
        history.setdefault(eid, []).append((idx, v))

def on_packet(self, pid, d):
    if self.state == 'play' and pid == 102:
        parse_data(d)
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

def level_events(ev, since=0):
    return [i for i, e in enumerate(a.events[since:]) if e[0] == 'level_event' and e[1] == ev]

def heard(since, name):
    return any(s[0] == 'minecraft:' + name for s in a.sounds[since:])

def removed(eid, since=0):
    return any(e[0] == 'remove' and eid in e[1] for e in a.events[since:])

def calm():
    run('gamemode creative')
    run('kill @e[type=!player]')
    run('effect give @s minecraft:instant_health 1 5 true')
    run(f'fill {x - 6} {y} {z - 6} {x + 14} {y + 6} {z + 6} minecraft:air')
    a.pump(1.0)

ok = True
run('gamerule spawn_mobs false')
run('difficulty normal')
run('time set noon')
for _ in range(4):
    run('kill @e[type=!player]')
    a.pump(1.0)

# A blaze burns for three seconds, then looses three small fireballs at a survival player.
b = summon('blaze', BLAZE, x + 8.5, y, z + 0.5)
n0 = len(a.events)
run('gamemode survival')
wait(lambda: len(added(SMALL_FIREBALL, n0)) >= 3, 25)
balls = added(SMALL_FIREBALL, n0)
ok &= expect(b != -1 and 1 in values(b, BLAZE_FLAGS), f'a blaze (type {BLAZE}) burns before it shoots (flags, data {BLAZE_FLAGS}): {values(b, BLAZE_FLAGS)}')
ok &= expect(len(balls) >= 3, f'it looses three small fireballs (type {SMALL_FIREBALL}): {len(balls)}')
ok &= expect(len(level_events(1018, n0)) >= 3, f'each with the shot sound (level event 1018): {len(level_events(1018, n0))}')
wait(lambda: after(values(b, BLAZE_FLAGS), 1, 0), 6)
ok &= expect(after(values(b, BLAZE_FLAGS), 1, 0), f'and stops burning after the volley: {values(b, BLAZE_FLAGS)}')
run('gamemode creative')

# Water hurts it.
s0 = len(a.sounds)
run('execute at @e[type=minecraft:blaze,limit=1] run setblock ~ ~ ~ minecraft:water')
wait(lambda: heard(s0, 'entity.blaze.hurt'), 6)
ok &= expect(heard(s0, 'entity.blaze.hurt'), f'water hurts a blaze (hurt sound): {sorted(set(q[0] for q in a.sounds[s0:]))[:6]}')
calm()

# A ghast level with a survival player cries, opens its mouth and spits a large fireball.
# (One that drifts out of the four blocks of height in which it takes a target, before it
# has looked, never attacks: try again with a new one.)
g, n0, shot = -1, 0, False
for _ in range(6):
    run('gamemode survival')
    n0 = len(a.events)
    g = summon('ghast', GHAST, x + 20.5, y, z + 0.5)
    shot = wait(lambda: bool(added(FIREBALL, n0)), 8)
    run('gamemode creative')
    if shot:
        break
    run('kill @e[type=minecraft:ghast]')
    a.pump(1.0)
ok &= expect(g != -1 and shot, f'a ghast (type {GHAST}) spits a large fireball (type {FIREBALL}) at a survival player')
ok &= expect(1 in values(g, GHAST_IS_CHARGING), f'its mouth opens first (charging, data {GHAST_IS_CHARGING}): {values(g, GHAST_IS_CHARGING)}')
cries, shots = level_events(1015, n0), level_events(1016, n0)
ok &= expect(bool(cries) and bool(shots) and cries[0] < shots[0], f'the warning cry (level event 1015) comes before the shot (1016): {cries[:2]} {shots[:2]}')
wait(lambda: after(values(g, GHAST_IS_CHARGING), 1, 0), 4)
ok &= expect(after(values(g, GHAST_IS_CHARGING), 1, 0), f'and its mouth shuts again: {values(g, GHAST_IS_CHARGING)}')
calm()

# A fireball punched back (the player looks south, at the ghast) kills a ghast.
a.look(0.0, 0.0)
a.pump(0.3)
g2 = summon('ghast', GHAST, x + 0.5, y, z + 12.5, '{NoAI:1b}')
n0, s0 = len(a.events), len(a.sounds)
fb = summon('fireball', FIREBALL, x + 0.5, y + 1.5, z + 2.5)
a.pump(0.3)
a.send(1, vi(fb))
wait(lambda: heard(s0, 'entity.ghast.death') and removed(g2, n0), 8)
ok &= expect(g2 != -1 and fb != -1 and heard(s0, 'entity.ghast.death'), f'a fireball punched back kills the ghast (death sound): {sorted(set(q[0] for q in a.sounds[s0:]))[:6]}')
ok &= expect(removed(g2, n0), 'and it is gone')
calm()

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
