#!/usr/bin/env python3
# Scripted Java 26.4.1 test of piglin brutes against a creative-mode Flint on a flat
# Overworld: a summoned brute holds a golden axe and leaves a creative player alone; it
# attacks a survival player (aggressive flag, arm swings, its angry sound) and calms down
# when there is nobody to fight; it kills a wither skeleton; outside the Nether it turns
# into a zombified piglin after fifteen seconds and keeps its axe; a brute taken from its
# home walks back through a wooden door, opening it and shutting it behind it; a brute
# behind the wall that cannot see the player hears of it from the brute the player hit,
# opens the door, comes through and attacks.
#
#   python3 tools/piglin_brute_bot.py ops > <server folder>/ops.json
#   python3 tools/piglin_brute_bot.py <host> <port> <out-dir>
# VANILLA_BLOCKS names the blocks.json of the vanilla data generator (door states).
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
javabot.setup(HOST, PORT, OUT, {'air': 0})
BLOCKS = json.load(open(os.environ.get('VANILLA_BLOCKS', '/tmp/gen/out/reports/blocks.json')))
DOOR_OPEN = {s['id']: s['properties']['open'] == 'true' for s in BLOCKS['minecraft:oak_door']['states']}
BRUTE, WITHER_SKELETON, ZOMBIFIED_PIGLIN = 105, 152, 160
GOLDEN_AXE = 1066
MOB_FLAGS, AGGRESSIVE = 15, 4
DAMAGE_EVENT, SET_ENTITY_DATA, SET_EQUIPMENT, SWING_ANIMATION = 26, 102, 105, 124
ATTACK, PUNCH = 1, 46
IMMUNE = '{IsImmuneToZombification:1b,PersistenceRequired:1b}'

history = {}     # entity id -> [(index, value)] in arrival order
where = {}       # entity id -> position
held = {}        # entity id -> item in its main hand
swings = []      # entity ids, one per main arm swing
damage = []      # (entity hurt, entity that caused it)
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
        elif pid == SET_ENTITY_DATA:
            parse_data(d)
        elif pid == SWING_ANIMATION:
            eid, j = javabot.rvi(d, 0)
            if d[j] == 0:
                swings.append(eid)
        elif pid == DAMAGE_EVENT:
            eid, j = javabot.rvi(d, 0); _, j = javabot.rvi(d, j); cause, j = javabot.rvi(d, j)
            damage.append((eid, cause - 1 if cause else None))
        elif pid == SET_EQUIPMENT:
            eid, j = javabot.rvi(d, 0)
            slot = d[j]; j += 1
            cnt, j = javabot.rvi(d, j)
            if slot & 0x7f == 0:
                held[eid] = javabot.rvi(d, j)[0] if cnt else 0
    orig(self, pid, d)

javabot.Client.on_packet = on_packet

a = join(NAME)
a.health = 20.0
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)

def run(cmd):
    a.send(7, st(cmd)); a.pump(0.5)

def added(ty, since=0):
    return [e[1] for e in a.events[since:] if e[0] == 'add_entity' and e[2] == ty]

def removed(eid, since=0):
    return any(e[0] == 'remove' and eid in e[1] for e in a.events[since:])

def summon(name, ty, px, py, pz, nbt=''):
    n = len(a.events)
    run(f'summon minecraft:{name} {px} {py} {pz} {nbt}'.strip())
    new = added(ty, n)
    return new[0] if new else -1

def flags(eid):
    return [v & AGGRESSIVE for i, v in history.get(eid, []) if i == MOB_FLAGS]

def wait(cond, secs):
    for _ in range(int(secs / 0.25)):
        if cond():
            return True
        a.pump(0.25)
    return cond()

def heard(since, name):
    return any(s[0] == 'minecraft:' + name for s in a.sounds[since:])

def names(since):
    return sorted(set(s[0].replace('minecraft:entity.', '') for s in a.sounds[since:]))[:8]

def hurt(since):
    # Health that went down since event `since` (it also creeps back up between blows).
    before = [e[1] for e in a.events[:since] if e[0] == 'health']
    hp = [before[-1] if before else 20.0] + [e[1] for e in a.events[since:] if e[0] == 'health']
    return any(b < a_ for a_, b in zip(hp, hp[1:]))

def door_states(pos, since=0):
    return [DOOR_OPEN.get(e[2]) for e in a.events[since:] if e[0] == 'block_update' and tuple(e[1]) == pos]

def clear():
    run('gamemode creative')
    run('kill @e[type=!player]')
    a.pump(1.0)
    a.move(x + 0.5, y, z + 0.5); a.pump(0.3)

ok = True
run('gamerule spawn_mobs false')
run('difficulty normal')
run('time set noon')
run('gamemode creative')
# Blows that land but do little harm: the player has to last the whole test.
run('effect give @s minecraft:resistance 100000 3 true')
for _ in range(3):
    run('kill @e[type=!player]')
    a.pump(1.0)
a.move(x + 0.5, y, z + 0.5); a.pump(0.5)

# A summoned brute holds a golden axe and leaves a creative player alone.
w0, s0 = len(swings), len(a.sounds)
b = summon('piglin_brute', BRUTE, x + 4.5, y, z + 0.5)
run('data merge entity @e[type=minecraft:piglin_brute,limit=1,sort=nearest] ' + IMMUNE)
a.pump(3.0)
ok &= expect(b != -1 and held.get(b) == GOLDEN_AXE, f'a piglin brute (type {BRUTE}) spawns holding a golden axe (item {GOLDEN_AXE}): {held.get(b)}')
ok &= expect(b not in swings[w0:] and AGGRESSIVE not in flags(b), f'it leaves a creative player alone: flags {flags(b)}')

# It attacks a survival player.
n0 = len(a.events)
run('gamemode survival')
wait(lambda: hurt(n0) and b in swings[w0:], 15)
ok &= expect(hurt(n0) and b in swings[w0:], f'it attacks a survival player (arm swings): health went down {hurt(n0)}, swings {swings[w0:].count(b)}')
ok &= expect(AGGRESSIVE in flags(b), f'aggressive (mob flag {AGGRESSIVE}) while it fights: {flags(b)}')
ok &= expect(heard(s0, 'entity.piglin_brute.angry'), f'with its angry sound: {names(s0)}')
run('gamemode creative')
wait(lambda: flags(b)[-1:] == [0], 6)
ok &= expect(flags(b)[-1:] == [0], f'and calms down when the player is creative again: {flags(b)[-4:]}')
clear()

# A wither skeleton is its nemesis.
n0, w0 = len(a.events), len(swings)
b = summon('piglin_brute', BRUTE, x + 3.5, y, z + 0.5, '{IsImmuneToZombification:1b,PersistenceRequired:1b,equipment:{mainhand:{id:"minecraft:golden_axe",count:1}}}')
sk = summon('wither_skeleton', WITHER_SKELETON, x + 8.5, y, z + 0.5, '{NoAI:1b,PersistenceRequired:1b}')
wait(lambda: removed(sk, n0), 30)
ok &= expect(sk != -1 and removed(sk, n0) and b in swings[w0:], f'it kills a wither skeleton it sees: skeleton gone {removed(sk, n0)}, swings {swings[w0:].count(b)}, held {held.get(b)}')
clear()

# Outside the Nether a brute turns into a zombified piglin after fifteen seconds.
s0, n0 = len(a.sounds), len(a.events)
b = summon('piglin_brute', BRUTE, x + 5.5, y, z + 0.5)
a.pump(10.0)
ok &= expect(b != -1 and not removed(b, n0) and not added(ZOMBIFIED_PIGLIN, n0), 'a brute in the Overworld is still a brute after ten seconds')
wait(lambda: removed(b, n0) and added(ZOMBIFIED_PIGLIN, n0), 10)
new = added(ZOMBIFIED_PIGLIN, n0)
a.pump(0.5)
ok &= expect(removed(b, n0) and len(new) == 1, f'after fifteen it is a zombified piglin: brute gone {removed(b, n0)}, zombified piglins {new}')
ok &= expect(len(new) == 1 and held.get(new[0]) == GOLDEN_AXE, f'that keeps the golden axe: {[held.get(e) for e in new]}')
ok &= expect(heard(s0, 'entity.piglin_brute.converted_to_zombified'), f'with the sound of it: {names(s0)}')
clear()

# A brute taken from its home walks back to it: through the door, which it opens and (at a
# walk) shuts behind it.
wx = x + 4
# A small room behind the wall (so a brute in it stays near), its only way out the door.
run(f'fill {wx} {y} {z - 4} {wx} {y + 2} {z + 4} minecraft:stone')
run(f'fill {wx + 5} {y} {z - 3} {wx + 5} {y + 2} {z + 3} minecraft:stone')
run(f'fill {wx} {y} {z - 3} {wx + 5} {y + 2} {z - 3} minecraft:stone')
run(f'fill {wx} {y} {z + 3} {wx + 5} {y + 2} {z + 3} minecraft:stone')
run(f'setblock {wx} {y} {z} minecraft:oak_door[half=lower,facing=east]')
run(f'setblock {wx} {y + 1} {z} minecraft:oak_door[half=upper,facing=east]')
a.pump(0.5)
door = (wx, y, z)
n0 = len(a.events)
homer = summon('piglin_brute', BRUTE, x + 2.5, y, z + 0.5)
run('data merge entity @e[type=minecraft:piglin_brute,limit=1,sort=nearest] ' + IMMUNE)
run(f'tp @e[type=minecraft:piglin_brute,limit=1,sort=nearest] {x + 7.5} {y} {z + 0.5}')
a.pump(0.5)
ok &= expect(homer != -1 and where.get(homer, [0])[0] > wx + 1 and not any(door_states(door, n0)), f'a brute is taken behind a wall, away from its home; the door is shut: at {[round(v, 1) for v in where.get(homer, [])]}')
wait(lambda: door_states(door, n0)[-1:] == [False] and True in door_states(door, n0) and where[homer][0] < wx, 60)
states = door_states(door, n0)
ok &= expect(True in states and where[homer][0] < wx, f'it walks home through the door, opening it: {states}, at {[round(v, 1) for v in where.get(homer, [])]}')
ok &= expect(states[-1:] == [False] and True in states, f'and shuts it behind it: {states}')

# A second brute behind the wall cannot see the player, but hears of it from the brute
# the player hits, and comes through the door to attack.
run('effect give @s minecraft:resistance 100000 4 true')
far = summon('piglin_brute', BRUTE, x + 7.5, y, z + 0.5, IMMUNE)
a.pump(2.5)
ok &= expect(far != -1 and AGGRESSIVE not in flags(far), f'a brute behind the wall idles: {flags(far)}')
n0, w0 = len(a.events), len(swings)
run('gamemode survival')
for _ in range(16):
    # Hit the near one (wherever it has strolled to) until the far one has heard of it.
    px, py, pz = where.get(homer, (x + 2.5, y, z + 0.5))
    a.look_at(px, py + 1.0, pz); a.pump(0.1)
    a.send(ATTACK, vi(homer)); a.send(PUNCH); a.pump(0.4)
    if (homer, a.id) in damage:
        break
ok &= expect((homer, a.id) in damage, f'the player hits the brute on its side (damage event): {[d for d in damage if d[0] == homer][:3]}')
wait(lambda: AGGRESSIVE in flags(far), 3)
ok &= expect(AGGRESSIVE in flags(far), f'which makes the brute behind the wall angry too: {flags(far)}')
wait(lambda: far in swings[w0:] and where.get(far, [99])[0] < wx + 0.5, 40)
ok &= expect(far in swings[w0:] and where.get(far, [99])[0] < wx + 0.5, f'it comes through the door and attacks the player on the other side: swings {swings[w0:].count(far)}, at {[round(v, 1) for v in where.get(far, [])]}, door {door_states(door, n0)}')
clear()
run(f'fill {wx} {y} {z - 4} {wx + 5} {y + 2} {z + 4} minecraft:air')

# The end of the test, for the Bedrock watcher.
run('kill @e[type=!player]')
run(f'summon minecraft:armor_stand {x + 2.5} {y} {z + 2.5}')
a.pump(1.0)

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
