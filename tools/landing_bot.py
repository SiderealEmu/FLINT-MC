#!/usr/bin/env python3
# Scripted Java 26.4.1 test of landings against a creative-mode server on a flat world (Flint,
# or vanilla for comparison): one player falls onto different blocks from different heights,
# another stands by. Checked are the harm, the dust (how many crumbs, and where), the sounds the
# other player hears (the faller's own client makes its own), and mobs and an armour stand that
# are dropped.
#
# The server needs RCON:
#   python3 tools/landing_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
# Vanilla names its sounds by registry id: the names come from its registries report
# (VANILLA_REGISTRIES).
import json, os, socket, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join, rvi

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
LEVEL_PARTICLES, ENTITY_EVENT, BLOCK = 49, 35, 1
PLAYERS = 7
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


rcon = Rcon(RPORT, RPASS)
orig = javabot.Client.on_packet


def on_packet(self, pid, d):
    if self.state == 'play' and pid == LEVEL_PARTICLES:
        ty, j = rvi(d, 0)
        if ty == BLOCK:
            _, j = rvi(d, j)
            j += 2
            x, y, z = struct.unpack('>ddd', d[j:j+24]); spread = struct.unpack('>fff', d[j+24:j+36]); speed = struct.unpack('>f', d[j+36:j+40])[0]
            count, _ = rvi(d, j + 48)
            self.events.append(('dust', count, (round(x, 3), round(y, 3), round(z, 3)), spread, round(speed, 3)))
    elif self.state == 'play' and pid == ENTITY_EVENT:
        eid, ev = struct.unpack('>ib', d[:5])
        self.events.append(('entity_event', eid, ev))
    orig(self, pid, d)


javabot.Client.on_packet = on_packet
X, Y, Z = 40, -60, 40
a, b = join('Faller'), join('Watcher')
for rule in ('spawn_mobs', 'natural_health_regeneration', 'advance_time'):
    rcon.cmd(f'gamerule {rule} false')
rcon.cmd(f'forceload add {X} {Z}')
rcon.cmd(f'fill {X-6} {Y} {Z-6} {X+6} {Y+3} {Z+6} air')
rcon.cmd(f'tp Watcher {X-3}.5 {Y} {Z}.5')
rcon.cmd(f'tp Faller {X}.5 {Y} {Z+3}.5')
rcon.cmd('gamemode survival Faller')


def both(secs):
    for _ in range(max(1, int(secs / 0.05))):
        a.pump(0.025); b.pump(0.025)


both(4)  # the seconds after joining when nothing hurts


def fall(top, far, x=0.5):
    """Lands `top` over the floor after a fall of `far` blocks: (harm, dust, sounds)."""
    rcon.cmd('effect give Faller instant_health 1 5 true')
    both(0.7)
    y = Y + top + far
    rcon.cmd(f'tp Faller {X+x} {y} {Z}.5')
    both(0.4)
    since, others, heard, own = len(a.events), len(b.events), len(b.sounds), len(a.sounds)
    left = far
    while left > 1:
        left -= 1
        a.move(X + x, Y + top + left, Z + 0.5, ground=False)
        both(0.05)
    a.move(X + x, Y + top, Z + 0.5, ground=True)
    both(0.4)
    hp = [e[1] for e in a.events[since:] if e[0] == 'health']
    dust = [e for e in b.events[others:] if e[0] == 'dust']
    mine = [e for e in a.events[since:] if e[0] == 'dust']
    sounds = [s for s in b.sounds[heard:] if s[1] == PLAYERS and 'hurt' not in s[0]]
    drops = any(e[0] == 'entity_event' and e[2] == 54 for e in b.events[others:])
    if mine != dust: print('  the faller saw other dust:', mine, dust)
    if any('fall' in s[0] for s in a.sounds[own:]): print('  the faller was sent a landing sound')
    return (20 - hp[-1] if hp else 0, [d[1:3] for d in dust], [s[0].replace('minecraft:', '') + (f' {s[3]:g} {s[4]:g}' if s[0].startswith('minecraft:block') else '') for s in sounds], drops)


SMALL, BIG = 'entity.player.small_fall', 'entity.player.big_fall'
STONE = 'block.stone.fall 0.5 0.75'
mid = lambda top: (X + 0.5, round(Y + top, 3), Z + 0.5)
CASES = [
    ('stone', 1, 3, 0.5, 0, [], []),
    ('stone', 1, 4, 0.5, 1, [(40, mid(1))], [SMALL, STONE]),
    ('stone', 1, 8, 0.5, 5, [(80, mid(1))], [BIG, STONE]),
    # On the edge: the dust comes from the block's side, the thud from the air beside it.
    ('stone', 1, 5, 1.2, 2, [(50, (X + 1.0, Y + 1, Z + 0.5))], [SMALL]),
    ('hay_block', 1, 13, 0.5, 2, [(130, mid(1))], [SMALL, 'block.grass.fall 0.5 0.75']),
    ('hay_block', 1, 13, 1.2, 2, [(130, (X + 1.0, Y + 1, Z + 0.5))], [SMALL]),
    ('slime_block', 1, 6, 0.5, 0, [(60, mid(1))], []),
    ('honey_block', 0.9375, 8.5, 0.5, 1, [(80, mid(0.9375))], ['block.honey_block.slide 1 1', SMALL, 'block.honey_block.fall 0.5 0.75', 'block.honey_block.fall 0.5 0.75']),
    ('pointed_dripstone[vertical_direction=up]', 0.6875, 2, 0.5, 3, [], [SMALL, 'block.pointed_dripstone.fall 0.5 0.75']),
    ('icicle[vertical_direction=up]', 0.6875, 2, 0.5, 3, [], None),
]
ok = True
for block, top, far, x, harm, dust, sounds in CASES:
    rcon.cmd(f'fill {X-1} {Y} {Z-1} {X+1} {Y} {Z+1} air')
    rcon.cmd(f'setblock {X} {Y} {Z} {block}')
    both(0.2)
    got = fall(top, far, x)
    ok &= expect(abs(got[0] - harm) < 0.01 and got[1] == dust and (sounds is None or got[2] == sounds) and got[3] == (block == 'honey_block'), f'{far} blocks onto {block} at {x}: {got}')

rcon.cmd(f'setblock {X} {Y} {Z} stone')
rcon.cmd('gamemode creative Faller')
got = fall(1, 8)
ok &= expect(got[0] == 0 and got[1] == [(80, mid(1))] and got[2] == [], f'in creative only the dust: {got}')
rcon.cmd('gamemode survival Faller')

# A push upwards ends a fall.
rcon.cmd('effect give Faller instant_health 1 5 true')
rcon.cmd(f'tp Faller {X}.5 {Y+13} {Z}.5')
both(0.5)
n = len(a.events)
for y in [12, 11, 10, 9, 8, 7, 6, 5, 4, 4.1, 3, 2]:
    a.move(X + 0.5, Y + y, Z + 0.5, ground=False); both(0.05)
a.move(X + 0.5, Y + 1, Z + 0.5, ground=True); both(0.4)
hurt = [e for e in a.events[n:] if e[0] == 'health' and e[1] < 20]
ok &= expect(not hurt, f'a push upwards ends a fall: {hurt}')

rcon.cmd(f'tp Faller {X}.5 {Y} {Z+4}.5')
for mob, far, dusty in [('cow', 3, False), ('cow', 5, True), ('armor_stand', 5, True), ('chicken', 5, True), ('iron_golem', 5, True), ('bat', 5, False)]:
    n = len(b.events)
    rcon.cmd(f'summon {mob} {X}.5 {Y+1+far} {Z}.5')
    both(4 if mob == 'chicken' else 1.5)
    dust = [e[1:3] for e in b.events[n:] if e[0] == 'dust']
    ok &= expect(dust[:1] == ([(50, mid(1))] if dusty else []), f'{mob} dropped {far} blocks: {dust}')
    rcon.cmd(f'kill @e[type={mob}]')
    rcon.cmd('kill @e[type=item]')
    both(1.2)
rcon.cmd(f'forceload remove {X} {Z}')
print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
