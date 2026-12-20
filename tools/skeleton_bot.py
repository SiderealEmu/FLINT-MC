#!/usr/bin/env python3
# Scripted Java 26.4.1 test of skeletons against a creative-mode Flint on a flat world: a
# summoned skeleton holds a bow (SET_EQUIPMENT); at night it goes for a survival player,
# is aggressive (mob flags), draws its bow (living entity flags), looses arrows that hurt
# the player; a stray's arrow gives slowness; a skeleton in powder snow turns into a stray
# (level event 1048); a wither skeleton holds a stone sword and its hit withers.
#
#   python3 tools/skeleton_bot.py ops > <server folder>/ops.json
#   python3 tools/skeleton_bot.py <host> <port> <out-dir>
import hashlib, json, os, struct, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, st

NAME = 'Archer'
if sys.argv[1] == 'ops':
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + NAME.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    print(json.dumps([{'uuid': str(uuid.UUID(bytes=bytes(h))), 'name': NAME, 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
javabot.setup(HOST, PORT, OUT, {})
ARROW, SKELETON, STRAY, WITHER_SKELETON = 6, 120, 133, 152
BOW, STONE_SWORD = 1031, 1058
SLOWNESS, WITHER = 1, 19

history = {}     # entity id -> [(index, value)] in arrival order (byte data values)
held = {}        # entity id -> main hand item id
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
        if pid == 102:
            parse_data(d)
        elif pid == 105:
            eid, j = javabot.rvi(d, 0)
            while j < len(d):
                slot = d[j]; j += 1
                cnt, j = javabot.rvi(d, j)
                if cnt:
                    item, j = javabot.rvi(d, j)
                    if slot & 0x7f == 0:
                        held[eid] = item
                if not slot & 0x80:
                    break
                if cnt:
                    break  # components follow: only the first slot is read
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
run('time set midnight')

# A summoned skeleton spawns with a bow.
sk = summon('skeleton', SKELETON, x + 8.5, y, z + 0.5)
a.pump(0.5)
ok &= expect(held.get(sk) == BOW, f'the skeleton holds a bow: {held.get(sk)}')

# It goes for a survival player: aggressive, draws its bow, shoots, and an arrow hurts.
run('gamemode survival')
n0 = len(a.events)
hit = wait(lambda: any(v == a.id and c == sk for v, c in damage), 25)
ok &= expect(flag_seen(sk, 15, 4), f'it is aggressive (mob flags): {[v for i, v in history.get(sk, []) if i == 15]}')
ok &= expect(flag_seen(sk, 8, 1), f'it draws its bow (living entity flags): {[v for i, v in history.get(sk, []) if i == 8]}')
ok &= expect(len(added(ARROW, n0)) >= 1, f'and looses arrows: {added(ARROW, n0)}')
ok &= expect(hit, f'an arrow hurts the player: damage {[d for d in damage if d[0] == a.id]}')
run('gamemode creative')
run('kill @e[type=!player]')
run('effect clear @s')

# A stray's arrow slows.
effects.clear()
run('gamemode survival')
stray = summon('stray', STRAY, x + 8.5, y, z + 0.5)
slowed = wait(lambda: any(e[0] == SLOWNESS for e in effects), 25)
ok &= expect(slowed and (SLOWNESS, 0, 600) in effects, f"a stray's arrow gives slowness for 600 ticks: {effects}")
run('gamemode creative')
run('kill @e[type=!player]')
run('effect clear @s')

# A skeleton shaking in powder snow becomes a stray.
run(f'fill {x - 8} {y - 2} {z} {x - 8} {y - 1} {z} powder_snow')
n0 = len(a.events)
freezing = summon('skeleton', SKELETON, x - 7.5, y - 2, z + 0.5, '{StrayConversionTime:20}')
a.pump(0.3)
ok &= expect(flag_seen(freezing, 16, 1), f'the freezing skeleton shows it is converting (data 16): {history.get(freezing)}')
wait(lambda: removed(freezing), 6)
a.pump(0.5)
events = [e[1] for e in a.events[n0:] if e[0] == 'level_event']
ok &= expect(removed(freezing) and len(added(STRAY, n0)) == 1, f'and became a stray: removed {removed(freezing)}, strays {added(STRAY, n0)}')
ok &= expect(1048 in events, f'with level event 1048: {events}')
run('kill @e[type=!player]')

# A wither skeleton: a stone sword whose hit withers.
effects.clear()
ws = summon('wither_skeleton', WITHER_SKELETON, x + 5.5, y, z + 0.5)
a.pump(0.5)
ok &= expect(held.get(ws) == STONE_SWORD, f'the wither skeleton holds a stone sword: {held.get(ws)}')
run('gamemode survival')
withered = wait(lambda: any(e[0] == WITHER for e in effects), 25)
ok &= expect(withered and (WITHER, 0, 200) in effects, f'its hit withers for 200 ticks: {effects}')
run('gamemode creative')
run('kill @e[type=!player]')
run('effect clear @s')

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
