#!/usr/bin/env python3
# Scripted Java 26.4.1 test of cushions against a creative-mode server on a flat world
# (Flint, or vanilla for comparison): the item sets a cushion down on top of the clicked
# block, in the middle sideways and at the height of the click, turned to the nearest
# quarter facing the player, in its colour, and not on a side face or where a cushion lies;
# on a cauldron the click is checked against its collision; a click sits the player down
# (heard), sneaking or a cushion someone sits on passes the click, getting up is heard; a
# survival hit breaks it into its named item, a creative hit removes it with nothing
# dropped, an adventure player cannot; without the block under it, it pops off.
#
# The server needs RCON (the bot sets up blocks and reads entity data through it):
#   python3 tools/cushion_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import json, os, re, socket, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi, pos_long

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
NAME = 'Sitter'
CUSHION = 33
SET_ENTITY_DATA, SET_PASSENGERS = 102, 110
SB_INTERACT, SB_ATTACK, SB_USE_ITEM_ON = 26, 1, 66
UP, EAST = 1, 5
BLOCKS, NEUTRAL = 4, 6
javabot.setup(HOST, PORT, OUT, {})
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
born = {}        # entity id -> (position, yaw byte, data)
synced = {}      # entity id -> the entity data packets it got
seats = []       # (vehicle, passengers) from set_passengers
orig = javabot.Client.on_packet


def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; ty, j = javabot.rvi(d, j)
            p = list(struct.unpack('>ddd', d[j:j+24])); j += 24
            # velocity (LpVec3: one byte when still), pitch, yaw, head yaw, data
            j += 1 if d[j] == 0 else 6
            pitch, yaw = d[j], d[j + 1]
            data, _ = javabot.rvi(d, j + 3)
            born[eid] = (p, yaw, data)
        elif pid == SET_ENTITY_DATA:
            eid, j = javabot.rvi(d, 0)
            synced.setdefault(eid, []).append(d[j:])
        elif pid == SET_PASSENGERS:
            v, j = javabot.rvi(d, 0); n, j = javabot.rvi(d, j); ps = []
            for _ in range(n):
                p, j = javabot.rvi(d, j); ps.append(p)
            seats.append((v, ps))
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
a.move(x + 0.5, y, z + 0.5); a.pump(0.3)
ok = True


def data(sel, path):
    out = rcon.cmd(f'data get entity {sel} {path}')
    return out.split('entity data: ', 1)[1] if 'entity data: ' in out else None


def nums(text):
    return [float(v) for v in re.findall(r'-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?', text or '')]


def cushions(since=0):
    return [e[1] for e in a.events[since:] if e[0] == 'add_entity' and e[2] == CUSHION]


def gone(eid):
    return any(e[0] == 'remove' and eid in e[1] for e in a.events)


def use_on(bx, by, bz, face, cx, cy, cz):
    """Right click a block face at a point on it (the cursor, inside the block)."""
    a.dig_seq += 1
    a.send(SB_USE_ITEM_ON, vi(0) + pos_long(bx, by, bz) + vi(face) + struct.pack('>fff', cx, cy, cz) + b'\x00\x00' + vi(a.dig_seq))
    a.pump(0.5)


def click(eid, sneaking=False):
    """Right click an entity (no click point: the plain interact). The packet says whether
    the player sneaks (`usingSecondaryAction`)."""
    a.send(SB_INTERACT, vi(eid) + vi(0) + b'\x00' + (b'\x01' if sneaking else b'\x00')); a.pump(0.4)


def attack(eid, times=1):
    for _ in range(times):
        a.send(SB_ATTACK, vi(eid))
    a.pump(0.5)


def near(p, q, eps=1e-6):
    return p is not None and len(p) >= 3 and all(abs(p[i] - q[i]) < eps for i in range(3))


def hold(item):
    rcon.cmd(f'item replace entity {NAME} weapon.mainhand with {item}'); a.pump(0.2)


def held():
    """What the player holds: (name, count), or ('air', 0)."""
    name = data(NAME, 'SelectedItem.id')
    if name is None:
        return ('air', 0)
    return (name.strip('"').replace('minecraft:', ''), int(nums(data(NAME, 'SelectedItem.count'))[0]))


def at(px, py, pz):
    return f'@e[type=cushion,x={px},y={py},z={pz},distance=..0.8,limit=1,sort=nearest]'


def summon(px, py, pz, nbt='{}'):
    """Summon a cushion; returns (entity id, selector)."""
    mark = len(a.events)
    rcon.cmd(f'summon cushion {px} {py} {pz} {nbt}'); a.pump(0.4)
    new = cushions(mark)
    return (new[0] if new else -1, at(px, py, pz))


def heard(name, since, source=None):
    return [s for s in a.sounds[since:] if s[0].replace('minecraft:', '') == name and (source is None or s[1] == source)]


def items(name):
    out = rcon.cmd(f'execute if entity @e[type=item,nbt={{Item:{{id:"minecraft:{name}"}}}}]').lower()
    return 'passed' in out


def riding():
    return 'passed' in rcon.cmd(f'execute as {NAME} on vehicle if entity @s[type=cushion]').lower()


def clean():
    rcon.cmd(f'ride {NAME} dismount')
    rcon.cmd('kill @e[type=cushion]'); rcon.cmd('kill @e[type=pig]'); rcon.cmd('kill @e[type=item]'); rcon.cmd(f'clear {NAME}'); a.pump(0.3)
    a.move(x + 0.5, y, z + 0.5); a.pump(0.2)


# ---- The item sets one down on top of the clicked block, facing the player.
a.look(100.0, 0.0); a.send(13); a.pump(0.2)
hold('red_cushion 2')
mark, n = len(a.events), len(a.sounds)
use_on(x + 2, y - 1, z, UP, 0.5, 1.0, 0.5)
new = cushions(mark)
c = new[0] if new else -1
sel = at(x + 2.5, y, z + 0.5)
ok &= expect(len(new) == 1 and near(born.get(c, ([],))[0], [x + 2.5, y, z + 0.5]), f'the item sets a cushion on the clicked block: {[born.get(e) for e in new]}')
rot = nums(data(sel, 'Rotation'))
ok &= expect(rot == [90.0, 0.0], f'it is turned to the nearest quarter facing the player (looking 100 gives 90): {rot}')
ok &= expect(data(sel, 'color') == '"red"', f'in the colour of the item: {data(sel, "color")}')
place = heard('entity.cushion.place', n)
ok &= expect(bool(place) and place[0][1] == BLOCKS and place[0][3:] == (0.75, 0.8), f'setting it down is heard as a block sound, volume 0.75, pitch 0.8: {place}')
ok &= expect(held() == ('red_cushion', 2), f'a creative player keeps the item: {held()}')
packets = b''.join(synced.get(c, []))
ok &= expect(b'\x08' + bytes([43]) + bytes([14]) in packets, f'its colour (red, 14) is in its entity data: {packets.hex()}')
mark = len(a.events)
use_on(x + 2, y - 1, z, UP, 0.3, 1.0, 0.7)
ok &= expect(cushions(mark) == [], 'no second cushion where one lies')
mark = len(a.events)
use_on(x + 2, y - 1, z + 2, EAST, 1.0, 0.5, 0.5)
ok &= expect(cushions(mark) == [], 'nothing on a side face')
rcon.cmd(f'gamemode survival {NAME}'); a.pump(0.3)
a.look(-22.0, 0.0); a.send(13); a.pump(0.2)
mark = len(a.events)
use_on(x + 2, y - 1, z + 2, UP, 0.5, 1.0, 0.5)
rot = nums(data(at(x + 2.5, y, z + 2.5), 'Rotation'))
ok &= expect(len(cushions(mark)) == 1 and rot == [0.0, 0.0] and held() == ('red_cushion', 1), f'a survival player uses one up (looking -22 gives 0): {rot} {held()}')
rcon.cmd(f'gamemode creative {NAME}'); a.pump(0.2)
clean()

# ---- On a slab it lies at the slab's top; a named item names it.
rcon.cmd(f'setblock {x + 2} {y} {z} stone_slab[type=bottom]')
hold('blue_cushion[custom_name="Puff"]')
mark = len(a.events)
use_on(x + 2, y, z, UP, 0.5, 0.5, 0.5)
new = cushions(mark)
sel = at(x + 2.5, y + 0.5, z + 0.5)
ok &= expect(len(new) == 1 and near(born.get(new[0], ([],))[0] if new else None, [x + 2.5, y + 0.5, z + 0.5]) and 'Puff' in (data(sel, 'CustomName') or ''),
             f'on a slab it lies at the slab\'s top, with the item\'s name: {[born.get(e) for e in new]} {data(sel, "CustomName")}')
rcon.cmd(f'setblock {x + 2} {y} {z} air')
clean()

# ---- On a cauldron the click is checked against its collision (the hollow inside): one on
# the middle of its top meets nothing before the outline, so the cushion lies on the rim.
rcon.cmd(f'setblock {x + 2} {y} {z} cauldron')
a.look(90.0, 60.0); a.send(13); a.pump(0.2)
hold('green_cushion')
mark = len(a.events)
use_on(x + 2, y, z, UP, 0.5, 1.0, 0.5)
new = cushions(mark)
where = born.get(new[0], ([],))[0] if new else None
ok &= expect(len(new) == 1 and near(where, [x + 2.5, y + 1, z + 0.5]), f'on a cauldron it lies across the top: {where}')
rcon.cmd(f'setblock {x + 2} {y} {z} air')
a.look(0.0, 0.0); a.send(13); a.pump(0.2)
clean()

# ---- A click sits the player down; getting up is heard.
c, sel = summon(x + 2.5, y, z + 0.5, '{color:"yellow"}')
n, s0 = len(a.sounds), len(seats)
click(c)
ok &= expect(riding() and any(v == c and a.id in ps for v, ps in seats[s0:]), f'a click sits the player on it: {seats[s0:]}')
sit = heard('entity.cushion.sit', n)
ok &= expect(bool(sit) and sit[0][1] == NEUTRAL, f'sitting down is heard: {sit}')
n = len(a.sounds)
rcon.cmd(f'ride {NAME} dismount'); a.pump(0.4)
up = heard('entity.cushion.get_up', n)
ok &= expect(not riding() and bool(up) and up[0][1] == NEUTRAL, f'getting up is heard: {up}')
a.move(x + 0.5, y, z + 0.5); a.pump(0.2)
a.sneak(True); a.pump(0.2)
click(c, sneaking=True)
ok &= expect(not riding(), 'a sneaking click does not sit down')
a.sneak(False); a.pump(0.2)
rcon.cmd(f'ride {NAME} dismount'); a.pump(0.2)
rcon.cmd(f'summon pig {x + 5.5} {y} {z + 0.5} {{NoAI:1b,Tags:["rider"]}}'); a.pump(0.2)
rcon.cmd(f'ride @e[tag=rider,limit=1] mount {sel}'); a.pump(0.3)
click(c)
ok &= expect(not riding(), 'nor does a click on a cushion someone sits on')
clean()

# ---- Hits break it (three blocks away, so the drops stay out of the player's reach).
c, sel = summon(x + 3.5, y, z + 0.5, '{color:"lime",CustomName:"Puff"}')
rcon.cmd(f'gamemode survival {NAME}'); a.pump(0.3)
n = len(a.sounds)
attack(c)
ok &= expect(gone(c) and bool(heard('entity.cushion.break', n)), f'a survival hit breaks it: {gone(c)}')
ok &= expect(items('lime_cushion'), 'its item drops')
name = data('@e[type=item,nbt={Item:{id:"minecraft:lime_cushion"}},limit=1]', 'Item.components."minecraft:custom_name"')
ok &= expect(name is not None and 'Puff' in name, f'the item keeps the cushion\'s name: {name}')
clean()
c, sel = summon(x + 3.5, y, z + 0.5, '{color:"cyan"}')
rcon.cmd(f'gamemode adventure {NAME}'); a.pump(0.3)
attack(c, 2)
ok &= expect(not gone(c), 'an adventure player cannot break it')
rcon.cmd(f'gamemode creative {NAME}'); a.pump(0.3)
attack(c)
a.pump(0.3)
ok &= expect(gone(c) and not items('cyan_cushion'), 'a creative hit removes it with nothing dropped')
clean()

# ---- Without the block under it, it pops off at its next look (every 101st tick).
rcon.cmd(f'setblock {x + 3} {y} {z} stone')
c, sel = summon(x + 3.5, y + 1, z + 0.5, '{color:"purple"}')
rcon.cmd(f'setblock {x + 3} {y} {z} air')
a.pump(6.0)
ok &= expect(gone(c) and items('purple_cushion'), f'with nothing under it, it pops off into its item: {gone(c)}')
clean()

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
