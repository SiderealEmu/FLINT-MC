#!/usr/bin/env python3
# Scripted Java 26.4.1 test of the world border for players, against a creative-mode server on a
# flat world (Flint, or vanilla for comparison): the border each dimension tells its players,
# what they cannot build, hit or click outside it, the bed, boat, bobber and ender pearl that
# meet it, the harm it does, and the world spawn that moves inside. What it does to everything
# else is in tools/parity/entities/border.txt.
#
# The server needs RCON:
#   python3 tools/border_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
import os, re, struct, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'parity'))
import javabot
from entity_run import Rcon
from javabot import expect, rvi, unpos, vi

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
rcon = Rcon(RPORT, sys.argv[5] if len(sys.argv) > 5 else 'parity')
javabot.setup(HOST, PORT, OUT, {})
INIT, CENTER, LERP, SIZE, SPAWN = 45, 91, 92, 93, 100
CX, CZ, WIDTH = 6000, 48, 60.5      # the far edge in x: 6030.25
EDGE, Y, Z = CX + WIDTH / 2, -60, 40


class Bot(javabot.Client):
    def __init__(self, name):
        self.border, self.spawns, self.pushes = [], [], []
        super().__init__(name, f'{OUT}/{name}')

    def on_packet(self, pid, d):
        super().on_packet(pid, d)
        if self.state != 'play': return
        if pid == INIT:
            x, z, old, new = struct.unpack('>dddd', d[:32]); vals, j = [], 32
            for _ in range(4):
                v, j = rvi(d, j); vals.append(v)
            self.border.append(('init', x, z, old, new, *vals))
        elif pid == CENTER: self.border.append(('center', *struct.unpack('>dd', d[:16])))
        elif pid == SIZE: self.border.append(('size', *struct.unpack('>d', d[:8])))
        elif pid == LERP: self.border.append(('lerp', *struct.unpack('>dd', d[:16]), rvi(d, 16)[0]))
        elif pid == SPAWN:
            n, j = rvi(d, 0); self.spawns.append((d[j:j+n].decode(), unpos(struct.unpack('>q', d[j+n:j+n+8])[0])))

    def told(self):
        """The border packets since the last call."""
        self.pump(0.3); got, self.border = self.border, []
        return got


def join(name):
    b, t = Bot(name), time.time()
    while not (b.pos and b.id):
        b.pump(0.05)
        if time.time() - t > 20: raise SystemExit(f'{name} could not join')
    b.pump(0.5)
    return b


ok = True


def check(good, what):
    global ok
    ok &= expect(good, what)


def number(cmd):
    m = re.search(r'data: (-?[\d.]+)', rcon.cmd(cmd))
    return float(m[1]) if m else None


def there(x, z, block, y=Y):
    return 'passed' in rcon.cmd(f'execute if block {x} {y} {z} {block}')


def tp(x, z, yaw=-90, pitch=0, y=Y):
    rcon.cmd(f'tp Border {x} {y} {z} {yaw} {pitch}'); b.pump(0.3); b.look(yaw, pitch); b.pump(0.1)


def give(item):
    rcon.cmd(f'item replace entity Border weapon.mainhand with {item}'); b.pump(0.15)


rcon.cmd('worldborder set 59999968'); rcon.cmd('worldborder center 0.0 0.0')
for rule in ('spawn_mobs', 'natural_health_regeneration', 'advance_time'):
    rcon.cmd(f'gamerule {rule} false')
rcon.cmd('gamerule respawn_radius 0'); rcon.cmd('difficulty peaceful')
print('what a player is told')
b = join('Border')
got = b.told(); check(got == [('init', 0.0, 0.0, 59999968.0, 59999968.0, 0, 29999984, 5, 300)], f'on joining: {got}')
rcon.cmd(f'worldborder center {CX}.0 {CZ}.0'); rcon.cmd(f'worldborder set {WIDTH}')
got = b.told(); check(got == [('center', CX, CZ), ('size', WIDTH)], f'a border moved and set: {got}')
rcon.cmd('execute in the_nether run worldborder set 200'); rcon.cmd('execute in the_end run worldborder center 100.0 0.0')
got = b.told(); check(got == [], f"nothing of the other dimensions' borders: {got}")
rcon.cmd('execute in the_nether run tp Border 0 90 0'); b.pump(1.0)
got = b.told(); check(got == [('init', 0.0, 0.0, 200.0, 200.0, 0, 29999984, 5, 300)], f'the border of the Nether on coming there: {got}')
rcon.cmd('execute in the_nether run worldborder set 100 3')
got = b.told(); check(len(got) == 1 and got[0][:3] == ('lerp', 200.0, 100.0), f'and when it shrinks: {got}')
rcon.cmd('execute in the_end run tp Border 100 90 0'); b.pump(1.0)
got = b.told(); check(got == [('init', 100.0, 0.0, 59999968.0, 59999968.0, 0, 29999984, 5, 300)], f'the border of the End: {got}')
rcon.cmd('execute in the_nether run worldborder set 59999968'); rcon.cmd('execute in the_end run worldborder center 0.0 0.0')
rcon.cmd(f'execute in overworld run tp Border {EDGE - 4} {Y} {Z}.5 -90 0'); b.pump(1.5)
got = b.told(); check(got[-1:] == [('init', CX, CZ, WIDTH, WIDTH, 0, 29999984, 5, 300)], f'and back: {got}')

print('building at the edge')
rcon.cmd('kill @e[type=!player]')
rcon.cmd(f'fill 6020 {Y} {Z-8} 6036 {Y+4} {Z+8} air')
tp(6028.5, Z + 0.5, pitch=60)
rcon.cmd(f'setblock 6030 {Y} {Z} stone'); rcon.cmd(f'setblock 6031 {Y} {Z} stone')
b.dig(6030, Y, Z); b.dig(6031, Y, Z); b.pump(0.3)
check(there(6030, Z, 'air') and there(6031, Z, 'stone'), 'the block inside breaks, the one outside does not')
rcon.cmd(f'setblock 6031 {Y} {Z} air')
give('stone 64')
b.use_on(6030, Y - 1, Z + 1); b.use_on(6031, Y - 1, Z + 1); b.pump(0.3)
check(there(6030, Z + 1, 'stone') and there(6031, Z + 1, 'air'), 'a block goes down inside, not outside')
give('red_bed'); b.look(-90, 60); b.pump(0.1)
b.use_on(6030, Y - 1, Z); b.pump(0.3); check(there(6030, Z, 'air'), 'no bed with its head outside')
give('red_bed'); b.use_on(6029, Y - 1, Z); b.pump(0.3); check(there(6030, Z, 'red_bed'), 'a bed that ends at the edge')
rcon.cmd(f'fill 6020 {Y} {Z-8} 6036 {Y+4} {Z+8} air'); rcon.cmd('kill @e[type=item]')

print('hitting and clicking')
for x, inside in ((6029.5, True), (6031.5, False)):
    rcon.cmd(f'summon sheep {x} {Y} {Z}.5 {{NoAI:1b,Tags:["wool"]}}'); b.pump(0.4)
    eid = [e[1] for e in b.events if e[0] == 'add_entity'][-1]
    b.look_at(x, Y + 0.7, Z + 0.5); give('shears')
    b.send(26, vi(eid) + vi(0) + b'\0\0'); b.pump(0.3)
    shorn = '1b' in rcon.cmd('data get entity @e[tag=wool,limit=1] Sheared')
    give('air'); b.send(1, vi(eid)); b.send(46); b.pump(0.3)
    hurt = number('data get entity @e[tag=wool,limit=1] Health') < 8.0
    check(hurt == inside, f'a sheep {"inside" if inside else "outside"} is {"" if hurt else "not "}hurt')
    check(shorn == inside, f'and {"" if shorn else "not "}shorn')
    rcon.cmd('kill @e[type=!player]')

print('a boat, a bobber, a pearl')
tp(6028.6, Z + 0.5, pitch=35); give('oak_boat')
b.use_item(-90, 35); b.pump(0.3); check('No entity' in rcon.cmd('data get entity @e[type=oak_boat,limit=1] Pos'), 'no boat into the wall')
tp(6027.4, Z + 0.5, pitch=50); b.use_item(-90, 50); b.pump(0.3)
check((number('data get entity @e[type=oak_boat,limit=1] Pos[0]') or 0) > 6028, 'a boat beside it')
rcon.cmd('kill @e[type=!player]')
tp(6026.5, Z + 0.5, pitch=-10); give('fishing_rod'); b.use_item(-90, -10)
xs, end = [], time.time() + 1.5
while time.time() < end:
    b.pump(0.03); x = number('data get entity @e[type=fishing_bobber,limit=1] Pos[0]')
    if x: xs.append(x)
check(bool(xs) and max(xs) < EDGE and max(xs) > EDGE - 2 and xs[-1] < max(xs) - 0.2, f'the bobber turns back at {max(xs or [0]):.2f} and ends at {(xs or [0])[-1]:.2f}')
b.use_item(-90, -10); b.pump(0.2)
tp(6024.5, Z + 0.5, pitch=-10); give('ender_pearl'); b.use_item(-90, -10); b.pump(1.5)
check(EDGE - 1.5 < b.pos[0] < EDGE, f'an ender pearl takes its thrower as far as the edge: {b.pos[0]:.3f}')
rcon.cmd('kill @e[type=!player]')

print('harm')
rcon.cmd('difficulty normal')


def harm(x, secs=2.2):
    rcon.cmd('effect give Border instant_health 1 10 true'); rcon.cmd('gamemode creative Border'); tp(x, Z + 0.5); rcon.cmd('gamemode survival Border')
    b.pump(0.3); b.events.clear(); b.pump(secs)
    hits = [e[1] for e in b.events if e[0] == 'health']
    return [round(a, 2) for a in hits]


rcon.cmd('execute as Border run attribute @s max_health base set 20')
got = harm(EDGE + 4.5); check(got == [], f'none within five blocks of it: {got}')
got = harm(EDGE + 8); check(len(got) >= 3 and got[0] - got[1] == 1, f'one a hit eight blocks off: {got}')
got = harm(EDGE + 25, 1.3); check(len(got) >= 2 and got[0] - got[1] == 4, f'four a hit 25 blocks off: {got}')
rcon.cmd('worldborder damage amount 0'); got = harm(EDGE + 25, 1.2); check(got == [], f'none when it does no harm: {got}')
rcon.cmd('worldborder damage amount 0.2')

print('the world spawn moves inside')
rcon.cmd('gamemode survival Border'); rcon.cmd('kill Border'); b.pump(0.5); b.send(12, vi(0)); b.pump(1.5)
check([round(v, 2) for v in b.pos] == [CX + 0.5, Y, CZ + 0.5], f'the dead come back at {b.pos}')
other = join('Late')
check(other.spawns[:1] == [('minecraft:overworld', (CX, Y, CZ))], f'compasses point to {other.spawns[:1]}')
check(abs(other.pos[0]) <= 1.5 and abs(other.pos[2]) <= 1.5, f'but who comes for the first time starts at the old spawn: {other.pos}')

rcon.cmd('worldborder set 59999968'); rcon.cmd('worldborder center 0.0 0.0')
rcon.cmd('gamerule respawn_radius 10'); rcon.cmd('gamemode creative Border')
print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
