#!/usr/bin/env python3
# Scripted Java 26.4.1 test of redstone ore lighting up under a player on a flat world
# (Flint, or vanilla for comparison): stepping onto it lights it, a sneaking step does not;
# starting to dig it (survival) lights it; a click lights it, and then flint and steel is
# not used (no fire on top, no wear) while a block in hand is still placed.
#
# The server needs RCON (the bot sets up blocks and reads them through it):
#   python3 tools/ore_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import os, socket, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, vi, pos_long

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
NAME = 'Miner'
UP = 1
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
a = join(NAME)
a.send(54, struct.pack('>h', 0))
rcon.cmd(f'clear {NAME}')
rcon.cmd(f'op {NAME}')
rcon.cmd(f'gamemode survival {NAME}')
rcon.cmd('gamerule random_tick_speed 0')
x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
rcon.cmd(f'fill {x - 6} {y} {z - 6} {x + 6} {y + 4} {z + 6} air')
rcon.cmd(f'fill {x - 6} {y - 1} {z - 6} {x + 6} {y - 1} {z + 6} grass_block')
a.move(x + 0.5, y, z + 0.5); a.pump(0.3)
ok = True


def lit(bx, by, bz):
    return 'passed' in rcon.cmd(f'execute if block {bx} {by} {bz} #minecraft:redstone_ores[lit=true]').lower()


def block(bx, by, bz, name):
    return 'passed' in rcon.cmd(f'execute if block {bx} {by} {bz} {name}').lower()


def ore(bx, bz, name='redstone_ore'):
    rcon.cmd(f'setblock {bx} {y - 1} {bz} {name}'); a.pump(0.2)


def hold(item):
    rcon.cmd(f'item replace entity {NAME} weapon.mainhand with {item}'); a.pump(0.2)


# ---- Steps: a sneaking step onto one does not light it, a plain step does.
ore(x + 2, z)
ore(x + 4, z)
a.sneak(True); a.pump(0.2)
a.move(x + 4.5, y, z + 0.5); a.pump(0.4)
ok &= expect(not lit(x + 4, y - 1, z), 'a sneaking step leaves the ore dark')
a.sneak(False); a.pump(0.2)
a.move(x + 2.5, y, z + 0.5); a.pump(0.4)
ok &= expect(lit(x + 2, y - 1, z), 'stepping onto the ore lights it')
a.move(x + 0.5, y, z + 0.5); a.pump(0.3)

# ---- Starting to dig one lights it.
ore(x + 2, z + 2, 'deepslate_redstone_ore')
a.dig(x + 2, y - 1, z + 2); a.pump(0.4)
a.dig_seq += 1
a.send(41, vi(1) + pos_long(x + 2, y - 1, z + 2) + bytes([UP]) + vi(a.dig_seq)); a.pump(0.2)
ok &= expect(lit(x + 2, y - 1, z + 2), 'starting to dig the ore lights it')
ok &= expect(block(x + 2, y - 1, z + 2, 'deepslate_redstone_ore'), 'and it is still there')

# ---- Clicks: with flint and steel, the ore lights and nothing else happens.
ore(x - 2, z)
hold('flint_and_steel')
a.use_on(x - 2, y - 1, z, UP); a.pump(0.4)
ok &= expect(lit(x - 2, y - 1, z), 'a click with flint and steel lights the ore')
ok &= expect(block(x - 2, y, z, 'air'), 'and sets no fire on top')
dmg = rcon.cmd(f'data get entity {NAME} SelectedItem.components."minecraft:damage"')
ok &= expect('found no elements' in dmg.lower(), f'nor wears the flint and steel: {dmg}')

# ---- A click with a block in hand lights the ore and still places the block.
ore(x - 2, z + 2)
hold('stone')
a.use_on(x - 2, y - 1, z + 2, UP); a.pump(0.4)
ok &= expect(lit(x - 2, y - 1, z + 2), 'a click with stone in hand lights the ore')
ok &= expect(block(x - 2, y, z + 2, 'stone'), 'and the stone is placed on top')

# ---- An empty hand lights it too.
ore(x - 2, z - 2)
hold('air')
a.use_on(x - 2, y - 1, z - 2, UP); a.pump(0.4)
ok &= expect(lit(x - 2, y - 1, z - 2), 'a click with an empty hand lights the ore')

rcon.cmd('gamerule random_tick_speed 3')
rcon.cmd(f'fill {x - 6} {y} {z - 6} {x + 6} {y + 4} {z + 6} air')
rcon.cmd(f'fill {x - 6} {y - 1} {z - 6} {x + 6} {y - 1} {z + 6} grass_block')
rcon.cmd(f'gamemode creative {NAME}')
print('RESULT', 'ok' if ok else 'FAILED')
sys.exit(0 if ok else 1)
