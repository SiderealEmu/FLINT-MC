#!/usr/bin/env python3
# Scripted Java 26.4.1 test of zombies and husks against a creative-mode Flint on a flat
# world: zombies burn in daylight and husks do not; a baby zombie has the baby data flag and
# the +50% speed modifier; at night a zombie chases a survival player, raises its arms and
# hits; a husk's hit gives hunger; a zombie under water turns into a drowned, one in powder
# snow into a frostbite, and a husk under water into a zombie (each with its level event);
# on hard difficulty a hit zombie calls a reinforcement.
#
#   python3 tools/zombie_bot.py ops > <server folder>/ops.json
#   python3 tools/zombie_bot.py <host> <port> <out-dir>
import hashlib, json, os, struct, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi, st

NAME = 'Survivor'
if sys.argv[1] == 'ops':
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + NAME.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    print(json.dumps([{'uuid': str(uuid.UUID(bytes=bytes(h))), 'name': NAME, 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
javabot.setup(HOST, PORT, OUT, {})
ZOMBIE, HUSK, DROWNED, FROSTBITE = 156, 69, 39, 57
HUNGER, MOVE_SPEED = 16, 26

where = {}       # entity id -> position
born = {}        # entity id -> position it was added at
data = {}        # entity id -> {index: value} (the simple types this test reads)
history = {}     # entity id -> [(index, value)] in arrival order
damage = []      # (victim, cause entity or None)
effects = []     # (effect, amplifier, duration) on the player
attrs = {}       # entity id -> {attribute: (base, [(modifier id, amount, operation)])}
orig = javabot.Client.on_packet

def f64(b, j): return struct.unpack('>d', b[j:j+8])[0], j + 8

def parse_data(d):
    eid, j = javabot.rvi(d, 0)
    vals = data.setdefault(eid, {})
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
        vals[idx] = v
        history.setdefault(eid, []).append((idx, v))

def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; _, j = javabot.rvi(d, j)
            where[eid] = list(struct.unpack('>ddd', d[j:j+24]))
            born[eid] = list(where[eid])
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
        elif pid == 26:
            eid, j = javabot.rvi(d, 0); _, j = javabot.rvi(d, j); cause, j = javabot.rvi(d, j)
            damage.append((eid, cause - 1 if cause else None))
        elif pid == 136:
            e, j = javabot.rvi(d, 0); eff, j = javabot.rvi(d, j); amp, j = javabot.rvi(d, j); dur, j = javabot.rvi(d, j)
            if e == self.id:
                effects.append((eff, amp, dur))
        elif pid == 135:
            e, j = javabot.rvi(d, 0); n, j = javabot.rvi(d, j)
            for _ in range(n):
                a_, j = javabot.rvi(d, j); base, j = f64(d, j); m, j = javabot.rvi(d, j); mods = []
                for _ in range(m):
                    ln, j = javabot.rvi(d, j); mid = d[j:j+ln].decode(); j += ln
                    amt, j = f64(d, j); op, j = javabot.rvi(d, j); mods.append((mid, round(amt, 6), op))
                attrs.setdefault(e, {})[a_] = (base, mods)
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

def flag_seen(eid, idx, bit):
    return any(i == idx and v & bit for i, v in history.get(eid, []))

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
run('time set noon')

# Daylight: the zombie catches fire (shared flag 1), the husk does not.
zb = summon('zombie', ZOMBIE, x + 6.5, y, z + 0.5)
hk = summon('husk', HUSK, x - 5.5, y, z + 0.5)
ok &= expect(zb != -1 and hk != -1, f'a zombie and a husk: {zb}, {hk}')
burned = wait(lambda: flag_seen(zb, 0, 1), 12)
ok &= expect(burned, f'the zombie burns in daylight: flags {data.get(zb, {}).get(0)}')
ok &= expect(not flag_seen(hk, 0, 1), f'the husk does not: flags {data.get(hk, {}).get(0)}')
run('kill @e[type=!player]')

# A baby zombie: baby flag (data 16) and the speed modifier.
baby = summon('zombie', ZOMBIE, x + 3.5, y, z + 6.5, '{IsBaby:1b}')
a.pump(0.5)
ok &= expect(data.get(baby, {}).get(16) == 1, f'a baby zombie has data 16 set: {data.get(baby)}')
speed = attrs.get(baby, {}).get(MOVE_SPEED, (0, []))[1]
ok &= expect(('minecraft:baby', 0.5, 1) in speed, f'and moves 50% faster: {speed}')
run('kill @e[type=!player]')

# Night: a zombie goes for a survival player, raises its arms (mob flag 4) and hits.
run('time set midnight')
run('gamemode survival')
a.pump(0.5)
hp0 = getattr(a, "health", None) or 20.0
chaser = summon('zombie', ZOMBIE, x + 6.5, y, z + 0.5)
hit = wait(lambda: (a.id, chaser) in damage, 20)
ok &= expect(hit, f'the zombie hits the player: damage {[d for d in damage if d[0] == a.id]}')
ok &= expect(flag_seen(chaser, 15, 4), f'raising its arms first (mob flags): {[v for i, v in history.get(chaser, []) if i == 15]}')
ok &= expect(getattr(a, "health", 99) < hp0, f"the player is hurt: {hp0} -> {getattr(a, 'health', None)}")
run('kill @e[type=!player]')

# A husk's hit gives hunger: 140 ticks per whole level of regional difficulty (1 here).
effects.clear()
husk = summon('husk', HUSK, x + 6.5, y, z + 0.5)
hit = wait(lambda: (a.id, husk) in damage, 20)
ok &= expect(hit, f'the husk hits the player: damage {[d for d in damage if d[0] == a.id]}')
a.pump(0.3)
ok &= expect((HUNGER, 0, 140) in effects, f'and gives hunger for 140 ticks: {effects}')
run('kill @e[type=!player]')
run('effect clear @s')
run('gamemode creative')

# Conversions: under water (a 3-deep water column) a zombie turns into a drowned; in powder
# snow it turns into a frostbite; a husk under water turns into a zombie.
run(f'fill {x + 8} {y - 3} {z} {x + 8} {y - 1} {z} water')
run(f'fill {x + 8} {y - 3} {z + 4} {x + 8} {y - 1} {z + 4} water')
run(f'fill {x - 8} {y - 2} {z} {x - 8} {y - 1} {z} powder_snow')
n0 = len(a.events)
drowning = summon('zombie', ZOMBIE, x + 8.5, y - 3, z + 0.5, '{DrownedConversionTime:20}')
freezing = summon('zombie', ZOMBIE, x - 7.5, y - 2, z + 0.5, '{FrostbiteConversionTime:20}')
dry = summon('husk', HUSK, x + 8.5, y - 3, z + 4.5, '{DrownedConversionTime:20}')
ok &= expect(-1 not in (drowning, freezing, dry), f'two zombies and a husk: {drowning}, {freezing}, {dry}')
a.pump(0.3)
ok &= expect(flag_seen(drowning, 18, 1), f'the drowning zombie shows it is converting (data 18): {data.get(drowning)}')
ok &= expect(flag_seen(freezing, 19, 1), f'the freezing zombie shows it too (data 19): {data.get(freezing)}')
wait(lambda: removed(drowning) and removed(freezing) and removed(dry), 6)
a.pump(0.5)
events = [e[1] for e in a.events[n0:] if e[0] == 'level_event']
ok &= expect(removed(drowning) and len(added(DROWNED, n0)) == 1, f'the zombie under water became a drowned: removed {removed(drowning)}, drowned {added(DROWNED, n0)}')
ok &= expect(1040 in events, f'with level event 1040: {events}')
ok &= expect(removed(freezing) and len(added(FROSTBITE, n0)) == 1, f'the zombie in powder snow became a frostbite: removed {removed(freezing)}, frostbite {added(FROSTBITE, n0)}')
ok &= expect(1056 in events, f'with level event 1056: {events}')
new_zombies = [e for e in added(ZOMBIE, n0) if e not in (drowning, freezing)]
ok &= expect(removed(dry) and len(new_zombies) == 1, f'the husk under water became a zombie: removed {removed(dry)}, zombies {new_zombies}')
ok &= expect(1041 in events, f'with level event 1041: {events}')
run('kill @e[type=!player]')

# Hard difficulty: a zombie with a sure reinforcement chance calls one when hit. Vanilla
# needs the spawn_mobs rule on for that (isSpawningMonsters); a reinforcement stands on whole
# block coordinates, which tells it apart from natural spawns (block centres).
run('difficulty hard')
run('gamerule spawn_mobs true')
helpers = []
for attempt in range(3):  # each hit finds a spot with ~98% chance
    n0 = len(a.events)
    caller = summon('zombie', ZOMBIE, x + 2.5, y, z + 2.5, '{attributes:[{id:"minecraft:spawn_reinforcements",base:1.0d}]}')
    a.pump(0.3)
    a.send(1, vi(caller)); a.pump(1.0)
    helpers = [e for e in added(ZOMBIE, n0) if e != caller and e in born and born[e][0] % 1 == 0 and born[e][2] % 1 == 0]
    if helpers:
        break
    run('kill @e[type=!player]')
run('gamerule spawn_mobs false')
offs = [[int(born[e][k] - (x + 2, y, z + 2)[k]) for k in range(3)] for e in helpers]
ok &= expect(len(helpers) == 1 and all(all(o == 0 or 7 <= abs(o) <= 40 for o in d) for d in offs), f'and a reinforcement spawns 7 to 40 blocks away: {helpers} at offsets {offs} (attempt {attempt + 1})')
run('kill @e[type=!player]')
run('difficulty normal')

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
