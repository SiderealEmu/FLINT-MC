#!/usr/bin/env python3
# Scripted Java 26.4.1 test of boats against a creative-mode server on a flat world (Flint, or
# vanilla for comparison): a boat item sets a boat where the player looks, turned the way the
# player faces, and not into another boat; right-clicking gets in (SET_PASSENGERS), the
# client then steers (MOVE_VEHICLE, PADDLE_BOAT) and the server follows, refusing moves into
# blocks or across the map (clientbound MOVE_VEHICLE); sneaking gets out beside the boat; a
# pig that bumps into an empty boat is pulled aboard and a player getting in takes the
# front seat; a creative hit removes the boat, survival hits break it into its item; a
# chest boat opens three rows of slots (sneak-click, or the inventory key while riding),
# keeps what is put in, and spills it when the boat goes; a boat item goes on water; and a
# dispenser facing water launches its boat.
#
# The server needs RCON (the bot sets up blocks and reads entity data through it):
#   python3 tools/boat_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import math, os, socket, struct, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
NAME = 'Boater'
ITEM = {'oak_boat': 998, 'oak_chest_boat': 999, 'bamboo_raft': 1018, 'diamond': 1035}
OAK_BOAT, OAK_CHEST_BOAT, RAFT, PIG, ITEM_ENTITY = 92, 93, 9, 103, 74
SET_PASSENGERS, CB_MOVE_VEHICLE, SET_DATA, POSITION_SYNC = 110, 59, 102, 36
SB_MOVE_VEHICLE, SB_PADDLE, SB_INTERACT, SB_ATTACK, SB_PLAYER_COMMAND = 34, 35, 26, 1, 42
PADDLE_LEFT, PADDLE_RIGHT = 11, 12
javabot.setup(HOST, PORT, OUT, ITEM)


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
where = {}       # entity id -> position
born = {}        # entity id -> the position it appeared at
kinds = {}       # entity id -> entity type
rides = []       # (vehicle, [passengers]) in arrival order
pushed_back = [] # positions the server sent for our vehicle
flags = {}       # entity id -> {index: bool} for the boolean data values
orig = javabot.Client.on_packet


def on_packet(self, pid, d):
    if self.state == 'play':
        if pid == 1:
            eid, j = javabot.rvi(d, 0); j += 16; ty, j = javabot.rvi(d, j)
            where[eid] = list(struct.unpack('>ddd', d[j:j+24])); kinds[eid] = ty; born[eid] = list(where[eid])
        elif pid in (55, 56):
            eid, j = javabot.rvi(d, 0)
            if eid in where:
                for k, v in enumerate(javabot.read_delta(d, j)[0]):
                    where[eid][k] += v
        elif pid == POSITION_SYNC:
            eid, j = javabot.rvi(d, 0)
            where[eid] = javabot.read_path(d, j)[0]
        elif pid == SET_PASSENGERS:
            v, j = javabot.rvi(d, 0); n, j = javabot.rvi(d, j); ps = []
            for _ in range(n):
                p, j = javabot.rvi(d, j); ps.append(p)
            rides.append((v, ps))
        elif pid == CB_MOVE_VEHICLE:
            pushed_back.append(list(struct.unpack('>ddd', d[:24])))
        elif pid == SET_DATA:
            eid, j = javabot.rvi(d, 0)
            while j < len(d) and d[j] != 0xff:
                idx = d[j]; ty, j = javabot.rvi(d, j + 1)
                if ty == 8: flags.setdefault(eid, {})[idx] = d[j] != 0; j += 1
                elif ty == 0: j += 1
                elif ty == 3: j += 4
                elif ty == 1 or ty >= 20: _, j = javabot.rvi(d, j)
                else: break
    orig(self, pid, d)


javabot.Client.on_packet = on_packet
a = join(NAME)
rcon.cmd(f'gamemode creative {NAME}')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
rcon.cmd(f'fill {x - 2} {y} {z - 12} {x + 30} {y + 6} {z + 12} air')
rcon.cmd('kill @e[type=!player]')
a.pump(0.5)
ok = True


def data(sel, path):
    out = rcon.cmd(f'data get entity {sel} {path}')
    return out.split('entity data: ', 1)[1] if 'entity data: ' in out else None


def nums(text):
    import re
    return [float(v) for v in re.findall(r'-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?', text or '')]


def of_type(ty, since=0):
    return [e[1] for e in a.events[since:] if e[0] == 'add_entity' and e[2] == ty]


def gone(eid):
    return any(e[0] == 'remove' and eid in e[1] for e in a.events)


def stand(px, pz):
    a.move(px, y, pz); a.pump(0.15)


def use_at(tx, ty, tz):
    yaw, pitch = a.look_at(tx, ty, tz); a.pump(0.1)
    a.use_item(yaw, pitch); a.pump(0.5)
    return yaw


def interact(eid, sneaking=False):
    a.send(SB_INTERACT, vi(eid) + vi(0) + b'\x00' + (b'\x01' if sneaking else b'\x00')); a.pump(0.4)


def steer(pos, yaw=0.0, ground=True):
    a.send(SB_MOVE_VEHICLE, struct.pack('>dddffB', pos[0], pos[1], pos[2], yaw, 0.0, 1 if ground else 0))
    a.send(13)


def near(p, q, eps=0.02):
    return p is not None and len(p) >= 3 and all(abs(p[i] - q[i]) < eps for i in range(3))


# ---- Placing.
stand(x + 0.5, z + 0.5)
a.creative(36, 'oak_boat', 1); a.pump(0.2)
mark = len(a.events)
yaw = use_at(x + 3.5, y, z + 0.5)
boats = of_type(OAK_BOAT, mark)
ok &= expect(len(boats) == 1 and near(born.get(boats[0]), [x + 3.5, y, z + 0.5]), f'a boat item sets a boat where the player looks: {[born.get(b) for b in boats]}')
boat = boats[0] if boats else -1
rot = nums(data(f'@e[type=oak_boat,limit=1]', 'Rotation'))
ok &= expect(len(rot) == 2 and abs((rot[0] - yaw + 180) % 360 - 180) < 0.01, f'the boat faces the way the player does: {rot} vs {yaw}')
mark = len(a.events)
use_at(x + 3.5, y, z + 0.5)
ok &= expect(of_type(OAK_BOAT, mark) == [], 'no second boat into the first')

# ---- Getting in, steering, getting out.
stand(x + 2.0, z + 0.5)
interact(boat)
ok &= expect((boat, [a.id]) in rides, f'right-clicking the boat seats the player: {rides}')
ppos = nums(data(NAME, 'Pos'))
ok &= expect(near(ppos, [x + 3.5, y + 0.5625 / 3 - 0.6, z + 0.5], 1e-3), f'the player sits a third of the way up the boat: {ppos}')
a.send(SB_PADDLE, b'\x01\x01'); a.pump(0.3)
ok &= expect(flags.get(boat, {}).get(PADDLE_LEFT) and flags.get(boat, {}).get(PADDLE_RIGHT), f'both paddles move: {flags.get(boat)}')
for i in range(1, 21):
    steer([x + 3.5 + 0.1 * i, y, z + 0.5]); a.pump(0.05)
a.pump(0.3)
bpos = nums(data(f'@e[type=oak_boat,limit=1]', 'Pos'))
ok &= expect(near(bpos, [x + 5.5, y, z + 0.5], 1e-6), f'the server follows the steering client: {bpos}')
a.send(SB_PADDLE, b'\x00\x01'); a.pump(0.3)
ok &= expect(flags.get(boat, {}).get(PADDLE_LEFT) is False and flags.get(boat, {}).get(PADDLE_RIGHT), f'the left paddle stops: {flags.get(boat)}')
# A wall ahead: the client claims a spot inside it and is put back.
rcon.cmd(f'fill {x + 7} {y} {z - 1} {x + 7} {y + 1} {z + 1} stone'); a.pump(0.3)
pushed_back.clear()
steer([x + 7.2, y, z + 0.5]); a.pump(0.4)
bpos = nums(data(f'@e[type=oak_boat,limit=1]', 'Pos'))
ok &= expect(len(pushed_back) == 1 and near(pushed_back[0], [x + 5.5, y, z + 0.5], 1e-6) and near(bpos, [x + 5.5, y, z + 0.5], 1e-6), f'a move into a wall is refused: {pushed_back} {bpos}')
pushed_back.clear()
steer([x + 45.5, y, z + 0.5]); a.pump(0.4)
bpos = nums(data(f'@e[type=oak_boat,limit=1]', 'Pos'))
ok &= expect(len(pushed_back) == 1 and near(bpos, [x + 5.5, y, z + 0.5], 1e-6), f'a move across the map is refused: {pushed_back} {bpos}')
rcon.cmd(f'fill {x + 7} {y} {z - 1} {x + 7} {y + 1} {z + 1} air')
# Getting out: a boat sets its rider down past its side, the way the rider looks.
a.pos = None
a.look(-90.0, 0.0); a.send(13); a.pump(0.2)
a.sneak(True); a.send(13); a.pump(0.5)
a.sneak(False); a.send(13); a.pump(0.3)
ok &= expect(rides[-1] == (boat, []), f'sneaking gets the player out: {rides[-1]}')
side = (1.375 * math.sqrt(2) + 0.6 + 1e-5) / 2
ok &= expect(near(a.pos, [x + 5.5 + side, y, z + 0.5], 1e-4), f'the player is set down beside the boat, the way they look: {a.pos}')

# ---- A pig is pulled aboard; the player takes the front seat.
rcon.cmd(f'summon pig {x + 6.3} {y} {z + 0.5} {{NoAI:1b,Tags:["bp"]}}'); a.pump(0.6)
pigs = [e for e, t in kinds.items() if t == PIG]
ok &= expect(len(pigs) == 1 and rides[-1] == (boat, pigs), f'a pig touching the empty boat is pulled aboard: {rides[-1]}')
stand(x + 4.0, z + 0.5)
interact(boat)
ok &= expect(rides[-1] == (boat, [a.id] + pigs), f'a player getting in takes the front seat: {rides[-1]}')
pig = nums(data('@e[tag=bp,limit=1]', 'Pos'))
a.sneak(True); a.send(13); a.pump(0.5)
a.sneak(False); a.send(13); a.pump(0.3)
ok &= expect(rides[-1] == (boat, pigs), f'the pig stays when the player leaves: {rides[-1]}')

# ---- Breaking: a creative hit removes it, survival hits break it into its item.
mark = len(a.events)
stand(x + 4.0, z + 0.5)
a.send(SB_ATTACK, vi(boat)); a.pump(0.6)
ok &= expect(gone(boat) and of_type(ITEM_ENTITY, mark) == [], 'a creative hit removes the boat and leaves no item')
rcon.cmd('kill @e[tag=bp]'); a.pump(0.3); rcon.cmd('kill @e[type=item]'); a.pump(0.3)
a.creative(36, 'bamboo_raft', 1); a.pump(0.2)
mark = len(a.events)
use_at(x + 5.5, y, z + 1.5)
rafts = of_type(RAFT, mark)
ok &= expect(len(rafts) == 1, f'a raft item sets a raft: {rafts}')
raft = rafts[0] if rafts else -1
rcon.cmd(f'gamemode survival {NAME}'); a.pump(0.3)
stand(x + 3.0, z + 1.5)
mark = len(a.events)
hits = 0
while hits < 30 and not gone(raft):
    a.send(SB_ATTACK, vi(raft)); hits += 1; a.pump(0.3)
a.pump(0.3)
drop = data(f'@e[type=item,limit=1]', 'Item.id')
ok &= expect(gone(raft) and 3 <= hits <= 12 and drop is not None and 'bamboo_raft' in drop, f'survival hits break the raft into its item: {hits} hits, {drop}')
rcon.cmd(f'gamemode creative {NAME}'); rcon.cmd('kill @e[type=item]'); a.pump(0.4)

# ---- A chest boat: its slots, the inventory key, spilling.
a.creative(36, 'oak_chest_boat', 1); a.pump(0.2)
mark = len(a.events)
stand(x + 0.5, z + 4.5)
use_at(x + 3.5, y, z + 4.5)
chests = of_type(OAK_CHEST_BOAT, mark)
ok &= expect(len(chests) == 1, f'a chest boat item sets a chest boat: {chests}')
cb = chests[0] if chests else -1
stand(x + 2.0, z + 4.5)
a.creative(36, 'diamond', 3); a.pump(0.2)
a.sneak(True); a.send(13); a.pump(0.2)
n = len(a.opened())
interact(cb, True)
a.sneak(False); a.send(13); a.pump(0.2)
opened = a.opened()[n:]
ok &= expect(len(opened) == 1 and opened[0][2] == 2, f'sneak-clicking a chest boat opens three rows: {opened}')
a.click(54); a.pump(0.2); a.click(5); a.pump(0.3)
a.close(); a.pump(0.3)
items = data('@e[type=oak_chest_boat,limit=1]', 'Items')
ok &= expect(items is not None and 'diamond' in items and 'Slot: 5b' in items and nums(items.split('count:')[1])[0] == 3, f'the chest keeps what is put in: {items}')
interact(cb)
ok &= expect(rides[-1] == (cb, [a.id]), f'a plain click gets in: {rides[-1]}')
n = len(a.opened())
a.send(SB_PLAYER_COMMAND, vi(a.id) + vi(5) + vi(0)); a.pump(0.4)
opened = a.opened()[n:]
ok &= expect(len(opened) == 1 and opened[0][2] == 2 and a.slot(5)[1] == 3, f'the inventory key opens the chest while riding: {opened} {a.slot(5)}')
a.close(); a.pump(0.2)
a.sneak(True); a.send(13); a.pump(0.5)
a.sneak(False); a.send(13); a.pump(0.3)
mark = len(a.events)
stand(x + 0.5, z + 4.5)
a.send(SB_ATTACK, vi(cb)); a.pump(0.6)
spilled = data('@e[type=item,limit=1]', 'Item.id')
ok &= expect(gone(cb) and len(of_type(ITEM_ENTITY, mark)) == 1 and spilled is not None and 'diamond' in spilled, f'a broken chest boat spills its chest: {spilled}')
rcon.cmd('kill @e[type=item]'); a.pump(0.3)

# ---- On water, and from a dispenser.
rcon.cmd(f'fill {x + 10} {y - 1} {z - 3} {x + 16} {y - 1} {z + 3} water'); a.pump(0.5)
a.creative(36, 'oak_boat', 1); a.pump(0.2)
stand(x + 8.5, z + 0.5)
mark = len(a.events)
use_at(x + 12.5, y - 0.2, z + 0.5)
floats = of_type(OAK_BOAT, mark)
ok &= expect(len(floats) == 1 and abs(born[floats[0]][1] - (y - 1 + 8 / 9)) < 0.01 and abs(born[floats[0]][2] - (z + 0.5)) < 0.01, f'a boat item goes on the water it is aimed at: {[born.get(b) for b in floats]}')
a.pump(1.5)
fpos = nums(data('@e[type=oak_boat,limit=1]', 'Pos'))
ok &= expect(len(fpos) == 3 and abs(fpos[1] - (y - 0.47673)) < 0.002, f'the boat settles on the water: {fpos}')
rcon.cmd('kill @e[type=oak_boat]'); a.pump(0.3)
mark = len(a.events)
rcon.cmd(f'setblock {x + 9} {y - 1} {z + 2} dispenser[facing=east]{{Items:[{{Slot:0b,id:"minecraft:oak_boat",count:1}}]}}')
rcon.cmd(f'setblock {x + 9} {y} {z + 2} redstone_block'); a.pump(0.8)
shot = of_type(OAK_BOAT, mark)
want = [x + 9.5 + 0.5625 + 1.375 / 2, y - 0.5 + 1.0, z + 2.5]
ok &= expect(len(shot) == 1 and near(born[shot[0]], want, 1e-6), f'a dispenser facing water launches its boat: {[born.get(b) for b in shot]} vs {want}')
rot = nums(data('@e[type=oak_boat,limit=1]', 'Rotation'))
ok &= expect(len(rot) == 2 and rot[0] == 270.0, f'the launched boat points east: {rot}')
left = rcon.cmd(f'data get block {x + 9} {y - 1} {z + 2} Items')
ok &= expect('oak_boat' not in left, f'the dispenser used up its boat: {left}')

# ---- Clean up.
rcon.cmd(f'fill {x + 9} {y - 1} {z - 3} {x + 16} {y} {z + 3} air')
rcon.cmd(f'fill {x + 9} {y - 1} {z - 3} {x + 16} {y - 1} {z + 3} grass_block')
rcon.cmd('kill @e[type=!player]')
print('RESULT', 'ok' if ok else 'FAILED')
sys.exit(0 if ok else 1)
