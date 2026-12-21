#!/usr/bin/env python3
# Scripted Java 26.4.1 test of a player going to another dimension aboard something, against
# a server on a flat world (Flint, or vanilla for comparison): a minecart and a steered boat
# take their player through an end portal and a nether portal (RESPAWN, then the vehicle
# again under a new id with SET_PASSENGERS), the boat can be steered on the far side, nobody
# is carried home from the End before they have seen the credits, and a horse goes too. Then
# teleport commands: /tp with ~ keeps what the client is doing (relative flags), /rotate
# turns, `facing` sends a look-at, and a teleport keeps the fall so far.
#
# Prints what the client was sent (lines starting with a dot, for comparing two servers) and
# PASS/FAIL lines. The server needs RCON:
#   python3 tools/travel_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import os, re, socket, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, rvi

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
NAME = 'Pilot'
KINDS = {88: 'minecart', 92: 'boat', 103: 'pig', 68: 'horse', 30: 'cow'}
SB_MOVE_VEHICLE = 34
javabot.setup(HOST, PORT, OUT, {})


class Rcon:
    def __init__(self, port, password):
        self.s = socket.create_connection((HOST, port)); self.id = 0
        self.cmd(password, kind=3)

    def cmd(self, text, kind=2):
        self.id += 1
        body = text.encode() + b'\0\0'
        self.s.sendall(struct.pack('<iii', len(body) + 8, self.id, kind) + body)
        n = struct.unpack('<i', self._read(4))[0]
        return self._read(n)[8:-2].decode(errors='replace')

    def _read(self, n):
        b = b''
        while len(b) < n:
            c = self.s.recv(n - len(b))
            if not c: raise EOFError
            b += c
        return b


rcon = Rcon(RPORT, RPASS)
log = []         # what this client was sent, readable
names = {}       # entity id -> its kind here
me = {'id': None, 'vehicle': None, 'dim': None}
orig = javabot.Client.on_packet


def r3(v):
    return '(' + ', '.join(f'{round(x, 3):g}' for x in v) + ')'


def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 85:
            _, j = rvi(d, 0); n, j = rvi(d, j); me['dim'] = d[j:j + n].decode()
            me['vehicle'] = None; names.clear()
            log.append(('respawn', me['dim']))
        elif pid == 1:
            eid, j = rvi(d, 0); j += 16; ty, j = rvi(d, j)
            if ty in KINDS:
                names[eid] = KINDS[ty]
                log.append(('add', KINDS[ty], r3(struct.unpack('>ddd', d[j:j + 24]))))
        elif pid == 79:
            n, j = rvi(d, 0)
            for _ in range(n):
                e, j = rvi(d, j)
                if e in names: log.append(('remove', names[e]))
        elif pid == 110:
            v, j = rvi(d, 0); n, j = rvi(d, j); ps = []
            for _ in range(n):
                p, j = rvi(d, j); ps.append('me' if p == me['id'] else names.get(p, '?'))
            if 'me' in ps: me['vehicle'] = v
            elif me['vehicle'] == v: me['vehicle'] = None
            log.append(('riders', names.get(v, '?'), ps))
        elif pid == 74:
            _, j = rvi(d, 0); f = struct.unpack('>dddddd', d[j:j + 48]); t = struct.unpack('>ffi', d[j + 48:j + 60])
            log.append(('position', r3(f[:3]), 'speed', r3(f[3:6]), 'turn', r3(t[:2]), 'relative', hex(t[2])))
        elif pid == 75:
            log.append(('rotation', r3(struct.unpack('>f', d[:4])), d[4], r3(struct.unpack('>f', d[5:9])), d[9]))
        elif pid == 73:
            at = struct.unpack('>ddd', d[1:25])
            log.append(('look at', 'eyes' if d[0] else 'feet', r3(at), 'entity' if d[25] else 'spot'))
        elif pid == 59:
            log.append(('vehicle to', r3(struct.unpack('>ddd', d[:24]))))
        elif pid == 48 and struct.unpack('>i', d[:4])[0] == 1032:
            log.append(('portal sound',))
    orig(self, pid, d)


javabot.Client.on_packet = on_packet
a = join(NAME)
me['id'] = a.id
ok = True


def check(cond, what):
    global ok
    ok &= expect(cond, what)


def run(*cmds):
    for c in cmds:
        out = rcon.cmd(c)
        if re.search(r'<--\[HERE\]|not loaded|No entity|Unable|Unknown', out): print('  !', c, '=>', out)


def take(secs=0.6):
    """What came since the last time, printed."""
    a.pump(secs)
    out = list(log); log.clear()
    for e in out:
        print('.', *e)
    return out


def data(sel, path):
    out = rcon.cmd(f'data get entity {sel} {path}')
    return out.split('entity data: ', 1)[1] if 'entity data: ' in out else None


def nums(text):
    return [float(v) for v in re.findall(r'-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?', text or '')]


def near(p, q, eps=0.01):
    return p is not None and len(p) >= len(q) and all(abs(p[i] - q[i]) < eps for i in range(len(q)))


def dim():
    return data(NAME, 'Dimension')


def home():
    run(f'ride {NAME} dismount', 'execute in overworld run kill @e[tag=t]', f'execute in overworld run tp {NAME} 8100.5 -60 36.5 0 0')
    a.pump(1.0)
    run('kill @e[tag=t]')
    a.pump(0.4); log.clear()


def steer(pos, yaw=0.0):
    a.send(SB_MOVE_VEHICLE, struct.pack('>dddffB', pos[0], pos[1], pos[2], yaw, 0.0, 1))
    a.send(13)


print('# getting ready')
run(f'gamemode survival {NAME}', f'effect give {NAME} resistance infinite 5 true', 'gamerule fall_damage false', 'weather clear', f'spawnpoint {NAME} 8100 -60 30',
    'execute in overworld run forceload add 8080 16 8127 63', 'execute in the_nether run forceload add 992 -16 1039 31')
home()
run('fill 8090 -60 30 8115 -54 50 air', 'fill 8090 -61 30 8115 -61 50 grass_block')
a.pump(3)
log.clear()

print('# in a minecart through an end portal')
run('execute in overworld run summon minecart 8100.5 -60 40.5 {Tags:["t"]}', f'ride {NAME} mount @e[tag=t,limit=1]')
take()
run('execute in overworld run setblock 8100 -60 40 end_portal')
got = take(2.0)
check(dim() == '"minecraft:the_end"', 'in a minecart: the player is in the End')
check(('riders', 'minecart', ['me']) in got[[e[0] for e in got].index('respawn'):] if ('respawn', 'minecraft:the_end') in got else False, 'and still in the minecart')
check(near(nums(data('@e[tag=t,limit=1]', 'Pos')), [100.5, 49, 0.5], 0.3), 'which stands on the platform')
print('# home again: not before the credits were seen')
run('execute in the_end run setblock 100 49 0 end_portal')
got = take(1.5)
check(dim() == '"minecraft:the_end"' and not any(e[0] == 'respawn' for e in got), 'an end portal does not take a vehicle whose player never saw the credits')
run('execute in the_end run setblock 100 49 0 air', 'execute in overworld run setblock 8100 -60 40 air')
home()

print('# steering a boat through an end portal')
run('execute in overworld run summon oak_boat 8100.5 -60 38.5 {Tags:["t"]}', f'ride {NAME} mount @e[tag=t,limit=1]', 'execute in overworld run setblock 8100 -60 40 end_portal')
take()
for i in range(1, 9):
    steer((8100.5, -60.0, 38.5 + i * 0.2)); a.pump(0.05)
    if me['dim'] == 'minecraft:the_end': break
got = take(1.5)
check(dim() == '"minecraft:the_end"' and me['vehicle'] is not None, 'steering a boat into an end portal: the player is in the End, in the boat')
p = nums(data('@e[tag=t,limit=1]', 'Pos'))
for i in range(1, 6):
    steer((p[0] + i * 0.2, p[1], p[2])); a.pump(0.05)
take(0.3)
q = nums(data('@e[tag=t,limit=1]', 'Pos'))
check(near(q, [p[0] + 1.0, p[1], p[2]]), f'and steers it on over there ({p} to {q})')
run('execute in overworld run setblock 8100 -60 40 air')
home()

print('# a boat through a nether portal')
run('execute in overworld run fill 8099 -61 42 8102 -57 42 obsidian', 'execute in overworld run fill 8100 -60 42 8101 -58 42 nether_portal[axis=x]',
    'execute in overworld run summon oak_boat 8101.0 -60 40.5 {Tags:["t"]}', f'ride {NAME} mount @e[tag=t,limit=1]')
take()
for i in range(1, 9):
    steer((8101.0, -60.0, 40.5 + i * 0.2)); a.pump(0.05)
    if me['dim'] == 'minecraft:the_nether': break
got = take(1.5)
check(dim() == '"minecraft:the_nether"' and me['vehicle'] is not None, 'a boat goes through a nether portal at once, with its player')
check(('portal sound',) in got, 'who hears the portal')
home()

print('# on horseback')
run('execute in overworld run fill 8100 -60 42 8101 -58 42 air', 'execute in overworld run summon horse 8101.0 -60 42.5 {Tags:["t"],Tame:1b,NoAI:1b,equipment:{saddle:{id:"minecraft:saddle"}}}',
    f'ride {NAME} mount @e[tag=t,limit=1]')
take()
run('execute in overworld run fill 8100 -60 42 8101 -58 42 nether_portal[axis=x]')
got = take(1.5)
check(dim() == '"minecraft:the_nether"' and me['vehicle'] is not None, 'a horse takes its player through')
home()

print('# teleport commands')
run('execute in overworld run summon pig 8104.5 -60 36.5 {Tags:["t"],NoAI:1b}')
take()
for c in (f'tp {NAME} ~1 ~ ~', f'tp {NAME} ~ ~ 37.5', f'tp {NAME} 8100.5 -60 36.5', f'tp {NAME} ~ ~ ~ ~20 ~5', f'tp {NAME} ~ ~ ~ 90 ~', f'tp {NAME} 8100.5 -60 36.5 -45 10', f'tp {NAME} 8100.5 -60 36.5 450 200',
          f'tp {NAME} 8100.5 -60 36.5 facing 8110 -60 36.5', f'tp {NAME} 8100.5 -60 36.5 facing entity @e[tag=t,limit=1] eyes', f'execute anchored eyes run tp {NAME} 8100.5 -60 36.5 facing entity @e[tag=t,limit=1]',
          f'rotate {NAME} 45 10', f'rotate {NAME} ~10 ~-5', f'rotate {NAME} ~ 20', f'rotate {NAME} facing 8100.5 -50 46.5', f'rotate {NAME} facing entity @e[tag=t,limit=1] feet', f'tp {NAME} @e[tag=t,limit=1]'):
    print('>', c)
    run(f'execute as {NAME} at @s run ' + c)
    take(0.25)
    print('. now', data(NAME, 'Pos'), data(NAME, 'Rotation'))

print('# falling')
run('execute in overworld run tp Pilot 8100.5 -40 36.5')
a.pump(0.4)
y = -40.0
for i in range(1, 9):
    y -= 0.1 * i
    a.move(8100.5, y, 36.5, False); a.pump(0.05)
fell = nums(data(NAME, 'fall_distance'))
run(f'execute as {NAME} at @s run tp @s ~1 ~ ~')
kept = nums(data(NAME, 'fall_distance'))
run(f'execute as {NAME} in the_nether run tp @s 1030 90 5')
over = nums(data(NAME, 'fall_distance'))
print('. fall', fell, kept, over)
check(near(fell, [3.6], 0.01) and near(kept, [3.6], 0.01), 'a teleport keeps the fall so far')
home()
run('execute in overworld run fill 8099 -61 42 8102 -57 42 air', 'execute in overworld run fill 8099 -61 42 8102 -61 42 grass_block')
print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
