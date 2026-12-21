#!/usr/bin/env python3
# Scripted Java 26.4.1 test of item frames, glow item frames and paintings against a
# creative-mode server on a flat world (Flint, or vanilla for comparison): a frame item
# hangs a frame on the face it is used on (walls, floors and ceilings), not where one
# already hangs; a held item goes into an empty frame, a full frame turns its item an
# eighth at a time; a comparator behind the frame's block reads the turn; a creative hit
# empties the frame and the next removes it, with nothing dropped; survival hits knock
# the item out and then the frame off, as items; an arrow knocks the item out; a painting
# item hangs the biggest picture that fits, only on walls; a frame whose wall goes drops
# off.
#
# The server needs RCON (the bot sets up blocks and reads entity data through it):
#   python3 tools/decor_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import json, os, re, socket, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
NAME = 'Framer'
ITEM = {'item_frame': 1400, 'glow_item_frame': 1401, 'painting': 1122, 'diamond': 1035, 'stick': 1083, 'map': 1407, 'filled_map': 1262}
ITEM_FRAME, GLOW_FRAME, PAINTING, ITEM_ENTITY = 76, 62, 96, 74
SET_ENTITY_DATA, MAP_ITEM_DATA = 102, 53
MARK_PLAYER, MARK_FRAME = 0, 1
SB_INTERACT, SB_ATTACK = 26, 1
DOWN, UP, NORTH, SOUTH, WEST, EAST = range(6)
BIG = {'pointer', 'pigscene', 'burning_skull', 'unpacked', 'orb'}
SMALL = {'kebab', 'aztec', 'alban', 'aztec2', 'bomb', 'plant', 'wasteland', 'meditative'}
javabot.setup(HOST, PORT, OUT, ITEM)
# Vanilla names its sounds by registry id: the names come from its registries report.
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


rcon = Rcon(RPORT, RPASS)
born = {}        # entity id -> (position it appeared at, the spawn packet's data)
synced = {}      # entity id -> the entity data packets it got
maps = []        # (map id, the markers of a map_item_data packet that carried markers)
orig = javabot.Client.on_packet


def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; ty, j = javabot.rvi(d, j)
            pos = list(struct.unpack('>ddd', d[j:j+24])); j += 24
            # Velocity: one zero byte for something that does not move.
            val = javabot.rvi(d, j + 4)[0] if d[j] == 0 else None
            born[eid] = (pos, val)
        elif pid == SET_ENTITY_DATA:
            eid, j = javabot.rvi(d, 0)
            synced.setdefault(eid, []).append(d[j:])
        elif pid == MAP_ITEM_DATA:
            mid, j = javabot.rvi(d, 0); j += 2
            if d[j]:
                j += 1; n, j = javabot.rvi(d, j); marks = []
                for _ in range(n):
                    t, j = javabot.rvi(d, j); marks.append(t); j += 3
                    if d[j]: break   # a named marker: none in this test
                    j += 1
                maps.append((mid, marks))
    orig(self, pid, d)


javabot.Client.on_packet = on_packet
a = join(NAME)
a.send(54, struct.pack('>h', 0))   # the first hotbar slot in hand, whatever an earlier run left
rcon.cmd(f'clear {NAME}')
rcon.cmd(f'op {NAME}')
rcon.cmd(f'gamemode creative {NAME}')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
rcon.cmd(f'fill {x - 8} {y} {z - 10} {x + 8} {y + 7} {z + 10} air')
rcon.cmd(f'fill {x - 8} {y - 1} {z - 10} {x + 8} {y - 1} {z + 10} grass_block')
rcon.cmd('gamerule spawn_mobs false')
rcon.cmd('kill @e[type=!player]')
a.pump(0.3)
rcon.cmd('kill @e[type=item]')
# A wall east of the player, 13 wide and 6 high, with a comparator behind one block.
rcon.cmd(f'fill {x + 3} {y} {z - 6} {x + 3} {y + 5} {z + 6} stone')
rcon.cmd(f'setblock {x + 4} {y} {z} stone')
rcon.cmd(f'setblock {x + 4} {y + 1} {z} comparator[facing=west]')
a.pump(0.5)
ok = True


def data(sel, path):
    out = rcon.cmd(f'data get entity {sel} {path}')
    return out.split('entity data: ', 1)[1] if 'entity data: ' in out else None


def nums(text):
    return [float(v) for v in re.findall(r'-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?', text or '')]


def of_type(ty, since=0):
    return [e[1] for e in a.events[since:] if e[0] == 'add_entity' and e[2] == ty]


def gone(eid):
    return any(e[0] == 'remove' and eid in e[1] for e in a.events)


def stand(px, pz):
    a.move(px, y, pz); a.pump(0.15)


def interact(eid):
    a.send(SB_INTERACT, vi(eid) + vi(0) + b'\x00' + b'\x00'); a.pump(0.4)


def attack(eid):
    a.send(SB_ATTACK, vi(eid)); a.pump(0.5)


def near(p, q, eps=1e-6):
    return p is not None and len(p) >= 3 and all(abs(p[i] - q[i]) < eps for i in range(3))


def hang(item, ty, bx, by, bz, face):
    """Use a frame or painting item on a face of a block; returns the entities that appeared."""
    a.creative(36, item, 1); a.pump(0.2)
    mark = len(a.events)
    a.use_on(bx, by, bz, face); a.pump(0.5)
    return of_type(ty, mark)


def at(kind, px, py, pz):
    return f'@e[type={kind},x={px},y={py},z={pz},distance=..1.2,limit=1,sort=nearest]'


def heard(name, since):
    return any(s[0].replace('minecraft:', '') == name for s in a.sounds[since:])


def block_is(bx, by, bz, what):
    return 'passed' in rcon.cmd(f'execute if block {bx} {by} {bz} {what}')


def items(name):
    return 'Count: ' in rcon.cmd(f'execute if entity @e[type=item,nbt={{Item:{{id:"minecraft:{name}"}}}}]') or \
        'passed' in rcon.cmd(f'execute if entity @e[type=item,nbt={{Item:{{id:"minecraft:{name}"}}}}]')


# ---- Hanging a frame on a wall.
stand(x + 0.5, z + 0.5)
n = len(a.sounds)
frames = hang('item_frame', ITEM_FRAME, x + 3, y + 1, z, WEST)
f = frames[0] if frames else -1
ok &= expect(len(frames) == 1 and near(born[f][0], [x + 2, y + 1, z]) and born[f][1] == WEST, f'a frame item hangs a frame on the wall, sent at its block and facing out: {[born.get(e) for e in frames]}')
sel = at('item_frame', x + 2.5, y + 1.5, z + 0.5)
pos = nums(data(sel, 'Pos'))
ok &= expect(near(pos, [x + 2.96875, y + 1.5, z + 0.5]) and data(sel, 'Facing') == '4b', f'it sits flat against the wall: {pos} facing {data(sel, "Facing")}')
ok &= expect(heard('entity.item_frame.place', n), 'placing it is heard')
again = hang('item_frame', ITEM_FRAME, x + 3, y + 1, z, WEST)
ok &= expect(again == [], f'no second frame where one hangs: {again}')

# ---- Putting an item in, turning it, a comparator reading it.
a.creative(36, 'diamond', 2); a.pump(0.2)
n = len(a.sounds)
interact(f)
item = data(sel, 'Item.id')
ok &= expect(item is not None and 'minecraft:diamond' in item and data(sel, 'Item.count') == '1', f'the held item goes into the empty frame: {item}')
ok &= expect(heard('entity.item_frame.add_item', n), 'putting it in is heard')
shown = any(b'\x09\x07\x01' + vi(ITEM['diamond']) in p for p in synced.get(f, []))
ok &= expect(shown, 'the frame shows the item to the client')
ok &= expect(block_is(x + 4, y + 1, z, 'comparator[powered=true]'), 'a comparator behind the block reads the frame')
n = len(a.sounds)
interact(f)
ok &= expect(data(sel, 'ItemRotation') == '1b' and heard('entity.item_frame.rotate_item', n), f'clicking a full frame turns the item: {data(sel, "ItemRotation")}')
ok &= expect(any(b'\x0a\x01\x01' in p for p in synced.get(f, [])), 'the turn is shown to the client')
a.pump(0.3)
out = rcon.cmd(f'data get block {x + 4} {y + 1} {z} OutputSignal')
ok &= expect(out.endswith(' 2'), f'the comparator gives one more than the turn: {out}')
for _ in range(7):
    interact(f)
ok &= expect(data(sel, 'ItemRotation') == '0b', f'eight turns bring it round: {data(sel, "ItemRotation")}')

# ---- Creative hits: the item goes, then the frame, with nothing dropped.
n = len(a.sounds)
attack(f)
ok &= expect(data(sel, 'Item.id') is None and data(sel, 'Facing') == '4b' and not gone(f), 'a creative hit empties the frame')
ok &= expect(heard('entity.item_frame.remove_item', n), 'the item coming out is heard')
ok &= expect(block_is(x + 4, y + 1, z, 'comparator[powered=false]'), 'the comparator sees the empty frame')
n = len(a.sounds)
attack(f)
ok &= expect(gone(f) and heard('entity.item_frame.break', n), 'the next creative hit removes the frame')
ok &= expect(not items('diamond') and not items('item_frame'), 'and nothing is dropped')

# ---- Survival hits: the item drops, then the frame.
frames = hang('item_frame', ITEM_FRAME, x + 3, y + 1, z, WEST)
f = frames[0] if frames else -1
a.creative(36, 'diamond', 2); a.pump(0.2)
interact(f)
rcon.cmd(f'gamemode survival {NAME}'); a.pump(0.3)
attack(f)
ok &= expect(items('diamond') and data(sel, 'Item.id') is None and not gone(f), 'a survival hit knocks the item out as an item')
attack(f)
ok &= expect(gone(f) and items('item_frame'), f'the next hit knocks the frame off as an item: {gone(f)} {items("item_frame")}')
rcon.cmd(f'gamemode creative {NAME}'); rcon.cmd('kill @e[type=item]'); a.pump(0.4)

# ---- Floors and ceilings, and glowing frames.
frames = hang('item_frame', ITEM_FRAME, x + 1, y - 1, z + 3, UP)
f = frames[0] if frames else -1
sel = at('item_frame', x + 1.5, y, z + 3.5)
pos = nums(data(sel, 'Pos'))
ok &= expect(len(frames) == 1 and born[f][1] == UP and near(pos, [x + 1.5, y + 0.03125, z + 3.5]) and nums(data(sel, 'Rotation')) == [0.0, -90.0], f'a frame lies on the floor: {pos}')
rcon.cmd(f'setblock {x + 1} {y + 3} {z + 3} stone'); a.pump(0.3)
frames = hang('glow_item_frame', GLOW_FRAME, x + 1, y + 3, z + 3, DOWN)
g = frames[0] if frames else -1
sel = at('glow_item_frame', x + 1.5, y + 2.9, z + 3.5)
pos = nums(data(sel, 'Pos'))
ok &= expect(len(frames) == 1 and born[g][1] == DOWN and near(pos, [x + 1.5, y + 2.96875, z + 3.5]) and nums(data(sel, 'Rotation')) == [0.0, 90.0], f'a glowing frame hangs under a ceiling: {pos}')

# ---- A frame whose block goes drops off.
rcon.cmd(f'setblock {x + 1} {y + 3} {z + 3} air')
a.pump(6.0)
ok &= expect(gone(g) and items('glow_item_frame'), 'a frame whose block is gone drops off within five seconds')
rcon.cmd('kill @e[type=item]')

# ---- An arrow knocks the item out.
rcon.cmd(f'summon item_frame {x + 2} {y + 1} {z - 3} {{Facing:4b,Item:{{id:"minecraft:stick",count:1}}}}'); a.pump(0.4)
rcon.cmd(f'summon arrow {x + 1.0} {y + 1.5} {z - 2.5} {{Motion:[1.5d,0.0d,0.0d]}}'); a.pump(1.0)
sel = at('item_frame', x + 2.5, y + 1.5, z - 2.5)
ok &= expect(items('stick') and data(sel, 'Facing') == '4b' and data(sel, 'Item.id') is None, 'an arrow knocks the item out of a frame')
rcon.cmd('kill @e[type=item]'); rcon.cmd('kill @e[type=arrow]'); rcon.cmd('kill @e[type=item_frame]'); a.pump(0.3)

# ---- Paintings: the biggest that fits, only on walls.
n = len(a.sounds)
pics = hang('painting', PAINTING, x + 3, y + 1, z + 2, WEST)
p = pics[0] if pics else -1
sel = at('painting', x + 2.5, y + 2, z + 2.5) .replace('distance=..1.2', 'distance=..4')
variant = (data(sel, 'variant') or '').strip('"').replace('minecraft:', '')
ok &= expect(len(pics) == 1 and born[p][1] == WEST and variant in BIG, f'a painting item hangs one of the biggest pictures that fit: {variant}')
ok &= expect(heard('entity.painting.place', n) and data(sel, 'facing') == '1b', f'it is heard and faces out of the wall: {data(sel, "facing")}')
ok &= expect(any(b'\x09\x22' in d for d in synced.get(pics[0] if pics else -1, [])), 'the picture is shown to the client')
rcon.cmd(f'setblock {x - 3} {y} {z} stone'); a.pump(0.3)
pics2 = hang('painting', PAINTING, x - 3, y, z, EAST)
sel2 = at('painting', x - 1.5, y + 0.5, z + 0.5)
variant = (data(sel2, 'variant') or '').strip('"').replace('minecraft:', '')
pos = nums(data(sel2, 'Pos'))
ok &= expect(len(pics2) == 1 and variant in SMALL and near(pos, [x - 2 + 0.03125, y + 0.5, z + 0.5]), f'on a single block it is a small one: {variant} at {pos}')
floor = hang('painting', PAINTING, x + 1, y - 1, z - 3, UP)
ok &= expect(floor == [], f'no painting on the floor: {floor}')
rcon.cmd(f'gamemode survival {NAME}'); a.pump(0.3)
n = len(a.sounds)
attack(pics2[0] if pics2 else -1)
ok &= expect(gone(pics2[0] if pics2 else -1) and items('painting') and heard('entity.painting.break', n), f'a hit knocks a painting off as an item: {gone(pics2[0] if pics2 else -1)} {items("painting")}')
rcon.cmd(f'gamemode creative {NAME}')

rcon.cmd('kill @e[type=item]'); rcon.cmd('kill @e[type=painting]'); rcon.cmd('kill @e[type=item_frame]')

# ---- A map in a frame: the frame's marker on the map, kept up to date for everyone.
rcon.cmd(f'clear {NAME}'); a.pump(0.3)
a.creative(36, 'map', 1); a.pump(0.2)
a.send(67, vi(0) + vi(900) + struct.pack('>ff', 0.0, 0.0)); a.pump(0.6)
made = [sl for sl in range(36, 45) if a.slots.get((0, sl), (0, 0))[0] == ITEM['filled_map']]
ok &= expect(len(made) == 1, f'using an empty map makes a map: {made}')
frames = hang('item_frame', ITEM_FRAME, x + 3, y + 1, z, WEST)
f = frames[0] if frames else -1
sel = at('item_frame', x + 2.5, y + 1.5, z + 0.5)
a.send(54, struct.pack('>h', (made[0] if made else 37) - 36)); a.pump(0.2)
interact(f)
held = data(sel, 'Item.id')
ok &= expect(held is not None and 'minecraft:filled_map' in held, f'the map goes into the frame: {held}')
mid = int(nums(data(sel, 'Item.components.minecraft:map_id') or data(sel, 'Item.components."minecraft:map_id"'))[0])
rcon.cmd(f'clear {NAME}')
mark = len(maps)
a.pump(3.0)
seen = [m[1] for m in maps[mark:] if m[0] == mid]
ok &= expect(bool(seen) and MARK_FRAME in seen[-1] and MARK_PLAYER not in seen[-1], f'a map in a frame is sent to a player who does not carry it, with the frame marked on it: {seen[-3:]}')
attack(f)
ok &= expect(data(sel, 'Item.id') is None, 'a creative hit takes the map out')
rcon.cmd(f'item replace entity {NAME} weapon.mainhand with filled_map[map_id={mid}]')
mark = len(maps)
a.pump(2.0)
seen = [m[1] for m in maps[mark:] if m[0] == mid]
ok &= expect(bool(seen) and MARK_FRAME not in seen[-1] and MARK_PLAYER in seen[-1], f'the marker goes with the map: {seen[-3:]}')
rcon.cmd(f'clear {NAME}'); rcon.cmd('kill @e[type=item_frame]')
a.send(54, struct.pack('>h', 0)); a.pump(0.2)
if os.environ.get('DECOR_DEBUG'):
    print('sounds', [s[0] for s in a.sounds])
    print('painting data', [d.hex() for d in synced.get(pics[0] if pics else -1, [])])
print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
