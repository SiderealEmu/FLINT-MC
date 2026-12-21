#!/usr/bin/env python3
# Scripted Java 26.4.1 test of the zombie relatives against a creative-mode Flint on a flat
# world: zombie villagers show villager data (type, profession, level); a golden apple cures a
# weakened one (converting flag, entity event 16) and a converting one turns into a villager
# that keeps its data (level event 1027); a zombie that kills a villager on Hard infects it
# (level event 1026, a new zombie villager); hurting one zombified piglin turns its neighbours
# on the player too; a drowned with a trident throws it at a survival player in the water.
#
#   python3 tools/zombie_kin_bot.py ops > <server folder>/ops.json
#   python3 tools/zombie_kin_bot.py <host> <port> <out-dir>
import hashlib, json, os, struct, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, st, vi

NAME = 'Rotter'
if sys.argv[1] == 'ops':
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + NAME.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    print(json.dumps([{'uuid': str(uuid.UUID(bytes=bytes(h))), 'name': NAME, 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
javabot.setup(HOST, PORT, OUT, {'golden_apple': 1123})
ZOMBIE, ZOMBIE_VILLAGER, ZOMBIFIED_PIGLIN, VILLAGER, DROWNED, TRIDENT = 156, 159, 160, 145, 39, 141
MOB_FLAGS, ZV_CONVERTING, ZV_DATA, V_DATA = 15, 20, 21, 19
AGGRESSIVE = 4

history = {}     # entity id -> [(index, value)] in arrival order
pos = {}         # entity id -> [x, y, z]
entity_events = []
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
        elif pid == 35:
            e, ev = struct.unpack('>iB', d[:5])
            entity_events.append((e, ev))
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

def level_events(ev, since=0):
    return [e for e in a.events[since:] if e[0] == 'level_event' and e[1] == ev]

def heard(since, name):
    return any(s[0] == 'minecraft:' + name for s in a.sounds[since:])

ok = True
run('gamerule spawn_mobs false')
run('difficulty hard')
run('time set midnight')
for _ in range(4):
    run('kill @e[type=!player]')
    a.pump(1.0)
# A pen keeps the mobs near the player.
run(f'fill {x - 2} {y - 1} {z - 4} {x + 9} {y + 3} {z + 4} glass hollow')

# Zombie villagers come with villager data: a biome type, one of 15 professions, level 1.
zv = summon('zombie_villager', ZOMBIE_VILLAGER, x + 4.5, y, z + 0.5, '{NoAI:1b}')
data = values(zv, ZV_DATA)
ok &= expect(zv != -1 and bool(data) and 0 <= data[-1][0] <= 6 and 0 <= data[-1][1] <= 14 and data[-1][2] == 1,
             f'a zombie villager (type {ZOMBIE_VILLAGER}) with villager data (data {ZV_DATA}): {data}')

# A golden apple cures it while it has Weakness.
run('effect give @e[type=minecraft:zombie_villager] minecraft:weakness 60')
a.creative(36, 'golden_apple', 1); a.pump(0.3)
a.move(x + 3.0, y, z + 0.5); a.pump(0.2)
a.send(26, vi(zv) + vi(0) + b'\x00' + b'\x00')
wait(lambda: 1 in values(zv, ZV_CONVERTING), 3)
ok &= expect(1 in values(zv, ZV_CONVERTING), f'a golden apple starts curing it (converting, data {ZV_CONVERTING}): {values(zv, ZV_CONVERTING)}')
ok &= expect((zv, 16) in entity_events, f'with entity event 16: {[e for e in entity_events if e[0] == zv]}')
run('kill @e[type=minecraft:zombie_villager]')
a.pump(1.0)

# A zombie villager whose cure is nearly done becomes a villager with the same data.
n0 = len(a.events)
summon('zombie_villager', ZOMBIE_VILLAGER, x + 4.5, y, z + 0.5,
       '{NoAI:1b,ConversionTime:30,VillagerDataFinalized:1b,VillagerData:{type:"minecraft:snow",profession:"minecraft:librarian",level:2}}')
wait(lambda: added(VILLAGER, n0), 6)
a.pump(0.5)
vs = added(VILLAGER, n0)
vdata = values(vs[0], V_DATA) if vs else []
ok &= expect(bool(vs) and (4, 9, 2) in vdata, f'it turns into a villager (type {VILLAGER}) that keeps snow/librarian/level 2: {vdata}')
ok &= expect(bool(level_events(1027, n0)), 'with level event 1027 (zombie villager cured)')
run('kill @e[type=!player]')
a.pump(1.0)

# On Hard, a villager a zombie kills becomes a zombie villager.
n0 = len(a.events)
summon('villager', VILLAGER, x + 6.5, y, z + 0.5, '{NoAI:1b,Health:1f,VillagerDataFinalized:1b,VillagerData:{type:"minecraft:desert",profession:"minecraft:farmer",level:1}}')
summon('zombie', ZOMBIE, x + 4.5, y, z + 0.5)
wait(lambda: added(ZOMBIE_VILLAGER, n0), 12)
a.pump(0.5)
zvs = added(ZOMBIE_VILLAGER, n0)
zdata = values(zvs[0], ZV_DATA) if zvs else []
ok &= expect(bool(zvs) and (0, 5, 1) in zdata, f'a zombie infects the villager it kills: zombie villagers {zvs}, data {zdata}')
ok &= expect(bool(level_events(1026, n0)), 'with level event 1026 (villager infected)')
run('kill @e[type=!player]')
a.pump(1.0)

# Hurting one zombified piglin angers the others near it.
p1 = summon('zombified_piglin', ZOMBIFIED_PIGLIN, x + 5.5, y, z + 2.5)
p2 = summon('zombified_piglin', ZOMBIFIED_PIGLIN, x + 6.5, y, z - 2.5)
a.pump(1.0)
calm = not any(v & AGGRESSIVE for v in values(p1, MOB_FLAGS) + values(p2, MOB_FLAGS))
ok &= expect(p1 != -1 and p2 != -1 and calm, f'two calm zombified piglins: {values(p1, MOB_FLAGS)} {values(p2, MOB_FLAGS)}')
run('gamemode survival')
s0 = len(a.sounds)
run(f'damage @e[type=minecraft:zombified_piglin,limit=1,sort=nearest] 1 minecraft:player_attack by @s')
angry = lambda: all(any(v & AGGRESSIVE for v in values(p, MOB_FLAGS)) for p in (p1, p2))
wait(angry, 6)
ok &= expect(angry(), f'both turn on the player (aggressive flag): {values(p1, MOB_FLAGS)} {values(p2, MOB_FLAGS)}')
wait(lambda: heard(s0, 'entity.zombified_piglin.angry'), 6)
ok &= expect(heard(s0, 'entity.zombified_piglin.angry'), 'and sound angry')
run('gamemode creative')
run('effect give @s minecraft:instant_health 1 5 true')
run('kill @e[type=!player]')
a.pump(1.0)

# A drowned with a trident throws it at a survival player in the water (by day, too).
run('time set noon')
run(f'fill {x + 2} {y - 3} {z - 3} {x + 8} {y - 1} {z + 3} water')
a.move(x + 3.5, y - 2, z + 0.5); a.pump(0.5)
n0 = len(a.events)
s0 = len(a.sounds)
summon('drowned', DROWNED, x + 7.5, y - 2, z + 0.5, '{equipment:{mainhand:{id:"minecraft:trident",count:1}}}')
run('gamemode survival')
wait(lambda: added(TRIDENT, n0), 15)
ok &= expect(bool(added(TRIDENT, n0)), f'the drowned throws its trident (type {TRIDENT})')
ok &= expect(heard(s0, 'entity.drowned.shoot'), f'with the drowned shoot sound: {[q[0] for q in a.sounds[s0:]][:8]}')
run('gamemode creative')
a.move(x + 0.5, y, z + 0.5); a.pump(0.3)
run('kill @e[type=!player]')
run(f'fill {x - 2} {y - 3} {z - 4} {x + 9} {y + 3} {z + 4} air')
a.pump(1.0)

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
