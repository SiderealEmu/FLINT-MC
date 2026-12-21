#!/usr/bin/env python3
# Scripted Java 26.4.1 test of mannequins against a creative server on a flat world (Flint,
# or vanilla for comparison): a mannequin arrives as its own entity type with only the
# values that are not the client's defaults (every skin layer shown, set when it is made);
# the profile, main hand, hidden layers, pose, immovable switch and description each come
# as entity data in the client's own formats (the profile as the client resolves it: a bare
# name, or a whole profile with id and properties, plus the skin patch); a hidden
# description is sent as none; /data merge sends what changed; equipment is shown; a hit
# hurts it and enough damage kills it.
#
# The server needs RCON (the bot sets things up and reads entity data through it):
#   python3 tools/mannequin_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import os, socket, struct, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
NAME = 'Tailor'
MANNEQUIN = 86
SET_ENTITY_DATA, SET_EQUIPMENT, ENTITY_EVENT, DAMAGE_EVENT = 102, 105, 35, 26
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


def nbt(d, j, ty):
    """One NBT payload of type `ty` at j: (value, next j). Compounds become dicts."""
    if ty == 1: return d[j], j + 1
    if ty == 2: return struct.unpack('>h', d[j:j+2])[0], j + 2
    if ty == 3: return struct.unpack('>i', d[j:j+4])[0], j + 4
    if ty == 4: return struct.unpack('>q', d[j:j+8])[0], j + 8
    if ty == 5: return struct.unpack('>f', d[j:j+4])[0], j + 4
    if ty == 6: return struct.unpack('>d', d[j:j+8])[0], j + 8
    if ty == 7: n = struct.unpack('>i', d[j:j+4])[0]; return None, j + 4 + n
    if ty == 8: n = struct.unpack('>H', d[j:j+2])[0]; return d[j+2:j+2+n].decode(), j + 2 + n
    if ty == 9:
        et, n = d[j], struct.unpack('>i', d[j+1:j+5])[0]; j += 5; out = []
        for _ in range(n):
            v, j = nbt(d, j, et); out.append(v)
        return out, j
    if ty == 10:
        out = {}
        while d[j] != 0:
            t = d[j]; n = struct.unpack('>H', d[j+1:j+3])[0]; k = d[j+3:j+3+n].decode(); j += 3 + n
            out[k], j = nbt(d, j, t)
        return out, j + 1
    if ty == 11: n = struct.unpack('>i', d[j:j+4])[0]; return None, j + 4 + 4 * n
    if ty == 12: n = struct.unpack('>i', d[j:j+4])[0]; return None, j + 4 + 8 * n
    raise ValueError(f'nbt type {ty}')


def rstr(d, j):
    n, j = javabot.rvi(d, j)
    return d[j:j+n].decode(), j + n


def ropt(d, j, f):
    if d[j] == 0: return None, j + 1
    return f(d, j + 1)


def ruuid(d, j):
    return str(uuid.UUID(bytes=d[j:j+16])), j + 16


def rprops(d, j):
    n, j = javabot.rvi(d, j); out = []
    for _ in range(n):
        name, j = rstr(d, j); value, j = rstr(d, j); sig, j = ropt(d, j, rstr)
        out.append((name, value, sig))
    return out, j


def profile(d, j):
    """ResolvableProfile.STREAM_CODEC: ('full', id, name, props) or ('partial', name, id,
    props), then the patch (texture, cape, elytra, slim)."""
    if d[j]:
        pid, j = ruuid(d, j + 1); name, j = rstr(d, j); props, j = rprops(d, j)
        who = ('full', pid, name, props)
    else:
        name, j = ropt(d, j + 1, rstr); pid, j = ropt(d, j, ruuid); props, j = rprops(d, j)
        who = ('partial', name, pid, props)
    patch = []
    for _ in range(3):
        v, j = ropt(d, j, rstr); patch.append(v)
    slim, j = ropt(d, j, lambda d, j: (bool(d[j]), j + 1)); patch.append(slim)
    return (who, tuple(patch)), j


def entries(d):
    """The entity data values of a SET_ENTITY_DATA body (after the entity id): {index: value}."""
    out, j = {}, 0
    while d[j] != 0xff:
        idx = d[j]; ser, j = javabot.rvi(d, j + 1)
        if ser in (0, 8): v = d[j]; j += 1
        elif ser in (1, 20, 42): v, j = javabot.rvi(d, j)
        elif ser == 3: v = struct.unpack('>f', d[j:j+4])[0]; j += 4
        elif ser == 5: v, j = nbt(d, j + 1, d[j])
        elif ser == 6:
            if d[j]: v, j = nbt(d, j + 2, d[j + 1])
            else: v, j = None, j + 1
        elif ser == 41: v, j = profile(d, j)
        else:
            out[idx] = ('serializer', ser); return out  # not needed here
        out[idx] = v
    return out


rcon = Rcon(RPORT, RPASS)
born = {}        # entity id -> (type, position)
synced = {}      # entity id -> list of {index: value}
equipped = {}    # entity id -> list of raw SET_EQUIPMENT bodies
events = []      # (entity id, event byte)
hurt = []        # entity ids in DAMAGE_EVENT
orig = javabot.Client.on_packet


def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; ty, j = javabot.rvi(d, j)
            born[eid] = (ty, list(struct.unpack('>ddd', d[j:j+24])))
        elif pid == SET_ENTITY_DATA:
            eid, j = javabot.rvi(d, 0)
            synced.setdefault(eid, []).append(entries(d[j:]))
        elif pid == SET_EQUIPMENT:
            eid, j = javabot.rvi(d, 0)
            equipped.setdefault(eid, []).append(d[j:])
        elif pid == ENTITY_EVENT:
            events.append((struct.unpack('>i', d[:4])[0], d[4]))
        elif pid == DAMAGE_EVENT:
            eid, _ = javabot.rvi(d, 0); hurt.append(eid)
    orig(self, pid, d)


javabot.Client.on_packet = on_packet
a = join(NAME)
rcon.cmd(f'op {NAME}')
rcon.cmd(f'gamemode creative {NAME}')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
rcon.cmd(f'fill {x - 6} {y} {z - 6} {x + 6} {y + 5} {z + 6} air')
rcon.cmd(f'fill {x - 6} {y - 1} {z - 6} {x + 6} {y - 1} {z + 6} stone')
rcon.cmd('gamerule spawn_mobs false')
rcon.cmd('kill @e[type=!player]')
a.move(x + 0.5, y, z + 0.5); a.pump(0.5)
ok = True


def data(sel, path):
    out = rcon.cmd(f'data get entity {sel} {path}')
    return out.split('entity data: ', 1)[1] if 'entity data: ' in out else None


def summon(px, pz, tags='{}'):
    """Summon a mannequin at exactly px, y, pz; returns its entity id (-1 if none was sent)."""
    before = set(born)
    rcon.cmd(f'summon mannequin {px:.2f} {y} {pz:.2f} {tags}'); a.pump(0.4)
    new = [e for e in born if e not in before and abs(born[e][1][0] - px) < 1e-6 and abs(born[e][1][2] - pz) < 1e-6]
    return new[0] if new else -1


def spawn_data(eid):
    return synced.get(eid, [{}])[0]


def gone(eid):
    return any(e[0] == 'remove' and eid in e[1] for e in a.events)


NO_PATCH = (None, None, None, None)

# ---- A plain one.
m = summon(x + 2.5, z + 0.5, '{Tags:["m"]}')
sd = spawn_data(m)
ok &= expect(m != -1 and born[m][0] == MANNEQUIN, f'a mannequin arrives as one: {born.get(m)}')
ok &= expect(sd == {9: 20.0, 16: 127}, f'with its health and every skin layer shown, nothing else (hand, profile, description are the defaults): {sd}')

# ---- One with everything set.
f = summon(x - 2.5, z + 0.5, '{Tags:["f"],profile:"Notch",main_hand:"left",hidden_layers:["hat","cape"],pose:"crouching",immovable:1b,description:"Hello"}')
sd = spawn_data(f)
ok &= expect(sd.get(17) == (('partial', 'Notch', None, []), NO_PATCH), f'a name-only profile is sent for the client to look up: {sd.get(17)}')
ok &= expect(sd.get(15) == 0 and sd.get(16) == 127 & ~1 & ~64, f'the left hand and the layers without hat and cape: {sd.get(15)} {sd.get(16)}')
ok &= expect(sd.get(6) == 5 and sd.get(18) == 1 and sd.get(19) == 'Hello', f'crouching, immovable, its description: {sd.get(6)} {sd.get(18)} {sd.get(19)}')
ok &= expect(sorted(sd) == [6, 9, 15, 16, 17, 18, 19], f'and nothing else but its health: {sorted(sd)}')

# ---- A whole profile and a skin patch.
p = summon(x + 2.5, z + 3.5, '{Tags:["p"],profile:{name:"Steve",id:[I;1,2,3,4],properties:[{name:"textures",value:"e30=",signature:"c2ln"}]}}')
want = (('full', str(uuid.UUID(int=(1 << 96) | (2 << 64) | (3 << 32) | 4)), 'Steve', [('textures', 'e30=', 'c2ln')]), NO_PATCH)
ok &= expect(spawn_data(p).get(17) == want, f'a profile with id and name is sent whole, with its properties: {spawn_data(p).get(17)}')
q = summon(x + 2.5, z - 2.5, '{Tags:["q"],profile:{id:[I;5,6,7,8],texture:"entity/player/wide/alex",model:"slim"}}')
want = (('partial', None, str(uuid.UUID(int=(5 << 96) | (6 << 64) | (7 << 32) | 8)), []), ('minecraft:entity/player/wide/alex', None, None, True))
ok &= expect(spawn_data(q).get(17) == want, f'an id-only profile with a texture and the slim model: {spawn_data(q).get(17)}')
r = summon(x - 2.5, z - 2.5, '{Tags:["r"],profile:"not a name",hide_description:1b}')
sd = spawn_data(r)
ok &= expect(17 not in sd and 19 in sd and sd[19] is None and sorted(sd) == [9, 16, 19], f'a bad name leaves the profile alone, and a hidden description is sent as none: {sd}')

# ---- Changes.
n = len(synced.get(m, []))
rcon.cmd('data merge entity @e[tag=m,limit=1] {pose:"sleeping",description:{text:"Bye",color:"red"}}'); a.pump(0.4)
upd = synced.get(m, [])[n:]
ok &= expect(len(upd) == 1 and upd[0].get(6) == 2 and isinstance(upd[0].get(19), dict) and upd[0][19].get('text') == 'Bye', f'/data merge sends the new pose and description: {upd}')
ok &= expect(sorted(upd[0]) == [6, 19] if upd else False, f'and only those: {upd}')
n = len(equipped.get(m, []))
rcon.cmd('item replace entity @e[tag=m,limit=1] armor.head with diamond_helmet'); a.pump(0.4)
ok &= expect(len(equipped.get(m, [])) > n, f'what it wears is shown: {equipped.get(m)}')

# ---- Hurt and killed.
rcon.cmd('damage @e[tag=m,limit=1] 4'); a.pump(0.4)
ok &= expect(m in hurt and data('@e[tag=m,limit=1]', 'Health') == '16.0f', f'a hit hurts it: {data("@e[tag=m,limit=1]", "Health")}')
rcon.cmd('damage @e[tag=m,limit=1] 40'); a.pump(1.6)
ok &= expect((m, 3) in events, f'enough damage kills it (the death event): {[e for e in events if e[0] == m]}')
ok &= expect(gone(m) and data('@e[tag=m,limit=1]', 'Health') is None, f'and it is gone once it has fallen over: {gone(m)}')

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
