#!/usr/bin/env python3
# Scripted Java 26.4.1 test of display, interaction and marker entities against a creative
# server on a flat world (Flint, or vanilla for comparison): each display arrives as its own
# entity type with only the values that are not the client's defaults (a block display's
# translation, scale and block; a text display's text and background; an interaction's
# box and response), a /data merge keeps the entity and sends only what changed plus the
# interpolation start; hitting and using an interaction is noted on the entity (and a hit
# on one that responds is heard as a hit that does no damage), the eyes of an interaction
# are at its feet until it is resized; markers are never sent; /kill removes them.
#
# The server needs RCON (the bot sets up blocks and reads entity data through it):
#   python3 tools/display_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import json, math, os, re, socket, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
NAME = 'Displayer'
BLOCK_DISPLAY, INTERACTION, ITEM_DISPLAY, MARKER, TEXT_DISPLAY = 15, 72, 75, 87, 137
SET_ENTITY_DATA = 102
SB_INTERACT, SB_ATTACK = 26, 1
javabot.setup(HOST, PORT, OUT, {})
REG = os.environ.get('VANILLA_REGISTRIES', '/tmp/gen/out/reports/registries.json')
if os.path.exists(REG):
    javabot.SOUNDS.update({v['protocol_id']: k for k, v in json.load(open(REG))['minecraft:sound_event']['entries'].items()})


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


def skip_nbt(d, j, ty):
    """Skip one NBT payload of type `ty` starting at j; returns (value or None, next j)."""
    if ty == 1: return d[j], j + 1
    if ty == 2: return None, j + 2
    if ty == 3: return struct.unpack('>i', d[j:j+4])[0], j + 4
    if ty in (4, 6): return None, j + 8
    if ty == 5: return None, j + 4
    if ty == 7: n = struct.unpack('>i', d[j:j+4])[0]; return None, j + 4 + n
    if ty == 8: n = struct.unpack('>H', d[j:j+2])[0]; return d[j+2:j+2+n].decode(), j + 2 + n
    if ty == 9:
        et, n = d[j], struct.unpack('>i', d[j+1:j+5])[0]; j += 5
        for _ in range(n): _, j = skip_nbt(d, j, et)
        return None, j
    if ty == 10:
        out = {}
        while d[j] != 0:
            t = d[j]; n = struct.unpack('>H', d[j+1:j+3])[0]; k = d[j+3:j+3+n].decode(); j += 3 + n
            out[k], j = skip_nbt(d, j, t)
        return out, j + 1
    if ty == 11: n = struct.unpack('>i', d[j:j+4])[0]; return None, j + 4 + 4 * n
    if ty == 12: n = struct.unpack('>i', d[j:j+4])[0]; return None, j + 4 + 8 * n
    raise ValueError(f'nbt type {ty}')


def entries(d):
    """The entity data values of a SET_ENTITY_DATA body (after the entity id): {index: value}."""
    out, j = {}, 0
    while d[j] != 0xff:
        idx = d[j]; ser, j = javabot.rvi(d, j + 1)
        if ser in (0, 8): v = d[j]; j += 1
        elif ser in (1, 14, 20): v, j = javabot.rvi(d, j)
        elif ser == 3: v = struct.unpack('>f', d[j:j+4])[0]; j += 4
        elif ser == 39: v = struct.unpack('>fff', d[j:j+12]); j += 12
        elif ser == 40: v = struct.unpack('>ffff', d[j:j+16]); j += 16
        elif ser == 5: v, j = skip_nbt(d, j + 1, d[j])
        elif ser == 6:
            if d[j]: v, j = skip_nbt(d, j + 2, d[j + 1])
            else: v, j = None, j + 1
        else:
            out[idx] = ('serializer', ser); return out  # not needed here
        out[idx] = v
    return out


rcon = Rcon(RPORT, RPASS)
born = {}        # entity id -> (type, position)
synced = {}      # entity id -> list of {index: value}
orig = javabot.Client.on_packet


def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; ty, j = javabot.rvi(d, j)
            born[eid] = (ty, list(struct.unpack('>ddd', d[j:j+24])))
        elif pid == SET_ENTITY_DATA:
            eid, j = javabot.rvi(d, 0)
            synced.setdefault(eid, []).append(entries(d[j:]))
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


def summon(kind, px, pz, nbt='{}'):
    """Summon one at exactly px, y, pz; returns its entity id (-1 if none was sent)."""
    before = set(born)
    rcon.cmd(f'summon {kind} {px:.2f} {y} {pz:.2f} {nbt}'); a.pump(0.4)
    new = [e for e in born if e not in before and abs(born[e][1][0] - px) < 1e-6 and abs(born[e][1][2] - pz) < 1e-6]
    return new[0] if new else -1


def spawn_data(eid):
    return synced.get(eid, [{}])[0]


def near(p, q, eps=1e-6):
    return p is not None and len(p) == len(q) and all(abs(p[i] - q[i]) < eps for i in range(len(q)))


def gone(eid):
    return any(e[0] == 'remove' and eid in e[1] for e in a.events)


def lpvec3_zero():
    return b'\x00'


# ---- A block display.
bx, bz = x + 2.5, z + 0.5
b = summon('block_display', bx, bz, '{Tags:["b"],block_state:"minecraft:stone",transformation:{translation:[0.5f,1f,0f],left_rotation:[0f,0f,0f,1f],scale:[2f,2f,2f],right_rotation:[0f,0f,0f,1f]}}')
ok &= expect(b != -1 and born[b][0] == BLOCK_DISPLAY and near(born[b][1], [bx, y, bz]), f'a block display arrives as one, where it was put: {born.get(b)}')
sd = spawn_data(b)
ok &= expect(sorted(sd) == [11, 12, 23], f'with only its translation, scale and block (the rest are the client\'s defaults): {sorted(sd)}')
ok &= expect(near(sd.get(11), (0.5, 1.0, 0.0)) and near(sd.get(12), (2.0, 2.0, 2.0)) and sd.get(23) == 1, f'translation (0.5, 1, 0), scale 2, stone: {sd}')
n = len(synced.get(b, []))
rcon.cmd('data merge entity @e[tag=b,limit=1] {view_range:2f}'); a.pump(0.4)
upd = synced.get(b, [])[n:]
ok &= expect(not gone(b) and len(upd) == 1 and sorted(upd[0]) == [8, 17] and near([upd[0][17]], [2.0]), f'a /data merge keeps it and sends the change and the interpolation start: {upd}')

# ---- A text display.
tx, tz = x + 2.5, z + 3.5
t = summon('text_display', tx, tz, '{Tags:["t"],text:"Hello",background:255}')
sd = spawn_data(t)
ok &= expect(t != -1 and born[t][0] == TEXT_DISPLAY and sd.get(23) == 'Hello' and sd.get(25) == 255, f'a text display arrives with its text and background: {born.get(t)} {sd}')
ok &= expect(sorted(sd) == [23, 25], f'and nothing else: {sorted(sd)}')
n = len(synced.get(t, []))
rcon.cmd('data merge entity @e[tag=t,limit=1] {text:{text:"Bye",color:"red"}}'); a.pump(0.4)
upd = synced.get(t, [])[n:]
ok &= expect(len(upd) == 1 and sorted(upd[0]) == [8, 23] and isinstance(upd[0][23], dict) and upd[0][23].get('text') == 'Bye', f'a new text is sent as a change: {upd}')

# ---- Interactions.
ix, iz = x - 2.5, z + 0.5
i = summon('interaction', ix, iz, '{Tags:["i"],width:2f,height:3f,response:1b}')
sd = spawn_data(i)
ok &= expect(i != -1 and born[i][0] == INTERACTION and near([sd.get(8), sd.get(9)], [2.0, 3.0]) and sd.get(10) == 1, f'an interaction arrives with its box and response: {born.get(i)} {sd}')
q = summon('interaction', ix, iz + 3, '{Tags:["q"]}')
ok &= expect(q != -1 and spawn_data(q) == {}, f'a default one with no values at all: {spawn_data(q)}')
uuid = data(NAME, 'UUID')
mark = len(a.sounds)
a.send(SB_ATTACK, vi(q)); a.pump(0.4)
ok &= expect(data('@e[tag=q,limit=1]', 'attack.player') == uuid and data('@e[tag=q,limit=1]', 'Pos') is not None, f'a hit is noted on it, and it stays: {data("@e[tag=q,limit=1]", "attack")}')
ok &= expect(not any('attack' in s[0] for s in a.sounds[mark:]), f'a hit on one that does not respond is not heard: {a.sounds[mark:]}')
mark = len(a.sounds)
a.send(SB_ATTACK, vi(i)); a.pump(0.4)
ok &= expect(data('@e[tag=i,limit=1]', 'attack.player') == uuid, f'a hit on one that responds is noted too: {data("@e[tag=i,limit=1]", "attack")}')
ok &= expect(any(s[0].endswith('entity.player.attack.nodamage') for s in a.sounds[mark:]), f'and heard as a hit that does no damage: {a.sounds[mark:]}')
a.send(SB_INTERACT, vi(i) + vi(0) + lpvec3_zero() + b'\x00'); a.pump(0.4)
ok &= expect(data('@e[tag=i,limit=1]', 'interaction.player') == uuid, f'using it is noted: {data("@e[tag=i,limit=1]", "interaction")}')
out = rcon.cmd(f'execute as @e[tag=i] on target run tag @s add clicker')
ok &= expect('clicker' in (data(NAME, 'Tags') or ''), f'/execute on target finds the player: {out} {data(NAME, "Tags")}')
rcon.cmd('execute as @e[tag=q] at @s anchored eyes positioned ^ ^ ^ run summon marker ~ ~ ~ {Tags:["eye1"]}')
rcon.cmd('execute as @e[tag=i] at @s anchored eyes positioned ^ ^ ^ run summon marker ~ ~ ~ {Tags:["eye2"]}')
e1 = [float(v) for v in re.findall(r'-?\d+\.\d+', data('@e[tag=eye1,limit=1]', 'Pos') or '')]
e2 = [float(v) for v in re.findall(r'-?\d+\.\d+', data('@e[tag=eye2,limit=1]', 'Pos') or '')]
ok &= expect(near(e1, [ix, y, iz + 3]) and near(e2, [ix, y + 3 * 0.85, iz], 1e-5), f'eyes at the feet until resized, then at 0.85 of the height: {e1} {e2}')

# ---- Not sent, and gone.
before = set(born)
rcon.cmd(f'summon marker {x + 0.5} {y} {z - 2.5} {{Tags:["m"]}}'); a.pump(0.4)
d = summon('item_display', x - 2.5, z - 2.5, '{item:{id:"minecraft:apple"}}')
ok &= expect(not any(born[e][0] == MARKER for e in born if e not in before), 'a marker is never sent')
ok &= expect(d != -1 and born[d][0] == ITEM_DISPLAY, f'an item display is: {born.get(d)}')
ok &= expect(data('@e[tag=m,limit=1]', 'Pos') is not None, 'the marker is there for commands')
rcon.cmd('kill @e[type=block_display]'); rcon.cmd('kill @e[type=text_display]'); rcon.cmd('kill @e[type=interaction]'); a.pump(0.4)
ok &= expect(gone(b) and gone(t) and gone(i), '/kill removes them')
rcon.cmd('kill @e[type=!player]')
print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
