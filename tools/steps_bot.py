#!/usr/bin/env python3
# Scripted Java 26.4.1 test of what other players hear of a player who walks, climbs, wades and
# falls into water, against a creative-mode server on a flat world (Flint, or vanilla for
# comparison). The walker's own client makes its own sounds, so the server must send it none.
#
# The server needs RCON:
#   python3 tools/steps_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
# Vanilla names its sounds by registry id: the names come from its registries report
# (VANILLA_REGISTRIES).
import json, os, socket, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, join

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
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
X, Y, Z = 60, -60, 40
LEN = 6
a, b = join('Walker'), join('Listener')
for rule in ('spawn_mobs', 'natural_health_regeneration', 'advance_time'):
    rcon.cmd(f'gamerule {rule} false')
rcon.cmd(f'forceload add {X} {Z} {X+LEN} {Z}')
rcon.cmd(f'tp Listener {X+3}.5 {Y} {Z+5}.5')


def both(secs):
    for _ in range(max(1, int(secs / 0.05))):
        a.pump(0.025); b.pump(0.025)


def clear():
    rcon.cmd(f'fill {X-1} {Y} {Z-1} {X+LEN+1} {Y+8} {Z+1} air')
    rcon.cmd(f'fill {X-1} {Y-1} {Z-1} {X+LEN+1} {Y-1} {Z+1} grass_block')
    rcon.cmd('kill @e[type=item]')


def heard(path, ground=True, each=0.05):
    """Moves the walker along `path`; what the listener hears of it."""
    x, y, z = path[0]
    rcon.cmd(f'tp Walker {x} {y} {z}')
    both(0.4)
    a.move(x, y, z, ground=ground); both(0.1)
    n, own = len(b.sounds), len(a.sounds)
    for p in path[1:]:
        a.move(*p, ground=ground if not callable(ground) else ground(p)); both(each)
    both(0.3)
    mine = [s for s in a.sounds[own:] if s[1] == PLAYERS]
    global ok
    if mine: ok &= expect(False, f'the walker is sent none of its own sounds: {mine}')
    return [(s[0].replace('minecraft:', ''), s[3], s[4]) for s in b.sounds[n:] if s[1] == PLAYERS]


def walk(y, dx=0.2, n=25):
    return [(X + 0.5 + i * dx, y, Z + 0.5) for i in range(n + 1)]


ok = True


def check(what, got, want):
    """`want` of the (sound, volume, pitch) triples that were heard."""
    global ok
    ok &= expect(want(got), f'{what}: {got}')


def steps(sound, under=None):
    """Two or more steps, each with the block below heard softly when there is `under`."""
    def want(got):
        every = 2 if under else 1
        return len(got) >= 2 * every and len(got) % every == 0 and all(
            g == ((sound, 0.15, 1.0) if i % every == 0 else (under, 0.05, 0.8)) for i, g in enumerate(got))
    return want


def grassy(got):
    # (The dirt around the strip sounds like gravel.)
    return len(got) >= 2 and all(g in (('block.grass.step', 0.15, 1.0), ('block.gravel.step', 0.15, 1.0)) for g in got)


def crystal(got):
    chimes = [g for g in got if g[0] == 'block.amethyst_block.chime']
    return steps('block.amethyst_block.step')([g for g in got if g not in chimes]) and 1 <= len(chimes) <= 2 and abs(chimes[0][1] - 0.184) < 0.0002


def strokes(volume, under=None):
    def want(got):
        swim, rest = [g for g in got if g[0] == 'entity.player.swim'], [g for g in got if g[0] != 'entity.player.swim']
        # (Grass under water may turn to dirt meanwhile, which sounds like gravel.)
        rest = [('block.grass.step', *g[1:]) if g[0] == 'block.gravel.step' else g for g in rest]
        return len(swim) >= 2 and all(abs(g[1] - volume) < 0.0002 for g in swim) and rest == ([under] * len(swim) if under else [])
    return want


def splash(volume):
    # How long the walker hangs in the air first is a matter of a tick.
    return lambda got: len(got) == 1 and got[0][0] == 'entity.player.splash.high_speed' and abs(got[0][1] - volume) < 0.02


silent = lambda got: got == []
both(1)
clear()
check('walking on grass', heard(walk(Y)), grassy)
for floor, sound in (('stone', 'stone'), ('white_wool', 'wool'), ('soul_sand', 'soul_sand')):
    rcon.cmd(f'fill {X-1} {Y-1} {Z-1} {X+LEN+1} {Y-1} {Z+1} {floor}')
    check(f'walking on {floor}', heard(walk(Y)), steps(f'block.{sound}.step'))
rcon.cmd(f'fill {X-1} {Y-1} {Z-1} {X+LEN+1} {Y-1} {Z+1} amethyst_block')
check('walking on amethyst_block', heard(walk(Y)), crystal)
clear()
for top, h, want in (
    ('snow[layers=1]', 0, steps('block.snow.step', 'block.grass.step')),
    ('white_carpet', 0.0625, steps('block.wool.step', 'block.grass.step')),
    ('snow[layers=3]', 0.25, steps('block.snow.step')),
    ('short_grass', 0, grassy),
    ('oak_pressure_plate', 0, grassy),
    ('pink_petals', 0, steps('block.pink_petals.step')),
    ('rail', 0, grassy),
    ('nether_sprouts', 0, lambda got: len(got) >= 4 and all(g == ('block.nether_sprouts.step', 0.15, 1.0) for g in got[::2]) and all(g[1:] == (0.05, 0.8) for g in got[1::2])),
):
    rcon.cmd(f'fill {X-1} {Y} {Z} {X+LEN+1} {Y} {Z} {top}')
    check(f'walking over {top}', heard(walk(Y + h)), want)
clear()
a.sneak(True); both(0.2)
check('sneaking', heard(walk(Y, 0.065, 60)), silent)
a.sneak(False); both(0.2)
check('through the air', heard(walk(Y + 5), ground=False), silent)
rcon.cmd(f'fill {X} {Y} {Z+1} {X} {Y+8} {Z+1} stone')
rcon.cmd(f'fill {X} {Y} {Z} {X} {Y+8} {Z} ladder[facing=north]')
check('up a ladder', heard([(X + 0.5, Y + i * 0.1176, Z + 0.4) for i in range(50)], ground=False), lambda got: len(got) >= 5 and steps('block.ladder.step')(got))
clear()
rcon.cmd(f'fill {X-1} {Y} {Z-1} {X+LEN+1} {Y+3} {Z+1} glass')
rcon.cmd(f'fill {X} {Y} {Z} {X+LEN} {Y} {Z} water')
rcon.cmd(f'fill {X} {Y+1} {Z} {X+LEN} {Y+3} {Z} air')
check('wading', heard(walk(Y, 0.1, 50)), strokes(0.0017, ('block.grass.step', 0.05, 0.8)))
rcon.cmd(f'fill {X} {Y} {Z} {X+LEN} {Y+2} {Z} water')
check('swimming', heard(walk(Y + 1, 0.2, 25), ground=False), strokes(0.0087))
for far, volume in ((1, 0.303), (3, 0.378), (6, 0.466)):
    path = [(X + 0.5, Y + 3 + far - i * 0.5, Z + 0.5) for i in range(int(far / 0.5) + 3)]
    check(f'falling {far} blocks into water', heard(path, ground=False), splash(volume))
rcon.cmd('gamemode survival Walker')
clear()
check('walking on grass in survival', heard(walk(Y)), grassy)
rcon.cmd('gamemode spectator Walker')
check('a spectator', heard(walk(Y)), silent)
rcon.cmd('gamemode creative Walker')
rcon.cmd(f'forceload remove {X} {Z} {X+LEN} {Z}')
print('ALL PASS' if ok else 'SOME FAILED')
sys.exit(0 if ok else 1)
