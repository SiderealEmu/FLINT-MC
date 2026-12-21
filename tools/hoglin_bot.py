#!/usr/bin/env python3
# Scripted Java 26.4.1 test of zoglins and hoglins against a creative-mode Flint on a flat
# Overworld: a zoglin leaves a creative player alone, kills a pig (the attack animation, its
# angry and attack sounds, the aggressive flag while it fights) and tosses a survival player
# it hits (set entity motion); a baby zoglin carries the baby flag; a hoglin outside the
# Nether turns into a zoglin after fifteen seconds (with its sound); hoglins immune
# to that charge a survival player; a warped fungus keeps a hoglin off the player beside it;
# two hoglins fed crimson fungus fall in love and have a baby.
#
#   python3 tools/hoglin_bot.py ops > <server folder>/ops.json
#   python3 tools/hoglin_bot.py <host> <port> <out-dir>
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
javabot.setup(HOST, PORT, OUT, {'air': 0, 'crimson_fungus': 332})
HOGLIN, PIG, ZOGLIN = 66, 103, 155
MOB_FLAGS, AGGRESSIVE, BABY = 15, 4, 16
ENTITY_EVENT, SET_ENTITY_DATA, SET_ENTITY_MOTION = 35, 102, 104
IMMUNE = '{IsImmuneToZombification:1b,PersistenceRequired:1b}'

history = {}     # entity id -> [(index, value)] in arrival order
where = {}       # entity id -> position
ent_events = []  # (entity id, event)
pushes = []      # set entity motion of the player: (x, y, z)
orig = javabot.Client.on_packet

def lp_vec3(d, j):
    """A 26.x LpVec3: one zero byte, or three 15-bit numbers and a scale."""
    if d[j] == 0:
        return (0.0, 0.0, 0.0)
    v = d[j] | d[j + 1] << 8 | struct.unpack('>I', d[j + 2:j + 6])[0] << 16
    scale = v & 3
    if v & 4:
        more, _ = javabot.rvi(d, j + 6)
        scale |= more << 2
    part = lambda sh: (((v >> sh) & 32767) / 32766.0 * 2.0 - 1.0) * scale
    return (part(3), part(18), part(33))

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
        elif pid == ENTITY_EVENT:
            ent_events.append((struct.unpack('>i', d[:4])[0], d[4]))
        elif pid == SET_ENTITY_MOTION:
            eid, j = javabot.rvi(d, 0)
            if eid == self.id:
                pushes.append(lp_vec3(d, j))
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

def values(eid, idx):
    return [v for i, v in history.get(eid, []) if i == idx]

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

def swung(eid, since=0):
    return (eid, 4) in ent_events[since:]

def hold(item):
    a.creative(36, item, 1 if item != 'air' else 0); a.pump(0.3)

def interact(eid):
    # Next to it first: a player reaches three blocks.
    if eid in where:
        px, py, pz = where[eid]
        a.move(px - 1.5, y, pz); a.pump(0.2)
    a.send(26, vi(eid) + vi(0) + b'\x00' + b'\x00'); a.pump(0.4)

def hurt(since):
    # Health that went down since event `since` (it also creeps back up between blows).
    hp = [e[1] for e in a.events[since:] if e[0] == 'health']
    return any(b < a_ for a_, b in zip(hp, hp[1:])) or (bool(hp) and hp[0] < health_before(since))

def health_before(since):
    hp = [e[1] for e in a.events[:since] if e[0] == 'health']
    return hp[-1] if hp else 20.0

def dist(eid, px, pz):
    p = where.get(eid)
    return ((p[0] - px) ** 2 + (p[2] - pz) ** 2) ** 0.5 if p else -1.0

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

# A zoglin ignores a creative player and creepers, and kills a pig.
s0, e0, n0 = len(a.sounds), len(ent_events), len(a.events)
zog = summon('zoglin', ZOGLIN, x + 3.5, y, z + 0.5, '{PersistenceRequired:1b}')
a.pump(3.0)
ok &= expect(zog != -1 and not swung(zog, e0) and AGGRESSIVE not in [v & AGGRESSIVE for v in values(zog, MOB_FLAGS)], f'a zoglin (type {ZOGLIN}) leaves a creative player alone: flags {values(zog, MOB_FLAGS)}')
pig = summon('pig', PIG, x + 7.5, y, z + 0.5, '{NoAI:1b,PersistenceRequired:1b}')
wait(lambda: removed(pig, n0), 30)
ok &= expect(removed(pig, n0), f'it kills a pig it sees: pig gone {removed(pig, n0)}')
ok &= expect(swung(zog, e0), f'with its attack animation (entity event 4): {[e for e in ent_events[e0:] if e[0] == zog][:4]}')
ok &= expect(heard(s0, 'entity.zoglin.angry') and heard(s0, 'entity.zoglin.attack'), f'growling when the fight starts and at each blow: {names(s0)}')
flags = [v & AGGRESSIVE for v in values(zog, MOB_FLAGS)]
wait(lambda: [v & AGGRESSIVE for v in values(zog, MOB_FLAGS)][-1:] == [0], 5)
flags = [v & AGGRESSIVE for v in values(zog, MOB_FLAGS)]
ok &= expect(AGGRESSIVE in flags and flags[-1] == 0, f'aggressive (mob flag {AGGRESSIVE}) while it fights, calm after: {flags}')
clear()

# It tosses a survival player it hits.
zog = summon('zoglin', ZOGLIN, x + 2.5, y, z + 0.5, '{PersistenceRequired:1b}')
p0, e0, n0 = len(pushes), len(ent_events), len(a.events)
run('gamemode survival')
wait(lambda: hurt(n0) and len(pushes) > p0, 15)
toss = pushes[p0] if len(pushes) > p0 else (0, 0, 0)
flat = (toss[0] ** 2 + toss[2] ** 2) ** 0.5
ok &= expect(hurt(n0) and swung(zog, e0), f'a zoglin hits a survival player: health {health_before(n0)} -> {a.health}')
ok &= expect(0.19 < flat < 0.71 and 0.0 <= toss[1] < 0.5, f'and tosses them (set entity motion, 0.2 to 0.7 along the ground): {tuple(round(v, 3) for v in toss)}')
clear()

# A baby zoglin.
baby = summon('zoglin', ZOGLIN, x + 3.5, y, z + 2.5, '{IsBaby:1b,NoAI:1b}')
ok &= expect(baby != -1 and values(baby, BABY)[-1:] == [1], f'a baby zoglin carries the baby flag (data {BABY}): {values(baby, BABY)}')
clear()

# A hoglin outside the Nether turns into a zoglin after fifteen seconds.
s0, n0 = len(a.sounds), len(a.events)
hog = summon('hoglin', HOGLIN, x + 4.5, y, z + 0.5, '{PersistenceRequired:1b}')
a.pump(10.0)
ok &= expect(hog != -1 and not removed(hog, n0) and not added(ZOGLIN, n0), f'a hoglin (type {HOGLIN}) in the Overworld is still a hoglin after ten seconds')
wait(lambda: removed(hog, n0) and added(ZOGLIN, n0), 10)
new = added(ZOGLIN, n0)
ok &= expect(removed(hog, n0) and len(new) == 1, f'after fifteen it is a zoglin: hoglin gone {removed(hog, n0)}, zoglins {new}')
ok &= expect(heard(s0, 'entity.hoglin.converted_to_zombified'), f'with the sound of it: {names(s0)}')
clear()

# Hoglins that stay hoglins charge a survival player.
s0, e0 = len(a.sounds), len(ent_events)
h1 = summon('hoglin', HOGLIN, x + 3.5, y, z + 0.5, IMMUNE)
h2 = summon('hoglin', HOGLIN, x + 3.5, y, z + 3.5, IMMUNE)
a.pump(2.0)
ok &= expect(not swung(h1, e0) and not swung(h2, e0), 'hoglins leave a creative player alone')
n0 = len(a.events)
run('gamemode survival')
wait(lambda: swung(h1, e0) and swung(h2, e0), 20)
ok &= expect(swung(h1, e0) and swung(h2, e0) and hurt(n0), f'both charge a survival player and hit: {swung(h1, e0)} {swung(h2, e0)}, health {health_before(n0)} -> {a.health}')
ok &= expect(heard(s0, 'entity.hoglin.angry') and heard(s0, 'entity.hoglin.attack'), f'with their angry and attack sounds: {names(s0)}')
clear()

# A warped fungus beside the player keeps a hoglin away: it is pacified and walks off.
run(f'setblock {x + 1} {y} {z} minecraft:warped_fungus')
hog = summon('hoglin', HOGLIN, x + 5.5, y, z + 0.5, IMMUNE)
a.pump(2.5)
e0, n0 = len(ent_events), len(a.events)
run('gamemode survival')
far = 0.0
for _ in range(60):
    a.pump(0.25)
    far = max(far, dist(hog, x + 1.5, z + 0.5))
ok &= expect(not swung(hog, e0) and not hurt(n0), f'a hoglin does not attack a player standing by a warped fungus: health {health_before(n0)} -> {a.health}')
ok &= expect(far > 8.0, f'it walks away from the fungus (further than 8 blocks): {far:.1f}')
run('gamemode creative')
run(f'setblock {x + 1} {y} {z} minecraft:air')
clear()

# Two hoglins fed crimson fungus fall in love and have a baby.
n0 = len(a.events)
h1 = summon('hoglin', HOGLIN, x + 3.5, y, z - 1.5, IMMUNE)
h2 = summon('hoglin', HOGLIN, x + 3.5, y, z + 2.5, IMMUNE)
hold('crimson_fungus')
for h in (h1, h2):
    for _ in range(3):
        interact(h)
        if (h, 18) in ent_events:
            break
ok &= expect((h1, 18) in ent_events and (h2, 18) in ent_events, f'crimson fungus puts hoglins in love (entity event 18): {[e for e in ent_events if e[0] in (h1, h2) and e[1] == 18]}')
hold('air')
a.move(x + 0.5, y, z + 0.5); a.pump(0.3)
wait(lambda: len(added(HOGLIN, n0)) >= 3, 40)
young = [h for h in added(HOGLIN, n0) if h not in (h1, h2)]
ok &= expect(len(young) == 1 and values(young[0], BABY)[-1:] == [1], f'and they have a baby hoglin: {young} {[values(h, BABY) for h in young]}')

# The end of the test, for the Bedrock watcher.
run('kill @e[type=!player]')
run(f'summon minecraft:armor_stand {x + 2.5} {y} {z + 2.5}')
a.pump(1.0)

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
