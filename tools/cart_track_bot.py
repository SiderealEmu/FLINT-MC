#!/usr/bin/env python3
# Scripted Java 26.4.1 test of minecarts in a world made with the minecart_improvements
# experiment (Flint: initial_enabled_packs = "vanilla,minecart_improvements"; vanilla:
# initial-enabled-packs the same) on a flat world in creative mode: the client is told of
# the experiment while it joins; a rolling cart is sent as the way it took along the track
# (MOVE_MINECART_ALONG_TRACK) and never as plain moves; the ways join up and end where the
# cart is; a fast cart's way has a stop for every rail; a rider rolls the cart with the
# forward key; a cart placed on a slope leans into it.
#
# The server needs RCON. The ways of the summoned carts are written to <out-dir>/ways.json,
# so that a run on Flint can be compared with one on vanilla (they are the same to the bit).
#   python3 tools/cart_track_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import json, os, re, socket, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, rvi, vi

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
NAME = 'Tracker'
ITEM = {'minecart': 989}
MINECART = 88
CFG_FEATURES, CFG_KNOWN_PACKS = 13, 15
MOVE_POS, MOVE_POS_ROT, ALONG_TRACK, MOVE_ROT, POSITION_SYNC, SET_PASSENGERS = 55, 56, 57, 58, 36, 110
SB_INTERACT, SB_PLAYER_INPUT = 26, 43
X, Y, Z = 600, -60, 600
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
features, packs = [], []
born = {}     # entity id -> (position, pitch, yaw as sent)
ways = {}     # entity id -> list of ways; a way is a list of (pos, movement, yaw, pitch, weight)
plain = {}    # entity id -> plain move packets seen
rides = []
orig = javabot.Client.on_packet


def text(d, j):
    n, j = rvi(d, j)
    return d[j:j+n].decode(), j + n


def on_packet(self, pid, d):
    if self.state == 'config':
        if pid == CFG_FEATURES:
            n, j = rvi(d, 0)
            for _ in range(n):
                s, j = text(d, j); features.append(s)
        elif pid == CFG_KNOWN_PACKS:
            n, j = rvi(d, 0)
            for _ in range(n):
                ns, j = text(d, j); i, j = text(d, j); v, j = text(d, j); packs.append((ns, i))
    elif self.state == 'play':
        if pid == 1:
            eid, j = rvi(d, 0); j += 16; ty, j = rvi(d, j)
            born[eid] = list(struct.unpack('>ddd', d[j:j+24]))
        elif pid == ALONG_TRACK:
            eid, j = rvi(d, 0); n, j = rvi(d, j); way = []
            for _ in range(n):
                f = struct.unpack('>dddddd', d[j:j+48]); yaw, pitch = struct.unpack('>bb', d[j+48:j+50])
                w = struct.unpack('>f', d[j+50:j+54])[0]; j += 54
                way.append([list(f[:3]), list(f[3:]), yaw, pitch, w])
            if j != len(d): way.append(['left over', len(d) - j])
            ways.setdefault(eid, []).append(way)
        elif pid in (MOVE_POS, MOVE_POS_ROT, MOVE_ROT, POSITION_SYNC):
            eid, _ = rvi(d, 0); plain.setdefault(eid, []).append(pid)
        elif pid == SET_PASSENGERS:
            v, j = rvi(d, 0); n, j = rvi(d, j); ps = []
            for _ in range(n):
                p, j = rvi(d, j); ps.append(p)
            rides.append((v, ps))
    orig(self, pid, d)


javabot.Client.on_packet = on_packet
a = join(NAME)
ok = True
ok &= expect('minecraft:minecart_improvements' in features, f'the client is told of the experiment: {features}')
ok &= expect(any(i == 'minecart_improvements' for _, i in packs), f'and of its built-in pack: {packs}')
rcon.cmd(f'op {NAME}')
rcon.cmd(f'gamemode creative {NAME}')
rcon.cmd('gamerule spawn_mobs false')
rcon.cmd(f'tp {NAME} {X + 4.5} {Y} {Z + 6.5}')
a.pump(2.0)
rcon.cmd('kill @e[type=!player]')
rcon.cmd(f'fill {X - 2} {Y} {Z - 8} {X + 50} {Y + 6} {Z + 14} air')
rcon.cmd(f'fill {X - 2} {Y - 1} {Z - 8} {X + 50} {Y - 1} {Z + 14} grass_block')
rcon.cmd('kill @e[type=item]')
a.pump(0.5)


def nums(t):
    t = t.split('entity data: ', 1)[-1]
    return [float(v) for v in re.findall(r'-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?', t)]


def near(p, q, eps):
    return len(p) >= 3 and all(abs(p[i] - q[i]) <= eps for i in range(3))


def summon(tag, x, y, z, motion):
    """A cart summoned with a speed: its id."""
    old = set(born)
    rcon.cmd(f'summon minecart {x} {y} {z} {{Tags:["{tag}"],Motion:[{motion}d,0.0d,0.0d]}}')
    a.pump(0.4)
    new = [e for e in born if e not in old]
    return new[0] if new else -1


def pos(tag):
    return nums(rcon.cmd(f'data get entity @e[tag={tag},limit=1] Pos'))


def joined(cart):
    """Every way after the first starts no further on than one tick's roll from the last."""
    w = ways.get(cart, [])
    return all(near(p[-1][0], q[0][0], 2.1) for p, q in zip(w, w[1:]))


kept = {}

# ---- A slow cart along flat rails, then round a curve.
rcon.cmd(f'fill {X} {Y} {Z} {X + 5} {Y} {Z} rail[shape=east_west]')
rcon.cmd(f'setblock {X + 6} {Y} {Z} rail[shape=north_west]')
rcon.cmd(f'fill {X + 6} {Y} {Z - 7} {X + 6} {Y} {Z - 1} rail[shape=north_south]')
a.pump(0.3)
cart = summon('slow', X + 1.5, Y, Z + 0.5, 0.35)
a.pump(9.0)
w, at = ways.get(cart, []), pos('slow')
ok &= expect(len(w) > 10 and not any(len(s) != 5 for way in w for s in way), f'a rolling cart is sent as the way it takes: {len(w)} ways')
ok &= expect(not plain.get(cart), f'and never as plain moves: {plain.get(cart)}')
ok &= expect(joined(cart), 'the ways join up')
ok &= expect(w and near(w[-1][-1][0], at, 1e-3), f'the last way ends where the cart is: {w[-1][-1][0] if w else None} {at}')
ok &= expect(any(near(s[0], [X + 6.5, Y + 0.1, Z + 0.5], 0.51) for way in w for s in way), 'it goes round the curve')
yaws = {s[2] for way in w for s in way}
ok &= expect(len(yaws) >= 2, f'and turns with it: {sorted(yaws)}')
kept['slow'] = w
rcon.cmd('kill @e[type=minecart]'); a.pump(0.3)

# ---- A fast cart: several rails a tick.
rcon.cmd('gamerule max_minecart_speed 40')
rcon.cmd(f'fill {X} {Y - 1} {Z + 4} {X + 19} {Y - 1} {Z + 4} redstone_block')
rcon.cmd(f'fill {X} {Y} {Z + 4} {X + 19} {Y} {Z + 4} powered_rail[shape=east_west,powered=true]')
rcon.cmd(f'fill {X + 20} {Y} {Z + 4} {X + 48} {Y} {Z + 4} rail[shape=east_west]')
rcon.cmd(f'setblock {X + 49} {Y} {Z + 4} stone')
a.pump(0.3)
rcon.cmd(f'tp {NAME} {X + 24.5} {Y} {Z + 10.5}'); a.pump(1.0)
cart = summon('fast', X + 1.5, Y, Z + 4.5, 0.1)
a.pump(7.0)
w, at = ways.get(cart, []), pos('fast')
longest = max((len(way) for way in w), default=0)
ok &= expect(longest >= 5, f'a fast cart\'s way has a stop for every rail: up to {longest}')
ok &= expect(not plain.get(cart) and joined(cart), 'still no plain moves, and no gaps')
ok &= expect(w and near(w[-1][-1][0], at, 1e-3), f'the last way ends where the cart is: {w[-1][-1][0] if w else None} {at}')
kept['fast'] = w
rcon.cmd('gamerule max_minecart_speed 8')
rcon.cmd(f'tp {NAME} {X + 2.5} {Y} {Z + 6.5}'); a.pump(1.0)
rcon.cmd('kill @e[type=minecart]'); a.pump(0.3)

# ---- A rider.
rcon.cmd(f'fill {X} {Y} {Z + 8} {X + 20} {Y} {Z + 8} rail[shape=east_west]')
cart = summon('ride', X + 3.5, Y, Z + 8.5, 0.0)
a.move(X + 2.5, Y, Z + 7.5); a.pump(0.3)
a.send(SB_INTERACT, vi(cart) + vi(0) + b'\x00' + b'\x00'); a.pump(0.6)
ok &= expect((cart, [a.id]) in rides, f'the player gets in: {rides}')
a.look(-90.0, 0.0); a.send(13); a.pump(0.2)
a.send(SB_PLAYER_INPUT, bytes([0x01])); a.send(13); a.pump(3.0)
a.send(SB_PLAYER_INPUT, bytes([0x00])); a.send(13); a.pump(0.4)
at = pos('ride')
ok &= expect(len(at) == 3 and at[0] > X + 4 and len(ways.get(cart, [])) > 5, f'the forward key rolls the cart: {at}, {len(ways.get(cart, []))} ways')
a.sneak(True); a.send(13); a.pump(0.5); a.sneak(False); a.send(13); a.pump(0.3)
ok &= expect(rides[-1] == (cart, []), f'sneaking gets the player out: {rides[-1]}')
rcon.cmd('kill @e[type=minecart]'); a.pump(0.3)

# ---- A cart placed on a slope.
# (With a block at its foot, or it would roll down and off at once.)
rcon.cmd(f'setblock {X + 3} {Y} {Z + 12} stone')
rcon.cmd(f'setblock {X + 1} {Y} {Z + 12} stone')
rcon.cmd(f'setblock {X + 2} {Y} {Z + 12} rail[shape=ascending_east]')
a.move(X + 1.5, Y, Z + 10.5); a.pump(0.3)
a.creative(36, 'minecart', 1); a.pump(0.2)
old = set(born)
a.use_on(X + 2, Y, Z + 12, 1); a.pump(0.6)
new = [e for e in born if e not in old]
rot = nums(rcon.cmd('data get entity @e[type=minecart,limit=1] Rotation'))
ok &= expect(len(new) == 1 and abs(born[new[0]][0] - (X + 2.5)) < 0.6 and len(rot) == 2 and abs(abs(rot[1]) - 45.0) < 0.1, f'a cart placed on a slope leans into it: {[born[e] for e in new]} {rot}')
n = len(born)
a.creative(36, 'minecart', 1); a.pump(0.2)
a.use_on(X + 2, Y, Z + 12, 1); a.pump(0.6)
ok &= expect(len(born) == n, 'and no second cart goes where one stands')

rcon.cmd('kill @e[type=minecart]')
rcon.cmd(f'fill {X - 2} {Y} {Z - 8} {X + 50} {Y + 6} {Z + 14} air')
rcon.cmd(f'fill {X - 2} {Y - 1} {Z - 8} {X + 50} {Y - 1} {Z + 14} grass_block')
rcon.cmd('kill @e[type=item]')
json.dump(kept, open(f'{OUT}/ways.json', 'w'), indent=0)
print('ALL OK' if ok else 'FAILED')
sys.exit(0 if ok else 1)
