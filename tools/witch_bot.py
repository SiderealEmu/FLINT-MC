#!/usr/bin/env python3
# Scripted Java 26.4.1 test of silverfish, witches and phantoms against a creative-mode Flint on
# a flat world: a broken infested block lets a silverfish out (with the spawn puff, entity
# event 20) and a hurt silverfish calls more out of the blocks around it; a witch throws splash
# potions at a survival player and drinks a healing potion when hurt (using-item flag, drink
# sound, the potion in its hand); a phantom shows its size, circles in the air, then swoops at a survival player and
# bites (swoop sound, level event 1039, health drops).
#
#   python3 tools/witch_bot.py ops > <server folder>/ops.json
#   python3 tools/witch_bot.py <host> <port> <out-dir>
import hashlib, json, os, struct, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, st, vi

NAME = 'Hexer'
if sys.argv[1] == 'ops':
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + NAME.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    print(json.dumps([{'uuid': str(uuid.UUID(bytes=bytes(h))), 'name': NAME, 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
javabot.setup(HOST, PORT, OUT, {})
SILVERFISH, WITCH, PHANTOM, SPLASH_POTION = 119, 150, 102, 110
WITCH_USING_ITEM, PHANTOM_SIZE = 17, 16

history = {}     # entity id -> [(index, value)] in arrival order
pos = {}         # entity id -> [x, y, z]
entity_events = []
equipment = []   # (entity id, first slot, its item count) of each set equipment packet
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
        elif ty == 18:  # villager data: type, profession, level
            t, j = javabot.rvi(d, j); p, j = javabot.rvi(d, j); lv, j = javabot.rvi(d, j)
            v = (t, p, lv)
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
    if self.state == 'play':
        if pid == 102:
            parse_data(d)
        elif pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; _, j = javabot.rvi(d, j)
            pos[eid] = list(struct.unpack('>ddd', d[j:j+24]))
        elif pid == 36:
            eid, j = javabot.rvi(d, 0)
            pos[eid] = javabot.read_path(d, j)[0]
        elif pid in (55, 56):
            eid, j = javabot.rvi(d, 0)
            if eid in pos:
                for k, v in enumerate(javabot.read_delta(d, j)[0]):
                    pos[eid][k] += v
        elif pid == 35:
            e, ev = struct.unpack('>iB', d[:5])
            entity_events.append((e, ev))
        elif pid == 105:  # set equipment: the first slot listed and how many items it holds
            eid, j = javabot.rvi(d, 0)
            cnt, _ = javabot.rvi(d, j + 1)
            equipment.append((eid, d[j] & 0x7f, cnt))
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
    return [e for e in a.events[since:] if e[0] == 'level_event' and e[1] == ev]

def heard(since, name):
    return any(s[0] == 'minecraft:' + name for s in a.sounds[since:])

ok = True
run('gamerule spawn_mobs false')
run('difficulty normal')
run('time set midnight')
for _ in range(4):
    run('kill @e[type=!player]')
    a.pump(1.0)

# Breaking an infested block lets a silverfish out.
n0 = len(a.events)
run(f'setblock {x + 3} {y} {z} minecraft:infested_stone')
run(f'setblock {x + 3} {y} {z} minecraft:air destroy')
wait(lambda: added(SILVERFISH, n0), 3)
a.pump(0.5)
fish = added(SILVERFISH, n0)
ok &= expect(len(fish) == 1, f'a silverfish (type {SILVERFISH}) crawls out of a broken infested block: {fish}')
ok &= expect(bool(fish) and (fish[0], 20) in entity_events, f'with a puff of smoke (entity event 20): {[e for e in entity_events if e[0] in fish]}')

# Hurt by a player, it calls out the ones hiding around it.
for dx, dz in ((2, 2), (4, -2), (5, 1), (1, -3), (3, 3)):
    run(f'setblock {x + dx} {y} {z + dz} minecraft:infested_stone')
n0 = len(a.events)
for _ in range(6):
    run('damage @e[type=minecraft:silverfish,limit=1,sort=nearest] 1 minecraft:player_attack by @s')
    a.pump(1.5)
    if added(SILVERFISH, n0):
        break
ok &= expect(bool(added(SILVERFISH, n0)), f'a hurt silverfish wakes the ones in the blocks around it: {added(SILVERFISH, n0)}')
run('kill @e[type=!player]')
run(f'fill {x + 1} {y} {z - 3} {x + 5} {y} {z + 3} minecraft:air')
a.pump(1.0)

# A witch throws splash potions at a survival player.
w = summon('witch', WITCH, x + 6.5, y, z + 0.5)
n0, s0 = len(a.events), len(a.sounds)
run('gamemode survival')
wait(lambda: added(SPLASH_POTION, n0), 10)
ok &= expect(w != -1 and bool(added(SPLASH_POTION, n0)), f'a witch (type {WITCH}) throws a splash potion (type {SPLASH_POTION})')
ok &= expect(heard(s0, 'entity.witch.throw'), f'with the throw sound: {[q[0] for q in a.sounds[s0:]][:6]}')
run('gamemode creative')
run('effect clear @s')
run('effect give @s minecraft:instant_health 1 5 true')

# Hurt, it drinks a healing potion.
s0 = len(a.sounds)
run('damage @e[type=minecraft:witch,limit=1] 15 minecraft:generic')
wait(lambda: 1 in values(w, WITCH_USING_ITEM) and heard(s0, 'entity.witch.drink'), 30)
ok &= expect(1 in values(w, WITCH_USING_ITEM), f'a hurt witch drinks a potion (using item, data {WITCH_USING_ITEM}): {values(w, WITCH_USING_ITEM)}')
ok &= expect(heard(s0, 'entity.witch.drink'), 'with the drink sound')
a.pump(0.3)
ok &= expect((w, 0, 1) in equipment, f'the potion shows in its hand (set equipment): {[q for q in equipment if q[0] == w]}')
# (Still hurt, it may reach for the next potion right away: look for the first one ending.)
wait(lambda: after(values(w, WITCH_USING_ITEM), 1, 0), 5)
a.pump(0.3)
ok &= expect(after(values(w, WITCH_USING_ITEM), 1, 0), 'and puts the bottle away after 1.6 seconds')
held = [q for q in equipment if q[0] == w]
ok &= expect(after(held, (w, 0, 1), (w, 0, 0)), f'leaving its hand empty: {held}')
run('kill @e[type=!player]')
a.pump(1.0)

# A phantom shows its size and circles above while the player is in creative.
f = summon('phantom', PHANTOM, x + 0.5, y + 14, z + 0.5, '{size:2}')
ok &= expect(f != -1 and 2 in values(f, PHANTOM_SIZE), f'a size 2 phantom (type {PHANTOM}, data {PHANTOM_SIZE}): {values(f, PHANTOM_SIZE)}')
start = list(pos.get(f, [x, y + 14, z]))
far, low = [0.0], [start[1]]
def circling():
    q = pos.get(f, start)
    far[0] = max(far[0], ((q[0] - start[0]) ** 2 + (q[2] - start[2]) ** 2) ** 0.5)
    low[0] = min(low[0], q[1])
    return far[0] > 4
wait(circling, 8)
ok &= expect(far[0] > 4 and low[0] > y + 3, f'it circles in the air: {far[0]:.1f} blocks across, lowest {low[0] - y:.1f} above the ground')

# In survival the player gets swooped at and bitten.
n0, s0 = len(a.events), len(a.sounds)
run('gamemode survival')
bitten = wait(lambda: getattr(a, 'health', None) is not None and a.health < 20 and bool(level_events(1039, n0)), 60)
ok &= expect(heard(s0, 'entity.phantom.swoop'), f'it swoops (sound): {sorted(set(q[0] for q in a.sounds[s0:]))[:6]}')
ok &= expect(bitten, f'and bites (level event 1039, health {getattr(a, "health", None)})')
run('gamemode creative')
run('kill @e[type=!player]')
a.pump(1.0)

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
