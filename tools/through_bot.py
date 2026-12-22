#!/usr/bin/env python3
# Scripted Java 26.4.1 test of what the blocks on a player's way do to them, against a flat world
# (Flint, or vanilla for comparison). Sixteen players at a time fall, run and hang where they are
# told, one move a tick; after each tick the server is asked how far each has fallen, how it
# moves, where it has got to, how healthy, how cold it is, whether it burns, and what became of the blocks.
# Some of them ride: then it is the horse, pig or boat that their client moves.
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
CB_MOVE_VEHICLE, SB_MOVE_VEHICLE, SB_ROTATION = 59, 34, 32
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


def scene(name, blocks, path, mode='survival', effects=(), watch=(), fly=False, cmds=(), ride=None):
    """`blocks`: (x, y, z, block) or (x, y, z, x2, y2, z2, block), from the lane's corner.
    `path`: where the client is tick by tick, (x, y, z, on the ground), or None: it says nothing.
    `ride`: what it rides, a key of MOUNTS; the path is that one's then."""
    SCENES.append(dict(name=name, blocks=blocks, path=path, mode=mode, effects=effects, watch=watch, fly=fly, cmds=cmds, ride=ride))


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


STILL = 'attributes:[{id:max_health,base:40},{id:movement_speed,base:0.2}],Health:40f'
SADDLE = 'equipment:{saddle:{id:saddle,count:1}},drop_chances:{saddle:0f}'
# What they ride, its data, and what its rider holds to steer it.
MOUNTS = {'a horse': ('horse', f'Tame:1b,{SADDLE},{STILL}', None), 'a camel': ('camel', f'{SADDLE},{STILL}', None), 'a pig': ('pig', f'{SADDLE},{STILL}', 'carrot_on_a_stick'),
          'a strider': ('strider', f'{SADDLE},{STILL}', 'warped_fungus_on_a_stick'), 'a boat': ('oak_boat', '', None), 'a raft': ('bamboo_raft', '', None),
          'a ghast': ('happy_ghast', f'equipment:{{body:{{id:white_harness,count:1}}}},{STILL}', None), 'a nautilus': ('nautilus', f'Owner:[I;0,0,0,1],{SADDLE},{STILL}', None),
          'a wild nautilus': ('nautilus', f'{SADDLE},{STILL}', None)}
HIGH = {'a boat': (3.0, 9.0), 'a raft': (9.0,), 'a ghast': (9.0,), 'a nautilus': (9.0,), 'a strider': (9.0,)}
FLOORS = [('hay', 'hay_block', 1.0), ('slime', 'slime_block', 1.0), ('honey', 'honey_block', 0.9375), ('farmland', 'farmland', 0.9375), ('soul sand', 'soul_sand', 0.875), ('a bed', 'red_bed', 0.5625)]
for name in list(MOUNTS)[:-1]:
    for h in HIGH.get(name, (3.0, 6.0, 9.0, 20.0)):
        scene(f'falls {h:g} on {name}', [], falling(h), ride=name)
    scene(f'runs on {name}', [], running(-1.5, 6.5, 0.45), ride=name)
    scene(f'runs into a wall on {name}', [(4, 0, -3, 4, 4, 3, 'stone')], running(-1.5, 7.5, 0.6), ride=name)
    scene(f'grazes a post on {name}', [(3, 0, 1, 3, 3, 1, 'stone')], running(-1.5, 6.5, 0.6), ride=name)
    scene(f'steps up on {name}', [(3, 0, -3, 8, 0, 3, 'stone')], running(-1.5, 1.2, 0.45, rest=1) + running(1.9, 6.5, 0.45, y=1.0), ride=name)
    scene(f'leaps on {name}', [], [(0.5, 0.0, 0.5, True)] * 2 + [(9.0, 0.0, 0.5, True)] * 3 + [(-2.5, 0.0, 0.5, True)] * 3, ride=name)
    scene(f'goes through a cobweb on {name}', [(3, 0, 0, 3, 1, 0, 'cobweb')], running(-1.5, 6.5, 0.45), ride=name)
    scene(f'goes through berries on {name}', [(3, -1, 0, 'dirt'), (3, 0, 0, 'sweet_berry_bush[age=3]')], running(-1.5, 6.5, 0.45), ride=name)
    scene(f'goes over a string and a plate on {name}', [(2, 0, 0, 'tripwire'), (5, 0, 0, 'stone_pressure_plate')], running(-1.5, 7.5, 0.9), ride=name, watch=[(2, 0, 0, 'tripwire[powered=true]'), (5, 0, 0, 'stone_pressure_plate[powered=true]')])
    scene(f'goes over a campfire on {name}', [(3, 0, 0, 'campfire')], running(-1.5, 1.2, 0.45, rest=1) + [(3.5, 0.4375, 0.5, True)] * 12 + running(5.5, 7.5, 0.45), ride=name)
    scene(f'stands beside a cactus on {name}', [(3, -1, 0, 'sand'), (3, 0, 0, 3, 1, 0, 'cactus')], [(0.5, 0.0, 0.5, True)] * 2 + [(1.2 + 0.05 * i, 0.0, 0.5, True) for i in range(25)], ride=name)
    scene(f'wades through water on {name}', [(-3, 0, -3, 9, 1, 3, 'glass'), (-2, 0, -2, 8, 0, 2, 'water')], running(-0.5, 6.5, 0.3), ride=name)
    scene(f'wades through lava on {name}', [(-3, 0, -3, 9, 1, 3, 'glass'), (-2, 0, -2, 8, 0, 2, 'lava')], running(-0.5, 6.5, 0.45), ride=name, effects=('fire_resistance',))
    scene(f'falls into water on {name}', [(-3, 0, -3, 3, 2, 3, 'glass'), (-2, 0, -2, 2, 2, 2, 'water')], falling(12.0), ride=name)
    scene(f'says nothing on {name}', [], [(0.5, 6.0, 0.5, False)] * 2 + [None] * 12, ride=name)
    scene(f'hangs in the air on {name}', [], [(0.5, 6.0, 0.5, False)] * 12, ride=name)
    scene(f'goes up on {name}', [], [(0.5, 0.3 * i, 0.5, False) for i in range(14)], ride=name)
    scene(f'is hit on {name}', [], running(-1.5, 4.5, 0.4), ride=name, cmds={5: 'damage {mount} 1 mob_attack at {-3} {0y} {0.5z}'})
for what, block, top in FLOORS:
    for h in (4.0, 9.0):
        scene(f'falls {h:g} on {what} on a horse', [(-2, 0, -2, 2, 0, 2, block)], falling(h, floor=top), ride='a horse', watch=[(0, 0, 0, block)])
        scene(f'falls {h:g} on {what} in a boat', [(-2, 0, -2, 2, 0, 2, block)], falling(h, floor=top), ride='a boat', watch=[(0, 0, 0, block)])
    scene(f'runs over {what} on a horse', [(-3, 0, -2, 9, 0, 2, block)], running(-1.5, 6.5, 0.45, y=top), ride='a horse')
scene('runs on a wild nautilus', [], running(-1.5, 6.5, 0.45), ride='a wild nautilus')
for block in ('ice', 'blue_ice'):
    scene(f'slides over {block} in a boat', [(-5, -1, -3, 11, -1, 3, block)], running(-1.5, 8.5, 0.9), ride='a boat')
scene('climbs down a ladder on a pig', climb, [(0.5, 11.5 - 0.15 * i, 0.55, False) for i in range(20)], ride='a pig')
scene('falls down a ladder on a pig', climb, falling(12.0, z=0.55), ride='a pig')
scene('has a horse with slow falling', [], falling(9.0), ride='a horse', cmds={0: 'effect give {mount} slow_falling 60 0 true'})
scene('falls past a cobweb on a horse', [(0, 4, 0, 'cobweb')], falling(9.0), ride='a horse')
scene('falls on powder snow on a horse', [(-2, 0, -2, 2, 1, 2, 'powder_snow')], falling(9.0), ride='a horse')


# ---------- the play ----------

if ONLY:
    SCENES[:] = [s for s in SCENES if re.search(ONLY, s['name'])]
rcon = Rcon(RPORT, RPASS)
for c in ('gamerule spawn_mobs false', 'gamerule natural_health_regeneration false', 'gamerule advance_time false', 'gamerule advance_weather false', 'gamerule random_tick_speed 0',
          'gamerule fire_spread_radius_around_player 0', 'gamerule show_death_messages false', 'gamerule mob_drops false', 'gamerule entity_drops false', 'gamerule respawn_radius 0', 'time set noon', 'weather clear', 'difficulty peaceful', 'kill @e[type=!player]',
          'difficulty normal', 'forceload add 0 0 255 47', f'tick rate 20'):
    rcon.cmd(c)
NAMES = [f'T{i:02d}' for i in range(PLAYERS)]
bots = [javabot.Client(n, OUT) for n in NAMES]
for b in bots: b.placed, b.put = 0, []  # how often the server put it somewhere, and what it rides
of = {b.sock: b for b in bots}


# While a tick is looked at, whoever was put somewhere keeps the answer to itself: Flint
# takes what clients say when it comes, vanilla at the start of its next tick.
quiet, unsaid = False, []


def agree(b, pid, data):
    if pid == CB_MOVE_VEHICLE and b.state == 'play': b.send(SB_MOVE_VEHICLE, data[:32] + b'\0')
    else: b.on_packet(pid, data)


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
                put = pid in (74, CB_MOVE_VEHICLE) and b.state == 'play'
                b.placed += put
                if pid == CB_MOVE_VEHICLE and b.state == 'play': b.put.append(struct.unpack('>ddd', data[:24]))
                if put and quiet: unsaid.append((b, pid, data))
                else: agree(b, pid, data)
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


def ask(path, who='@a'):
    """The value of `path` for each player, or for each of what they ride."""
    out = rcon.cmd(f'execute as {who} run data get entity @s {path}')
    return dict(re.findall(r'([TR]\d\d) has the following entity data: (\[.*?\]|-?[\d.E-]+)', out))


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
    for b, pid, data in unsaid: agree(b, pid, data)
    unsaid.clear()


def state(got, n, where):
    """How `n` (a player or what it rides) is doing, from what `ask` answered."""
    if n not in got['Pos']: return 'gone'
    health = number(got['Health'].get(n, '1'))
    # (Vanilla's dead sink on in lava; nobody can tell.)
    motion = ' '.join(f'{number(v):.5f}' for v in got['Motion'][n].strip('[]').split(',')) if health > 0 else '-'
    at = ' '.join(f'{number(v) - o + 0.0:.3f}' for v, o in zip(got['Pos'][n].strip('[]').split(','), (where[0], Y, where[1])))
    ground = 'stands' if number(got['OnGround'][n]) else 'hangs'
    fire = 'burns' if number(got['Fire'][n]) > 0 else '-'
    return f"at {at} {ground} fall {number(got['fall_distance'][n]):.4f} motion {motion} health {health:g} {fire} cold {got['TicksFrozen'].get(n, '0')}"


def watched(batch, lines):
    global quiet
    rcon.cmd('tick rate 20')
    dead = [b for b in bots if getattr(b, 'health', 20) <= 0]
    for b in dead: b.send(COMMAND, b'\x00')
    if dead: pump(0.5)
    rcon.cmd('kill @e[type=!player]')
    # Who has nothing to do is not to hover.
    for n in NAMES[len(batch):]: rcon.cmd(f'gamemode creative {n}')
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
    rcon.cmd(f'tick rate {RATE // 2 if any(s["ride"] for s in batch) else RATE}')
    for i, s in enumerate(batch):
        for e in s['effects']: rcon.cmd(f'effect give {NAMES[i]} {e} 60 0 true')
    # All of them set out in the same tick, a few ticks before their first move.
    t = after(now())
    for i, s in enumerate(batch):
        ox, oz = corner(i)
        x, y, z, _ = s['path'][0]
        rcon.cmd(f'tp {NAMES[i]} {ox+x} {Y+y} {oz+z} 0 0')
        if s['ride']:
            kind, data, stick = MOUNTS[s['ride']]
            rcon.cmd(f'item replace entity {NAMES[i]} weapon.mainhand with {stick or "air"}')
            rcon.cmd(f'summon {kind} {ox+x} {Y+y} {oz+z} {{CustomName:"R{i:02d}",Tags:["ridden"]{"," if data else ""}{data}}}')
            rcon.cmd(f'ride {NAMES[i]} mount @e[name=R{i:02d},limit=1]')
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
                c = s['cmds'][k].replace('{me}', NAMES[i]).replace('{mount}', f'@e[name=R{i:02d},limit=1]').replace('{-3}', str(ox - 3)).replace('{0y}', str(Y)).replace('{0.5z}', str(oz + 0.5))
                rcon.cmd(c)
            bots[i].put.clear()
            if s['ride']:
                bots[i].send(SB_ROTATION, struct.pack('>ffB', 0.0, 0.0, 0))
                if at: bots[i].send(SB_MOVE_VEHICLE, struct.pack('>dddffB', ox + at[0], Y + at[1], oz + at[2], 0.0, 0.0, 1 if at[3] else 0))
                bots[i].send(13)
            elif at: bots[i].move(ox + at[0], Y + at[1], oz + at[2], ground=at[3])
            else: bots[i].send(13)
        pump(0)
        if now() != t: return False
        n = after(t)
        if n != t + 1: return False
        t = n
        got = {p: ask(p) for p in ('Pos', 'OnGround', 'fall_distance', 'Motion', 'Health', 'Fire', 'TicksFrozen')}
        if any(s['ride'] for s in batch):
            for p, v in got.items(): v.update(ask(p, '@e[tag=ridden]'))
            pump(0.01)
        states = {}
        for i, s in enumerate(batch):
            ox, oz = corner(i)
            for x, y, z, block in s['watch'] if k < len(s['path']) else ():
                states.setdefault(i, []).append('1' if 'passed' in rcon.cmd(f'execute if block {ox+x} {Y+y} {oz+z} {block}') else '0')
        # Whoever was put back has to say that it is there before it goes on.
        for i, s in enumerate(batch):
            if k >= len(s['path']) or not s['path'][k] or s['ride']: continue
            ox, oz = corner(i)
            at, said = [number(v) for v in got['Pos'][NAMES[i]].strip('[]').split(',')], s['path'][k]
            off = max(abs(a - b) for a, b in zip(at, (ox + said[0], Y + said[1], oz + said[2])))
            end = time.time() + 0.04
            while off > 1e-4 and bots[i].placed == placed[i] and time.time() < end: pump(0)
        if now() != t: return False
        for i, s in enumerate(batch):
            if k >= len(s['path']): continue
            seen = [state(got, NAMES[i], corner(i))]
            if s['ride']:
                ox, oz = corner(i)
                back = ''.join(f' put back to {x - ox + 0.0:.3f} {y - Y + 0.0:.3f} {z - oz + 0.0:.3f}' for x, y, z in bots[i].put)
                seen = [state(got, f'R{i:02d}', corner(i)) + back, 'its rider ' + seen[0]]
            rows[i].append(f"{k:2d} {', '.join(seen)} {''.join(states.get(i, []))}".rstrip())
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


# A hurt horse rears one time in three, and lifts its rider; and who is thrown off under water is
# shown there a tick later by vanilla (sooner or later by how the client's answer falls).
BY_CHANCE = [f'{n} on a horse' for n in (
    'is hit', 'falls 9 on farmland', 'falls 9 on soul sand', 'falls 9', 'falls 20', 'falls into water', 'stands beside a cactus', 'goes over a campfire',
    'wades through lava', 'goes through berries')] + ['falls into water on a pig', 'falls into water on a strider']

want_file = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'parity', 'player_ways.txt')
print(f'{len(SCENES)} scenes, {len(lines) - len(SCENES)} lines in {time.time() - t0:.0f} s')
if not os.path.exists(want_file): sys.exit(0)
want, got, bad = scenes(open(want_file).read()), scenes('\n'.join(lines)), 0
for name, rows in got.items():
    diff = [(a, b) for a, b in zip(want.get(name, []), rows) if a != b]
    if diff and name in BY_CHANCE: print(f'varies {name}: {len(diff)} of {len(rows)} ticks')
    elif name not in want or diff:
        bad += 1
        print(f'DIFFERS {name}: {len(diff)} of {len(rows)} ticks')
        for a, b in diff[:3]: print(f'    vanilla {a}\n    here    {b}')
print('ALL PASS' if not bad else f'{bad} scenes differ')
sys.exit(1 if bad else 0)
