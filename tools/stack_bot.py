#!/usr/bin/env python3
# Scripted Java 26.4.1 test of riding items, orbs, falling blocks and lit TNT, against a server
# on a flat world (Flint, or vanilla for comparison): what a client is told of a stack when it is
# made, when it comes into sight and when it falls apart, and a player who sits on an item, is
# carried along, gets off, falls with it, lands on a falling block and picks things up from TNT.
# How the stacks themselves move is in tools/parity/entities/passengers.txt and loose_falls.txt.
#
# The server needs RCON:
#   python3 tools/stack_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import os, re, struct, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'parity'))
import javabot
from entity_run import Rcon
from javabot import expect, rvi

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
rcon = Rcon(RPORT, sys.argv[5] if len(sys.argv) > 5 else 'parity')
javabot.setup(HOST, PORT, OUT, {})
SET_PASSENGERS, POSITION_SYNC = 110, 36
NAME, X, Y, Z = 'Stack', 300, -60, 300


class Bot(javabot.Client):
    def __init__(self, name):
        self.rides, self.syncs, self.born = [], [], {}
        super().__init__(name, f'{OUT}/{name}')

    def on_packet(self, pid, d):
        super().on_packet(pid, d)
        if self.state != 'play': return
        if pid == 1:
            eid, j = rvi(d, 0); _, j = rvi(d, j + 16)
            self.born[eid] = struct.unpack('>ddd', d[j:j+24])
        elif pid == SET_PASSENGERS:
            v, j = rvi(d, 0); n, j = rvi(d, j); ps = []
            for _ in range(n):
                p, j = rvi(d, j); ps.append(p)
            self.rides.append((v, ps))
        elif pid == POSITION_SYNC:
            eid, j = rvi(d, 0)
            self.syncs.append(eid)

    def riders(self, v):
        return next((ps for vv, ps in reversed(self.rides) if vv == v), None)

    def gone(self, eid):
        return any(e[0] == 'remove' and eid in e[1] for e in self.events)


ok = True


def check(good, what):
    global ok
    ok &= expect(good, what)


def numbers(cmd):
    return [float(n) for n in re.findall(r'-?\d+\.?\d*(?:E-?\d+)?(?=[dfbs,\]]|$)', rcon.cmd(cmd).split('data: ')[-1])]


def pos(who):
    return numbers(f'data get entity {who} Pos')


def one(tag):
    return f'@e[tag={tag},limit=1]'


def summon(what, dx, dy, dz, data):
    """The ids of what one summon brings, in the order the client is shown them."""
    b.pump(0.1); known = set(b.born)
    rcon.cmd(f'summon {what} {X + dx + 0.5} {Y + dy} {Z + dz + 0.5} {{{data}}}')
    b.pump(0.4)
    return [e for e in b.born if e not in known]


def near(a, c, off=0.02):
    return len(a) == len(c) == 3 and all(abs(p - q) <= off for p, q in zip(a, c))


def wait(cond, secs=3):
    t = time.time()
    while not cond() and time.time() - t < secs: b.pump(0.05)
    return cond()


b, t = Bot(NAME), time.time()
while not (b.pos and b.id):
    b.pump(0.05)
    if time.time() - t > 20: raise SystemExit('could not join')
for c in ('gamerule spawn_mobs false', 'gamerule natural_health_regeneration false', 'kill @e[type=!player]', f'gamemode creative {NAME}', f'tp {NAME} {X}.5 {Y} {Z}.5 0 0'):
    rcon.cmd(c)
b.pump(1.5)
ITEM = 'Item:{id:"minecraft:stick",count:1},PickupDelay:32767'

# A stand that carries an item with TNT on it, and an orb.
ids = summon('armor_stand', 4, 0, 0, f'Tags:["s"],Passengers:[{{id:"minecraft:item",Tags:["i"],{ITEM},Passengers:[{{id:"minecraft:tnt",Tags:["t"],fuse:9999s}}]}},{{id:"minecraft:experience_orb",Tags:["o"],Value:3s}}]')
check(len(ids) == 4, f'a stand, an item, TNT and an orb come into sight: {ids}')
stand, item, tnt, orb = (sorted(ids) + [0] * 4)[:4]
check(b.riders(stand) == [item, orb] and b.riders(item) == [tnt], f'the lists say who sits where: {b.rides[:4]}')

# Out of sight and back: once more, and complete.
rcon.cmd(f'tp {NAME} {X + 700}.5 {Y} {Z}.5'); wait(lambda: b.gone(stand)); b.pump(1)
b.rides.clear(); b.born.clear()
# (Vanilla looks again at who sees what when a player comes into another section.)
for dz in (0, 17, 0):
    rcon.cmd(f'tp {NAME} {X}.5 {Y} {Z + dz}.5 0 0'); b.pump(2)
ids = sorted(b.born)
check(len(ids) == 4, f'the stack comes back into sight: {ids}')
stand, item, tnt, orb = (ids + [0] * 4)[:4]
check(b.riders(stand) == [item, orb] and b.riders(item) == [tnt], f'with its lists: {b.rides[:4]}')

# The stand goes: the others stay, and are put where they are.
b.syncs.clear()
rcon.cmd(f'kill {one("s")}')
check(wait(lambda: b.gone(stand)), 'the stand is gone')
wait(lambda: item in b.syncs)
check(not b.gone(item) and item in b.syncs, f'the item is not, and is put where it is: {b.syncs[:3]}')
check(b.riders(item) == [tnt], 'the TNT still sits on it')
rcon.cmd('kill @e[type=!player]'); b.pump(0.5)

# The player on an item: seated, carried along, off again on top of it.
item = (summon('item', 2, 0, 0, f'Tags:["i"],{ITEM}') + [0])[0]
said = rcon.cmd(f'ride {NAME} mount {one("i")}'); b.pump(0.4)
check(b.riders(item) == [b.id], f'the player sits on the item: {said} {b.riders(item)}')
at = pos(one('i'))
check(near(pos(NAME), [at[0], at[1] + 0.25 - 0.6, at[2]], 1e-4), f'seat: item {at}, player {pos(NAME)}')
rcon.cmd(f'data merge entity {one("i")} {{Motion:[0.4d,0.3d,0.0d]}}'); b.pump(1.5)
to = pos(one('i'))
check(to[0] > at[0] + 1 and near(pos(NAME), [to[0], to[1] - 0.35, to[2]], 1e-4), f'carried along: item {to}, player {pos(NAME)}')
b.sneak(True); b.pump(0.3); b.sneak(False); b.pump(0.3)
check(b.riders(item) == [], f'sneaking gets the player off: {b.riders(item)}')
check(near(pos(NAME), [to[0], to[1] + 0.25, to[2]], 0.3) and near(b.pos[:3], pos(NAME), 0.3), f'on top of it: {pos(NAME)}, client {b.pos[:3]}')
rcon.cmd('kill @e[type=!player]')

# Down 12 blocks on an item: the player is hurt as if it had fallen itself.
rcon.cmd(f'gamemode survival {NAME}')
summon('item', 6, 12, 0, f'Tags:["i"],NoGravity:1b,{ITEM}')
rcon.cmd(f'ride {NAME} mount {one("i")}'); b.pump(0.3)
rcon.cmd(f'data merge entity {one("i")} {{NoGravity:0b}}'); b.pump(2.5)
hp = numbers(f'data get entity {NAME} Health')
check(hp == [11.0], f'12 blocks down on an item cost 9 points: {hp}')
check(pos(one('i'))[1] == -60.0 and 'passed' in rcon.cmd(f'execute as {NAME} on vehicle if entity @s[tag=i]'), 'and the player still sits on it')
rcon.cmd('kill @e[type=!player]'); b.pump(0.3)

# On a falling block that lands: up on the block.
rcon.cmd(f'gamemode creative {NAME}')
summon('falling_block', 9, 8, 0, 'Tags:["f"],BlockState:"minecraft:stone",Time:1,NoGravity:1b')
rcon.cmd(f'ride {NAME} mount {one("f")}'); b.pump(0.3)
rcon.cmd(f'data merge entity {one("f")} {{NoGravity:0b}}'); b.pump(2.5)
check('passed' in rcon.cmd(f'execute if block {X + 9} {Y} {Z} stone'), 'the falling block landed')
check(near(pos(NAME), [X + 9.5, Y + 0.98, Z + 0.5], 0.05) and near(b.pos[:3], pos(NAME), 0.05), f'and the player is on top: {pos(NAME)}, client {b.pos[:3]}')
rcon.cmd(f'setblock {X + 9} {Y} {Z} air')

# From TNT, a player picks up what lies a block away from either.
summon('tnt', 12, 0, 0, 'Tags:["t"],fuse:9999s')
rcon.cmd(f'clear {NAME}'); rcon.cmd(f'ride {NAME} mount {one("t")}'); b.pump(0.3)
got = {}
for d in (1.55, 1.75):
    rcon.cmd(f'summon item {X + 12.5 + d} {Y} {Z + 0.5} {{Item:{{id:"minecraft:apple",count:1}},PickupDelay:0s,Motion:[0.0,0.0,0.0]}}'); b.pump(0.5)
    got[d] = 'passed' not in rcon.cmd('execute if entity @e[type=item]')
    rcon.cmd('kill @e[type=item]')
check(got == {1.55: True, 1.75: False}, f'picks up from around the TNT: {got}')
rcon.cmd(f'ride {NAME} dismount'); rcon.cmd('kill @e[type=!player]')

print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
