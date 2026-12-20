#!/usr/bin/env python3
# Scripted Java 26.4.1 test of endermen and endermites against a creative-mode Flint on a
# flat world: a survival player who stares at an enderman's eyes makes it stared at and
# creepy (data 18 and 17) and it comes after them; an arrow never hurts an enderman, which
# teleports instead (ENTITY_POSITION_SYNC, level event 2018, entity.enderman.teleport); a
# carried block shows in data 16 and drops on death as itself (grass, not dirt); a player
# in a carved pumpkin can stare safely; endermites appear as type 43.
#
#   python3 tools/enderman_bot.py ops > <server folder>/ops.json
#   python3 tools/enderman_bot.py <host> <port> <out-dir>
import hashlib, json, math, os, struct, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, st, vi

NAME = 'Starer'
if sys.argv[1] == 'ops':
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + NAME.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    print(json.dumps([{'uuid': str(uuid.UUID(bytes=bytes(h))), 'name': NAME, 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
    sys.exit(0)

HOST, PORT, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
javabot.setup(HOST, PORT, OUT, {'carved_pumpkin': 447})
ENDERMAN, ENDERMITE, ITEM = 42, 43, 74
GRASS_STATE, GRASS_ITEM = 9, 66
EYE = 2.55

history = {}     # entity id -> [(index, value)] in arrival order
damage = []      # (victim, cause entity or None)
pos = {}         # entity id -> [x, y, z]
syncs = []       # entity ids that got ENTITY_POSITION_SYNC (teleports)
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
        elif ty == 7:
            cnt, j = javabot.rvi(d, j); v = 0
            if cnt:
                v, j = javabot.rvi(d, j)
            history.setdefault(eid, []).append((idx, v))
            break  # components follow: not read here
        elif ty in (1, 14, 15) or ty >= 20:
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
        elif pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; _, j = javabot.rvi(d, j)
            pos[eid] = list(struct.unpack('>ddd', d[j:j+24]))
        elif pid == 36:
            eid, j = javabot.rvi(d, 0)
            pos[eid] = javabot.read_path(d, j)[0]; syncs.append(eid)
        elif pid in (55, 56):
            eid, j = javabot.rvi(d, 0)
            if eid in pos:
                for k, v in enumerate(javabot.read_delta(d, j)[0]):
                    pos[eid][k] += v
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

def stare(eid, secs, until=lambda: False):
    """Look at the enderman's eyes every tenth of a second."""
    for _ in range(int(secs / 0.1)):
        if until():
            return True
        p = pos.get(eid)
        if p:
            a.look_at(p[0], p[1] + EYE, p[2])
        a.pump(0.1)
    return until()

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

# A stare makes an enderman hunt the survival player.
run('effect give @s resistance 120 3 true')
run('effect give @s regeneration 120 3 true')
e = summon('enderman', ENDERMAN, x + 8.5, y, z + 0.5, '{NoAI:1b}')
stare(e, 0.6)
run('gamemode survival')
run('data merge entity @e[type=minecraft:enderman,limit=1] {NoAI:0b}')
start = math.dist(pos[e], a.pos) if e in pos else 99
angry = stare(e, 8, lambda: 1 in values(e, 18) and 1 in values(e, 17))
ok &= expect(angry, f'a stare: stared at (data 18) and creepy (data 17): {values(e, 18)} {values(e, 17)}')
# While stared at it stands still; looking away sets it loose.
yaw, _ = a.look_at(pos[e][0], pos[e][1] + EYE, pos[e][2]) if e in pos else (0, 0)
a.look(yaw + 180, 60)
came = wait(lambda: any(v == a.id and k == e for v, k in damage) or math.dist(pos.get(e, [99] * 3), a.pos) < start - 3, 10)
ok &= expect(came, f'it comes after the player: {start:.1f} -> {math.dist(pos.get(e, [99] * 3), a.pos):.1f}')
run('gamemode creative')
run('effect clear @s')
run('kill @e[type=!player]')

# An arrow never hurts an enderman: it teleports.
e = summon('enderman', ENDERMAN, x + 6.5, y, z + 0.5, '{NoAI:1b}')
s0, d0, v0, n0 = len(a.sounds), len(damage), len(syncs), len(a.events)
p0 = list(pos.get(e, [0, 0, 0]))
run('damage @e[type=minecraft:enderman,limit=1] 4 minecraft:arrow')
a.pump(0.5)
# A short hop comes as a relative move, a long one as a position sync.
moved = math.dist(pos.get(e, p0), p0)
ok &= expect(e in syncs[v0:] or moved > 1, f'it teleports: enderman {e} moved {moved:.1f}, syncs {syncs[v0:]}')
ok &= expect(not any(v == e for v, _ in damage[d0:]), 'and takes no damage')
ok &= expect(any(s[0] == 'minecraft:entity.enderman.teleport' for s in a.sounds[s0:]), 'with the teleport sound')
ok &= expect(any(ev[0] == 'level_event' and ev[1] == 2018 for ev in a.events[n0:]), 'and the teleport particles (level event 2018)')
run('kill @e[type=!player]')

# A carried block shows in data 16 and drops as itself.
n0 = len(a.events)
e = summon('enderman', ENDERMAN, x + 4.5, y, z + 0.5, '{NoAI:1b,carriedBlockState:{id:"minecraft:grass_block",properties:{snowy:"false"}}}')
ok &= expect(GRASS_STATE in values(e, 16), f'it carries grass (data 16 = {GRASS_STATE}): {values(e, 16)}')
run('kill @e[type=minecraft:enderman]')
wait(lambda: any(GRASS_ITEM in values(i, 8) for i in added(ITEM, n0)), 3)
drops = [values(i, 8) for i in added(ITEM, n0)]
ok &= expect(any(GRASS_ITEM in d for d in drops), f'and drops grass (item {GRASS_ITEM}), not dirt: {drops}')
run('kill @e[type=!player]')

# A carved pumpkin hides the player's stare.
run('item replace entity @s armor.head with minecraft:carved_pumpkin')
e = summon('enderman', ENDERMAN, x + 8.5, y, z + 0.5)
run('gamemode survival')
stare(e, 4)
ok &= expect(1 not in values(e, 18), f'no anger through a pumpkin: {values(e, 18)}')
run('gamemode creative')
run('item replace entity @s armor.head with minecraft:air')
run('kill @e[type=!player]')

# Endermites.
m = summon('endermite', ENDERMITE, x + 3.5, y, z + 0.5)
ok &= expect(m != -1, 'an endermite appears (type 43)')
run('kill @e[type=!player]')

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
