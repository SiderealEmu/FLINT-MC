#!/usr/bin/env python3
# Scripted Java 26.4.1 test of what the blocks on a player's way do to them, against a flat world
# (Flint, or vanilla for comparison). Sixteen players at a time fall, run and hang where they are
# told, one move a tick; after each tick the server is asked how far each has fallen, how it
# moves, where it has got to, how healthy, how cold it is, whether it burns, and what became of the blocks.
#
# The server needs RCON, and nobody else on it (the bot slows the ticks down):
#   python3 tools/through_bot.py <host> <port> <out-dir> <rcon-port> [rcon-password]
# writes <out-dir>/through.txt and compares it with what vanilla answered
# (tools/parity/player_ways.txt).
import os, re, select, socket, struct, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot

HOST, PORT, OUT, RPORT = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
RPASS = sys.argv[5] if len(sys.argv) > 5 else 'parity'
ONLY = sys.argv[6] if len(sys.argv) > 6 else ''
PLAYERS, RATE = 16, 10
Y = -60
ABILITIES, COMMAND = 40, 12
javabot.setup(HOST, PORT, OUT, {})


class Rcon:
    def __init__(self, port, password):
        self.s = socket.create_connection((HOST, port)); self.id = 0
        self.s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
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


# ---------- what they do ----------

SCENES = []


def scene(name, blocks, path, mode='survival', effects=(), watch=(), fly=False, cmds=()):
    """`blocks`: (x, y, z, block) or (x, y, z, x2, y2, z2, block), from the lane's corner.
    `path`: where the client is tick by tick, (x, y, z, on the ground), or None: it says nothing."""
    SCENES.append(dict(name=name, blocks=blocks, path=path, mode=mode, effects=effects, watch=watch, fly=fly, cmds=cmds))


def falling(h, x=0.5, z=0.5, floor=0.0, rest=4):
    y, v, p = h, 0.0, [(x, h, z, False)]
    while y > floor:
        v = (v - 0.08) * 0.98
        y = max(floor, y + v)
        p.append((x, y, z, y == floor))
    return p + [(x, floor, z, True)] * rest


def running(x0, x1, step, y=0.0, z=0.5, ground=True, rest=3):
    p, x = [(x0, y, z, ground)] * 2, x0
    while x < x1:
        x = min(x1, x + step)
        p.append((x, y, z, ground))
    return p + [(x1, y, z, ground)] * rest


WALL = (0, 4, 1, 'stone')
CATCHERS = [('nothing', []), ('cobweb', [(0, 4, 0, 'cobweb')]), ('berries', [(0, 4, 0, 'sweet_berry_bush[age=3]')]), ('young berries', [(0, 4, 0, 'sweet_berry_bush[age=0]')]),
            ('ladder', [WALL, (0, 4, 0, 'ladder[facing=north]')]), ('vine', [WALL, (0, 4, 0, 'vine[south=true]')]), ('twisting vines', [(0, 0, 0, 0, 3, 0, 'twisting_vines_plant'), (0, 4, 0, 'twisting_vines')]),
            ('scaffolding', [(0, 0, 0, 0, 4, 0, 'scaffolding[distance=0]')]), ('powder snow', [(0, 4, 0, 'powder_snow')]), ('a string', [(0, 4, 0, 'tripwire')]),
            ('a portal', [(-1, 0, 0, 2, 4, 0, 'obsidian'), (0, 1, 0, 1, 3, 0, 'nether_portal[axis=x]')]), ('a torch', [(0, 3, 0, 'stone'), (0, 4, 0, 'torch')])]
for name, blocks in CATCHERS:
    if name in ('a portal', 'a torch', 'twisting vines'):
        # What stands under them is not theirs to fall through: only the side is.
        continue
    for h in (6.0, 9.0, 14.0, 23.0):
        scene(f'falls {h:g} through {name}', blocks, falling(h))
    scene(f'falls past {name}', blocks, falling(14.0, x=1.25))
    scene(f'falls half past {name}', blocks, falling(14.0, x=1.05))
for h in (4.0, 9.0, 23.0):
    pool = [(-1, 0, -1, 1, 0, 1, 'glass')]
    scene(f'falls {h:g} into a puddle', pool + [(0, 0, 0, 'water')], falling(h))
    scene(f'falls {h:g} into lava', pool + [(0, 0, 0, 'lava')], falling(h)[:-3], effects=('fire_resistance',))
    scene(f'falls {h:g} on honey', [(0, 0, 0, 'honey_block')], falling(h, floor=0.9375))
    scene(f'falls {h:g} on slime', [(0, 0, 0, 'slime_block')], falling(h, floor=1.0))
    scene(f'falls {h:g} on hay', [(0, 0, 0, 'hay_block')], falling(h, floor=1.0))
    scene(f'falls {h:g} in slow motion', [], falling(h), effects=('slow_falling',))
    scene(f'falls {h:g} with levitation', [], falling(h), effects=('levitation',))
    scene(f'falls {h:g} in creative', [(0, 4, 0, 'cobweb')], falling(h), mode='creative')
    scene(f'flies down {h:g}', [(0, 2, 0, 'cobweb')], [(0.5, h - 0.45 * i, 0.5, False) for i in range(int(h / 0.45))] + [(0.5, 0.0, 0.5, True)] * 3, mode='creative', fly=True)

THIN = [('a string', 'tripwire', 'tripwire[powered=true]'), ('a plate', 'oak_pressure_plate', 'oak_pressure_plate[powered=true]'), ('a cobweb', 'cobweb', ''), ('berries', 'sweet_berry_bush[age=3]', ''),
        ('a cactus', 'cactus', ''), ('a campfire', 'campfire', ''), ('a soul campfire', 'soul_campfire', ''), ('a rose', 'wither_rose', ''), ('powder snow', 'powder_snow', ''), ('a leaf', 'big_dripleaf', 'big_dripleaf[tilt=unstable]')]
for name, block, after in THIN:
    under = [(3, -1, 0, 'sand')] if block == 'cactus' else [(3, -1, 0, 'dirt')] if 'rose' in block or 'berry' in block or 'leaf' in block else []
    watch = [(3, 0, 0, after)] if after else []
    for step in (0.2, 0.9, 2.4):
        scene(f'runs {step:g} a tick through {name}', under + [(3, 0, 0, block)], running(0.5, 6.5, step), watch=watch)
    scene(f'stands in {name}', under + [(3, 0, 0, block)], [(3.5, 0.0, 0.5, True)] * 12, watch=watch)
    scene(f'is quiet in {name}', under + [(3, 0, 0, block)], [(3.5, 0.0, 0.5, True)] + [None] * 14, watch=watch)
    scene(f'touches {name}', under + [(3, 0, 0, block)], [(2.75, 0.0, 0.5, True), (2.72, 0.0, 0.5, True)] * 6, watch=watch)
    scene(f'hangs in {name}', [(3, 1, 0, 3, 3, 0, 'cobweb')] if block == 'cobweb' else [(3, 2, 0, 'stone'), (3, 3, 0, block)], [(3.5, 3.4 - 0.01 * i, 0.5, False) for i in range(10)])

for block in ('stone', 'soul_sand', 'honey_block', 'slime_block', 'packed_ice', 'blue_ice', 'magma_block'):
    top = {'soul_sand': -0.125, 'honey_block': -0.0625}.get(block, 0.0)
    floor = [(-2, -1, -2, 6, -1, 2, block)]
    scene(f'is hit on {block}', floor, [(0.5, top, 0.5, True)] * 12, cmds={3: 'damage {me} 1 mob_attack at {-3} {0y} {0.5z}'})
    scene(f'is hit walking on {block}', floor, running(-1.5, 4.5, 0.4, y=top), cmds={5: 'damage {me} 1 mob_attack at {-3} {0y} {0.5z}'})
    scene(f'stands beside {block}', [(1, -1, 0, block)], [(0.75, top if top == 0.0 else 0.0, 0.5, True)] * 8)
    scene(f'stands on the edge of {block}', [(1, 0, 0, block)], [(0.72, 1.0 + top, 0.5, True)] * 8)

for down in ('true', 'false'):
    column = [(-1, 0, -1, 1, 5, 1, 'glass'), (0, -1, 0, 'magma_block' if down == 'true' else 'soul_sand'), (0, 0, 0, 0, 5, 0, 'water')]
    word = 'down' if down == 'true' else 'up'
    scene(f'floats in bubbles going {word}', column, [(0.5, 3.0, 0.5, False)] * 30)
    scene(f'floats at the top of bubbles going {word}', column, [(0.5, 5.2, 0.5, False)] * 30)
    scene(f'falls into bubbles going {word}', column, falling(14.0, floor=0.0)[:-3])
stream = [(-1, 0, -1, 8, 1, 1, 'glass'), (0, 0, 0, 7, 1, 0, 'air'), (0, 0, 0, 'water')]
scene('stands in a stream', stream, [(3.5, 0.0, 0.5, True)] * 20)
scene('wades up a stream', stream, running(6.5, 0.5, 0.1)[:20])
scene('is quiet in a stream', stream, [(3.5, 0.0, 0.5, True)] + [None] * 20)
scene('stands across a stream', [(-1, 0, -2, 8, 1, 2, 'glass'), (0, 0, -1, 7, 1, 1, 'air'), (0, 0, 0, 'water')], [(3.1, 0.0, 0.9, True)] * 20)
hot = [(-1, 0, -1, 8, 1, 1, 'glass'), (0, 0, 0, 7, 1, 0, 'air'), (0, 0, 0, 'lava')]
scene('stands in a stream of lava', hot, [(1.5, 0.0, 0.5, True)] * 14, effects=('fire_resistance',))
honey = [(1, 0, 0, 1, 12, 0, 'honey_block')]
scene('slides down honey', honey, [(0.75, 11.5 - 0.12 * i, 0.5, False) for i in range(60)])
scene('falls along honey', honey, falling(12.0, x=0.75))
scene('falls a little off honey', honey, falling(12.0, x=0.65))
scene('hangs on honey and says nothing', honey, [(0.75, 8.0, 0.5, False)] + [None] * 25)
climb = [(0, 0, 1, 0, 12, 1, 'stone'), (0, 0, 0, 0, 12, 0, 'ladder[facing=north]')]
scene('climbs down', climb, [(0.5, 11.5 - 0.15 * i, 0.5, False) for i in range(40)])
scene('climbs up', climb, [(0.5, 1.0 + 0.1176 * i, 0.5, False) for i in range(40)])
scene('falls down a ladder', climb, falling(12.0))
scene('goes out in a cauldron', [(0, 0, 0, 'water_cauldron[level=3]'), (3, 0, 0, 3, 0, 0, 'lava')][:1], [(0.5, 2.0 - 0.25 * i, 0.5, False) for i in range(8)] + [(0.5, 0.25, 0.5, True)] * 4, watch=[(0, 0, 0, 'water_cauldron[level=3]')])
scene('stands in a lava cauldron', [(0, 0, 0, 'lava_cauldron')], [(0.5, 0.25, 0.5, True)] * 14, effects=('fire_resistance',))
scene('jumps beside a cauldron of lava', [(1, 0, 0, 'lava_cauldron')], [(0.65, 0.4, 0.5, False)] * 8, effects=('fire_resistance',))
for i, step in enumerate((0.7, 1.9, 3.1)):
    scene(f'runs {step:g} a tick across four strings', [(x, 0, 0, 'tripwire') for x in (1, 3, 5, 7)], running(-0.5, 9.5, step), watch=[(x, 0, 0, 'tripwire[powered=true]') for x in (1, 3, 5, 7)])
    scene(f'goes {step:g} a tick around strings', [(x, 0, z, 'tripwire') for x in (1, 2, 3) for z in (0, 1, 2)],
          [(0.5, 0.0, 0.5, True)] * 2 + [(0.5 + step * k, 0.0, 0.5 + step * k * 0.7, True) for k in (1, 2)], watch=[(x, 0, z, 'tripwire[powered=true]') for x in (1, 2, 3) for z in (0, 1, 2)])


# ---------- the play ----------

if ONLY:
    SCENES[:] = [s for s in SCENES if re.search(ONLY, s['name'])]
rcon = Rcon(RPORT, RPASS)
for c in ('gamerule spawn_mobs false', 'gamerule natural_health_regeneration false', 'gamerule advance_time false', 'gamerule advance_weather false', 'gamerule random_tick_speed 0',
          'gamerule fire_spread_radius_around_player 0', 'gamerule show_death_messages false', 'gamerule respawn_radius 0', 'time set noon', 'weather clear', 'difficulty peaceful', 'kill @e[type=!player]',
          'difficulty normal', 'forceload add 0 0 255 47', f'tick rate 20'):
    rcon.cmd(c)
NAMES = [f'T{i:02d}' for i in range(PLAYERS)]
bots = [javabot.Client(n, OUT) for n in NAMES]
for b in bots: b.placed = 0  # how often the server put it somewhere
of = {b.sock: b for b in bots}


# While a tick is looked at, whoever was put somewhere keeps the answer to itself: Flint
# takes what clients say when it comes, vanilla at the start of its next tick.
quiet, unsaid = False, []


def pump(secs):
    """Reads what all of them are sent (and keeps none of it)."""
    end = time.time() + secs
    while True:
        ready, _, _ = select.select(list(of), [], [], max(0.0, min(0.005, end - time.time())))
        for sock in ready:
            b = of[sock]
            d = sock.recv(1 << 18)
            if not d: raise SystemExit(f'{b.name} was thrown out')
            b.buf += d
            for pid, data in b.frames():
                put = pid == 74 and b.state == 'play'
                b.placed += put
                if put and quiet: unsaid.append((b, data))
                else: b.on_packet(pid, data)
        if time.time() >= end: return


end = time.time() + 30
while not all(b.state == 'play' and getattr(b, 'id', None) and b.pos for b in bots):
    pump(0.05)
    if time.time() > end: raise SystemExit('not all could join')
pump(3.5)


def now():
    return int(re.search(r'(-?\d+)', rcon.cmd('time query gametime')).group(1))


def after(t):
    """Waits for the tick after `t` to be over."""
    while (n := now()) == t: pump(0)
    return n


def ask(path):
    """The value of `path` for each player."""
    out = rcon.cmd(f'execute as @a run data get entity @s {path}')
    return dict(re.findall(r'(T\d\d) has the following entity data: (\[.*?\]|-?[\d.E-]+)', out))


def number(s):
    return round(float(re.sub('[a-zA-Z]$', '', s)), 5) + 0.0


def corner(i):
    # Lanes 16 apart, with room on every side.
    return 8 + 32 * (i % 8), 8 + 24 * (i // 8)


def play(batch, lines):
    """One lockstep run of up to PLAYERS scenes; False if a tick was missed."""
    global quiet
    ok, quiet = watched(batch, lines), False
    answer()
    return ok


def answer():
    for b, data in unsaid: b.on_packet(74, data)
    unsaid.clear()


def watched(batch, lines):
    global quiet
    rcon.cmd('tick rate 20')
    dead = [b for b in bots if getattr(b, 'health', 20) <= 0]
    for b in dead: b.send(COMMAND, b'\x00')
    if dead: pump(0.5)
    for i, s in enumerate(batch):
        ox, oz = corner(i)
        rcon.cmd(f'gamemode spectator {NAMES[i]}')
        rcon.cmd(f'fill {ox-6} {Y} {oz-6} {ox+12} {Y+30} {oz+6} air')
        rcon.cmd(f'fill {ox-6} {Y-1} {oz-6} {ox+12} {Y-1} {oz+6} stone')
        rcon.cmd(f'effect clear {NAMES[i]}')
        for b in s['blocks']:
            if len(b) == 4: rcon.cmd(f'setblock {ox+b[0]} {Y+b[1]} {oz+b[2]} {b[3]}')
            else: rcon.cmd(f'fill {ox+b[0]} {Y+b[1]} {oz+b[2]} {ox+b[3]} {Y+b[4]} {oz+b[5]} {b[6]}')
        # A pool to begin in: it puts out fires and ends falls.
        rcon.cmd(f'fill {ox-6} {Y+26} {oz-6} {ox-4} {Y+28} {oz-4} glass'); rcon.cmd(f'fill {ox-5} {Y+27} {oz-5} {ox-5} {Y+28} {oz-5} water')
        rcon.cmd(f'tp {NAMES[i]} {ox-4.5} {Y+27} {oz-4.5} 0 0')
        rcon.cmd(f'gamemode {s["mode"]} {NAMES[i]}')
        rcon.cmd(f'effect give {NAMES[i]} instant_health 1 10 true')
    # Water has to have run its way, and bubbles to have risen.
    rcon.cmd('tick rate 80')
    t = now()
    while now() < t + 70: pump(0.02)
    if any(getattr(b, 'health', 20) <= 0 for b in bots): return False
    # Who came in burning may have been hurt once more.
    for i, _ in enumerate(batch): rcon.cmd(f'effect give {NAMES[i]} instant_health 1 10 true')
    rcon.cmd(f'tick rate {RATE}')
    for i, s in enumerate(batch):
        for e in s['effects']: rcon.cmd(f'effect give {NAMES[i]} {e} 60 0 true')
    # All of them set out in the same tick, a few ticks before their first move.
    t = after(now())
    for i, s in enumerate(batch):
        ox, oz = corner(i)
        x, y, z, _ = s['path'][0]
        rcon.cmd(f'tp {NAMES[i]} {ox+x} {Y+y} {oz+z} 0 0')
    if now() != t: return False
    pump(0.05)
    for i, s in enumerate(batch):
        if s['fly']: bots[i].send(ABILITIES, b'\x02')
    steps = max(len(s['path']) for s in batch)
    for _ in range(3):
        n = after(t)
        if n != t + 1: return False
        t = n
    rows, quiet = [[] for _ in batch], True
    for k in range(steps):
        answer()
        placed = [b.placed for b in bots]
        for i, s in enumerate(batch):
            if k >= len(s['path']): continue
            ox, oz = corner(i)
            at = s['path'][k]
            if s['cmds'] and k in s['cmds']:
                c = s['cmds'][k].replace('{me}', NAMES[i]).replace('{-3}', str(ox - 3)).replace('{0y}', str(Y)).replace('{0.5z}', str(oz + 0.5))
                rcon.cmd(c)
            if at: bots[i].move(ox + at[0], Y + at[1], oz + at[2], ground=at[3])
            else: bots[i].send(13)
        n = after(t)
        if n != t + 1: return False
        t = n
        got = {p: ask(p) for p in ('Pos', 'OnGround', 'fall_distance', 'Motion', 'Health', 'Fire', 'TicksFrozen')}
        states = {}
        for i, s in enumerate(batch):
            ox, oz = corner(i)
            for x, y, z, block in s['watch'] if k < len(s['path']) else ():
                states.setdefault(i, []).append('1' if 'passed' in rcon.cmd(f'execute if block {ox+x} {Y+y} {oz+z} {block}') else '0')
        # Whoever was put back has to say that it is there before it goes on.
        for i, s in enumerate(batch):
            if k >= len(s['path']) or not s['path'][k]: continue
            ox, oz = corner(i)
            at, said = [number(v) for v in got['Pos'][NAMES[i]].strip('[]').split(',')], s['path'][k]
            off = max(abs(a - b) for a, b in zip(at, (ox + said[0], Y + said[1], oz + said[2])))
            end = time.time() + 0.04
            while off > 1e-4 and bots[i].placed == placed[i] and time.time() < end: pump(0)
        if now() != t: return False
        for i, s in enumerate(batch):
            if k >= len(s['path']): continue
            n = NAMES[i]
            motion = ' '.join(f'{number(v):.5f}' for v in got['Motion'][n].strip('[]').split(','))
            # (Vanilla's dead sink on in lava; nobody can tell.)
            if number(got['Health'][n]) <= 0: motion = '-'
            ox, oz = corner(i)
            at = ' '.join(f'{number(v) - o + 0.0:.3f}' for v, o in zip(got['Pos'][n].strip('[]').split(','), (ox, Y, oz)))
            ground = 'stands' if number(got['OnGround'][n]) else 'hangs'
            fire = 'burns' if number(got['Fire'][n]) > 0 else '-'
            rows[i].append(f"{k:2d} at {at} {ground} fall {number(got['fall_distance'][n]):.4f} motion {motion} health {number(got['Health'][n]):g} {fire} cold {got['TicksFrozen'].get(n, '0')} {''.join(states.get(i, []))}".rstrip())
    for i, s in enumerate(batch):
        lines += [f'# {s["name"]}'] + rows[i]
    return True


lines, t0 = [], time.time()
# Those of about the same length go together.
order = sorted(range(len(SCENES)), key=lambda i: len(SCENES[i]['path']))
done = {}
for k in range(0, len(order), PLAYERS):
    batch = [SCENES[i] for i in order[k:k + PLAYERS]]
    for _ in range(6):
        some = []
        if play(batch, some): break
        print('  a tick was missed: again')
    else:
        raise SystemExit('the server is too slow')
    lines += some
rcon.cmd('tick rate 20')
os.makedirs(OUT, exist_ok=True)
open(f'{OUT}/through.txt', 'w').write('\n'.join(lines) + '\n')


def scenes(text):
    out, name = {}, None
    for l in text.splitlines():
        if l.startswith('# '): name = l[2:]; out[name] = []
        elif name: out[name].append(l)
    return out


want_file = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'parity', 'player_ways.txt')
print(f'{len(SCENES)} scenes, {len(lines) - len(SCENES)} lines in {time.time() - t0:.0f} s')
if not os.path.exists(want_file): sys.exit(0)
want, got, bad = scenes(open(want_file).read()), scenes('\n'.join(lines)), 0
for name, rows in got.items():
    diff = [(a, b) for a, b in zip(want.get(name, []), rows) if a != b]
    if name not in want or diff:
        bad += 1
        print(f'DIFFERS {name}: {len(diff)} of {len(rows)} ticks')
        for a, b in diff[:3]: print(f'    vanilla {a}\n    here    {b}')
print('ALL PASS' if not bad else f'{bad} scenes differ')
sys.exit(1 if bad else 0)
