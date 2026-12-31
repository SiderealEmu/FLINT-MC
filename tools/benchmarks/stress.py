#!/usr/bin/env python3
"""Stress scenes: the same big machines, blasts, floods and crowds on Flint and other servers.

usage: stress.py run    [options]   measure the scenes (what is already measured is skipped)
       stress.py check  [options]   look tick by tick whether each server's machines do what
                                    vanilla's do
       stress.py report [options]   write docs/stress/<date>.json and docs/stress.md
       stress.py page               write the page again from the newest results
       stress.py list               name the scenes

options: --work DIR       the folder `compare.py setup` made (default ~/flint-bench): run that first
         --servers LIST   default: those of compare.py that can (SERVERS below)
         --scenes LIST    default all of them
         --rounds N       how often everything is measured (default 3); the page shows the median
         --minutes N      `run` starts no other server after N minutes: exit code 3 means there is
                          more to do
         --machine NAME   which machine this is, as for compare.py

As with compare.py nothing else may use the CPU meanwhile (exit code 4 if something does).

Every scene is built by commands on a superflat world, in a field of 192 by 192 blocks around the
spawn point, while the game is frozen; ten players hover over it. The clocks start at the same
tick everywhere, so `check` can hold the machines of one server against another's. A server keeps
running from scene to scene (Java compiles as it goes), and one that dies is started again.

Two kinds of scene: a lasting one runs for some seconds, then it is measured. One that is over
soon (a blast, a flood) is done once to warm up, and measured from its first tick the second time.
Needs what compare.py needs and `ss` (Ubuntu: iproute2).
"""
import datetime, glob, json, os, re, shutil, statistics, subprocess, sys, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import compare, run_bench

# Folia and Canvas have no `tick` command to freeze and step the game with, and Minestom has no
# redstone, no mobs and no blasts.
SERVERS = [s for s in compare.SERVERS if s not in ('folia', 'canvas', 'minestom')]
Y = -60  # the first block above a flat world's ground
LOW, HIGH = -96, 95  # the field, in x and z
TOP = Y + 27
WATCHERS = 10
WARM_S, SAMPLE_S = 9, 12


# ---- what is built ----

def grid(dx, dz, side=188):
    """The corners of plots of dx by dz blocks that fill the middle of the field."""
    return [(x, z) for x in range(-side // 2, side // 2 - dx + 1, dx) for z in range(-side // 2, side // 2 - dz + 1, dz)]

def spots(n, side):
    """n places spread evenly over a square."""
    k = int(n ** 0.5 + 0.999)
    return [((i % k + 0.5) * side / k - side / 2, (i // k + 0.5) * side / k - side / 2) for i in range(n)]

def clock(x, z, y=Y):
    """Two observers that watch each other: x - 1 and x + 2 get a signal every 6 ticks."""
    return [f'setblock {x} {y} {z} observer[facing=east]', f'setblock {x + 1} {y} {z} observer[facing=west]']

STONE = '{Items:[{Slot:0b,id:"minecraft:stone",count:32}]}'

def ring(x, z):
    """Four hoppers that pass stone round and round."""
    for dx, dz, way in ((0, 0, 'east'), (1, 0, 'south'), (1, 1, 'west'), (0, 1, 'north')):
        yield f'setblock {x + dx} {Y} {z + dz} hopper[facing={way}]{STONE}'

CONTRAPTION = (20, 10)
def contraption():
    """162 machines. Each has a clock that drives an 8-bit counter of copper bulbs; the counter's
    second bit moves a row of sticky pistons with their stones and lights a row of lamps. Beside
    that, hoppers pass items on."""
    for x, z in grid(*CONTRAPTION):
        yield f'fill {x + 1} {Y} {z + 2} {x + 14} {Y} {z + 2} stone'
        yield f'fill {x + 1} {Y + 1} {z + 2} {x + 14} {Y + 1} {z + 2} redstone_wire'
        yield f'fill {x + 1} {Y} {z + 1} {x + 12} {Y} {z + 1} redstone_lamp'
        yield f'fill {x + 1} {Y} {z + 3} {x + 14} {Y} {z + 3} sticky_piston[facing=south]'
        yield f'fill {x + 1} {Y} {z + 4} {x + 14} {Y} {z + 4} stone'
        for i in range(8):
            yield f'setblock {x + 15 - 2 * i} {Y} {z} copper_bulb'
        for i in range(7):
            yield f'setblock {x + 14 - 2 * i} {Y} {z} comparator[facing=east]'
        yield f'setblock {x + 13} {Y} {z + 1} comparator[facing=north]'
        for i in range(3):
            yield from ring(x + 2 + 4 * i, z + 7)
        yield from clock(x + 16, z)

def dust():
    for x, z in grid(12, 12):
        yield f'fill {x} {Y} {z} {x + 7} {Y} {z + 7} redstone_wire'
        yield from clock(x + 8, z + 4)

def repeaters():
    for x, z in grid(16, 2):
        yield f'fill {x + 2} {Y} {z} {x + 13} {Y} {z} repeater[facing=west]'
        yield from clock(x, z)

def pistons():
    """Pistons that push rows of ten blocks and pull them back (slime blocks hold the rows together)."""
    for x, z in grid(17, 4):
        # (Slime blocks would pull at the stone they lie on, but not at obsidian.)
        yield f'fill {x + 3} {Y - 1} {z} {x + 13} {Y - 1} {z} obsidian'
        yield f'setblock {x + 2} {Y} {z} sticky_piston[facing=east]'
        yield f'fill {x + 3} {Y} {z} {x + 12} {Y} {z} slime_block'
        # The clock is slowed down by a copper bulb: 6 ticks out, 6 ticks in.
        yield f'setblock {x + 1} {Y} {z + 1} comparator[facing=south]'
        yield f'setblock {x + 1} {Y} {z} stone'
        yield f'setblock {x + 1} {Y} {z + 2} copper_bulb'
        yield from clock(x + 2, z + 2)

def bulbs():
    for x, z in grid(6, 6):
        yield f'setblock {x + 2} {Y} {z} copper_bulb'
        yield from clock(x, z)

def hoppers():
    for x, z in grid(3, 3):
        yield from ring(x, z)

def storage():
    for x in range(-94, 94, 2):
        yield f'fill {x} {Y} -94 {x} {Y} 93 chest[facing=west]'
        yield f'fill {x} {Y + 1} -94 {x} {Y + 1} 93 hopper[facing=down]'
        yield f'fill {x} {Y + 2} -94 {x} {Y + 2} 93 chest[facing=west]'

def furnaces():
    load = '{Items:[{Slot:0b,id:"minecraft:raw_iron",count:64},{Slot:1b,id:"minecraft:coal",count:64}]}'
    for x in range(-94, 94, 3):
        yield f'fill {x} {Y} -94 {x} {Y} 93 furnace{load}'

def streams():
    """Items carried along by water, lifted by a bubble column or pushed against a wall."""
    for x, z in grid(9, 6):
        yield f'fill {x} {Y} {z} {x + 8} {Y + 1} {z + 2} stone'
        yield f'fill {x + 1} {Y + 1} {z + 1} {x + 7} {Y + 1} {z + 1} water'
        for i in range(5):
            yield f'summon item {x + 1.5 + i} {Y + 1.5} {z + 1.5} {{Item:{{id:"minecraft:stone",count:64}},Age:-32768s}}'

def carts():
    """Minecarts going round on powered rails."""
    for x, z in grid(8, 8):
        a, b, c, d = x, x + 6, z, z + 6
        yield f'fill {a} {Y - 1} {c} {b} {Y - 1} {d} redstone_block'
        for zz in (c, d):
            yield f'fill {a + 1} {Y} {zz} {b - 1} {Y} {zz} powered_rail[shape=east_west,powered=true]'
        for xx in (a, b):
            yield f'fill {xx} {Y} {c + 1} {xx} {Y} {d - 1} powered_rail[shape=north_south,powered=true]'
        for xx, zz, shape in ((a, c, 'south_east'), (b, c, 'south_west'), (a, d, 'north_east'), (b, d, 'north_west')):
            yield f'setblock {xx} {Y} {zz} rail[shape={shape}]'
        yield f'summon minecart {a + 3.5} {Y} {c + 0.5} {{Motion:[0.4,0.0,0.0]}}'

def hill():
    return [f'fill -24 {Y} -24 23 {Y + 7} 23 stone', f'fill -24 {Y + 8} -24 23 {Y + 11} 23 dirt']

def tnt_100():
    """100 TNT that go off in the same tick, in and on a hill."""
    yield from hill()
    for i, (x, z) in enumerate(spots(100, 40)):
        yield f'fill {int(x)} {Y + 6 + i % 6} {int(z)} {int(x)} {Y + 11} {int(z)} air'
        yield f'summon tnt {int(x) + 0.5} {Y + 6 + i % 6} {int(z) + 0.5} {{fuse:40}}'

def tnt_1000():
    """A cube of 1,000 TNT in a hill, lit at one side."""
    yield from hill()
    yield f'fill -5 {Y + 2} -5 4 {Y + 11} 4 tnt'
    yield f'setblock -6 {Y + 11} 0 redstone_block'

def sand():
    yield f'fill -25 {TOP - 1} -25 24 {TOP} 24 sand'

def flood():
    for x, z in grid(12, 12):
        yield f'setblock {x + 5} {Y + 6} {z + 5} stone'
        yield f'setblock {x + 5} {Y + 7} {z + 5} water'

def mobs(kinds, n, side):
    return [f'summon {kinds[i % len(kinds)]} {x:.2f} {Y} {z:.2f} {{PersistenceRequired:1b}}' for i, (x, z) in enumerate(spots(n, side))]

def herd():
    yield f'fill {LOW} {Y - 1} {LOW} {HIGH} {Y - 1} {HIGH} grass_block'
    yield from mobs(['cow', 'sheep', 'pig', 'chicken', 'horse', 'rabbit', 'goat'], 1000, 180)

def pen(half):
    return [f'fill {-half - 1} {Y} {-half - 1} {half} {Y + 2} {half} glass', f'fill {-half} {Y} {-half} {half - 1} {Y + 2} {half - 1} air']

def crowd():
    """An overfull cow farm."""
    yield from pen(10)
    yield from mobs(['cow'], 400, 18)

def siege():
    """Zombies that try to get at villagers behind glass."""
    for x, z in spots(16, 120):
        x, z = int(x), int(z)
        yield f'fill {x - 1} {Y} {z - 1} {x + 1} {Y + 2} {z + 1} glass'
        yield f'fill {x} {Y} {z} {x} {Y + 1} {z} air'
        yield f'summon villager {x + 0.5} {Y} {z + 0.5} {{PersistenceRequired:1b}}'
    for x, z in spots(300, 150):
        yield f'summon zombie {x:.2f} {Y} {z:.2f} {{PersistenceRequired:1b,IsBaby:0b,equipment:{{head:{{id:"minecraft:iron_helmet",count:1}}}}}}'

def village():
    """Villagers with beds and workplaces."""
    for i, (x, z) in enumerate(spots(150, 150)):
        x, z = int(x), int(z)
        yield f'setblock {x + 2} {Y} {z} red_bed[part=foot,facing=south]'
        yield f'setblock {x + 2} {Y} {z + 1} red_bed[part=head,facing=south]'
        yield f'setblock {x - 2} {Y} {z} {("composter", "lectern", "barrel", "smoker", "loom")[i % 5]}'
        yield f'summon villager {x + 0.5} {Y} {z + 0.5} {{PersistenceRequired:1b}}'

def crops():
    yield 'gamerule random_tick_speed 100'
    yield f'fill -94 {Y - 1} -94 93 {Y - 1} 93 farmland[moisture=7]'
    yield f'fill -94 {Y} -94 93 {Y} 93 wheat'

def edits(tick):
    """What a building tool does: 32,768 blocks changed at once, twice a second."""
    return [f'fill -32 {Y} -32 31 {Y + 7} 31 {("stone", "air")[tick % 2]}']


class Scene:
    def __init__(self, title, build, soon_over=False, probes=(), later=None, alive=None, blocks=None, bots=None, every=None, wait=0):
        self.title, self.build, self.soon_over = title, build, soon_over
        # `check` asks after every tick whether these are so (as `execute if` has it) ...
        self.probes = probes
        # ... and how many of these are after 30 seconds: (places looked at, what may be so there).
        self.later = later
        # Entities to count when it has been measured: (selector, how many there should be).
        self.alive = alive
        # A box whose blocks (all but air) are counted in the end.
        self.blocks = blocks
        self.bots, self.every, self.wait = bots, every, wait

def at(dx, dy, dz, block, plot, corner=0):
    x, z = grid(*plot)[corner]
    return f'block {x + dx} {Y + dy} {z + dz} {block}'

SCENES = {
    'calm': Scene('Nothing built, 10 players in the air', lambda: []),
    'contraption': Scene('162 redstone machines (counters, 2,268 pistons, 1,944 lamps, hoppers)', contraption, probes=[
        at(15 - 2 * i, 0, 0, 'copper_bulb[lit=true]', CONTRAPTION, c) for i in range(5) for c in (0, 80)] + [
        at(d, 0, 5, 'stone', CONTRAPTION, c) for d in (1, 13) for c in (0, 80)] + [at(5, 0, 1, 'redstone_lamp[lit=true]', CONTRAPTION)]),
    'dust': Scene('225 squares of 64 redstone dust, switched on and off 3 times a second', dust, probes=[
        at(7 - i, 0, 4 - i // 2, f'redstone_wire[power={15 - i - i // 2}]', (12, 12)) for i in range(8)]),
    'repeaters': Scene('12,400 repeaters passing signals on', repeaters, probes=[at(d, 0, 0, 'repeater[facing=west,powered=true]', (16, 2)) for d in range(2, 14)]),
    'pistons': Scene('517 pistons moving rows of 10 slime blocks', pistons, probes=[
        at(13, 0, 0, 'slime_block', (17, 4)), at(12, 0, 0, 'slime_block', (17, 4)), at(3, 0, 0, 'moving_piston', (17, 4)), at(2, 0, 0, 'sticky_piston[facing=east,extended=true]', (17, 4))]),
    'bulbs': Scene('961 copper bulbs going on and off', bulbs, probes=[at(2, 0, 0, 'copper_bulb[lit=true]', (6, 6), c) for c in (0, 300)]),
    'hoppers': Scene('15,376 hoppers passing items round', hoppers, probes=[f'data block {x} {Y} {z} {{TransferCooldown:{n}}}' for x, z in ((-94, -94), (-93, -93)) for n in (1, 4, 8)]),
    'storage': Scene('Storage hall at rest: 17,672 hoppers between 35,344 chests', storage),
    'furnaces': Scene('11,844 furnaces smelting', furnaces, probes=[f'block -94 {Y} -94 furnace[lit=true]', f'block 89 {Y} 90 furnace[lit=true]'],
                      later=(49, [f'data block {x} {Y} {z} Items[{{id:"minecraft:iron_ingot",count:{n}}}]' for x in range(-94, 94, 30) for z in range(-94, 94, 30) for n in (3, 4)])),
    'streams': Scene('3,100 stacks of items in running water', streams, alive=('item', 3100)),
    'carts': Scene('529 minecarts going round', carts, alive=('minecart', 529)),
    'tnt_100': Scene('100 TNT going off at once in a hill', tnt_100, soon_over=True, alive=('tnt', 0), blocks=(-24, Y, -24, 23, Y + 11, 23)),
    'tnt_1000': Scene('1,000 TNT in a hill, setting each other off', tnt_1000, soon_over=True, alive=('tnt', 0), blocks=(-24, Y, -24, 23, Y + 11, 23)),
    'sand': Scene('5,000 blocks of sand falling', sand, soon_over=True, alive=('falling_block', 0), blocks=(-26, Y, -26, 25, Y + 11, 25)),
    'flood': Scene('225 springs flooding the land', flood, soon_over=True, blocks=(-94, Y, -94, 85, Y, 85)),
    'herd': Scene('1,000 animals on a meadow', herd, alive=('!player', 1000)),
    'crowd': Scene('400 cows in a pen of 20 by 20', crowd, alive=('cow', 400)),
    'siege': Scene('300 zombies after 16 villagers behind glass', siege, alive=('zombie', 300)),
    'village': Scene('150 villagers with beds and work', village, alive=('villager', 150)),
    'crops': Scene('35,344 wheat plants, growing 33 times as fast', crops, later=(256, [f'block {x} {Y} {z} wheat[age={n}]' for x in range(-94, 94, 12) for z in range(-94, 94, 12) for n in range(1, 8)])),
    'edits': Scene('32,768 blocks changed twice a second', lambda: [], every=(0.5, edits), blocks=(-32, Y, -32, 31, Y + 7, 31)),
    'builders': Scene('50 players placing and breaking 10 blocks a second each', lambda: [], bots=(50, 'build'), blocks=(-50, Y, -34, 50, Y, 34), wait=8),
}


# ---- a server and its field ----

class Field:
    def __init__(self, work, name):
        with open(os.path.join(work, 'servers.json')) as f:
            self.about = json.load(f)[name]
        self.work, self.name, self.bots, self.marks, self.playing = work, name, 0, 0, []
        d = os.path.join(work, 'run', f'{name}-stress')
        if not os.path.exists(d):
            shutil.copytree(os.path.join(work, 'run', f'{name}-flat'), d, ignore=shutil.ignore_patterns('world*', 'logs'))
            compare.write_settings(d, name, 'flat')
            config = {'flint': 'flint.toml', 'pumpkin': 'pumpkin.toml'}.get(name, 'server.properties')
            with open(os.path.join(d, config)) as f:
                text = f.read()
            with open(os.path.join(d, config), 'w') as f:
                f.write(re.sub(r'(gamemode"? ?= ?"?)survival', r'\1creative', text).replace('"Survival"', '"Creative"'))
        self.dir = d

    def start(self):
        for sub in ('world', 'world_nether', 'world_the_end', 'logs') + (('data',) if self.name == 'pumpkin' else ()):
            shutil.rmtree(os.path.join(self.dir, sub), ignore_errors=True)
        if self.name == 'pumpkin':
            shutil.copytree(os.path.join(self.work, 'flat-template'), os.path.join(self.dir, 'world'))
        self.srv = compare.start(self.about, self.name, self.dir)
        while self.srv.startup is None:
            if self.srv.p.poll() is not None or time.time() - self.srv.t0 > 300:
                raise RuntimeError('did not start')
            time.sleep(0.1)
        time.sleep(3)
        self.ask(*(f'gamerule {r}' for r in ('spawn_mobs false', 'spawn_patrols false', 'spawn_wandering_traders false', 'spawn_phantoms false', 'advance_time false',
                                            'advance_weather false', 'random_tick_speed 0', 'max_block_modifications 2000000', 'max_entity_cramming 0')))
        self.ask(f'forceload add {LOW} {LOW} {HIGH} {HIGH}', 'time set noon', 'difficulty hard')
        self.clear(everything=True)

    def ask(self, *commands, patience=120):
        """Run commands: the lines the server wrote until it had done them all."""
        self.marks += 1
        said, mark = len(self.srv.log), f'stress:mark{self.marks}x'
        for c in commands:
            self.srv.send(c)
        # (The complaint about a function that is not there comes after the answers before it.)
        self.srv.send('function ' + mark)
        until = time.time() + patience
        while time.time() < until:
            new = self.srv.log[said:]
            if any(mark in line for line in new):
                return new
            if self.srv.p.poll() is not None:
                raise RuntimeError('the server died: ' + ''.join(self.srv.log[-5:]))
            time.sleep(0.02)
        raise RuntimeError(f'no answer for {patience} s')

    def players(self, n, mode, seconds):
        self.bots += 1
        cmd = [run_bench.BENCH, f'127.0.0.1:{compare.PORT}', str(n), str(seconds), mode, '50', f's{self.bots}x']
        p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.playing.append(p)
        return p

    def stop(self):
        if self.srv.p.poll() is None:
            self.srv.stop(20)
        for p in self.playing:
            p.kill()
            p.wait()
        self.playing = []

    def clear(self, everything=False):
        self.ask('kill @e[type=!player]', 'gamerule random_tick_speed 0')
        step = 4 if everything else 7
        self.ask(*(f'fill {LOW} {y} {LOW} {HIGH} {min(y + step - 1, TOP)} {HIGH} air strict' for y in range(Y, TOP + 1, step)),
                 f'fill {LOW} {Y - 3} {LOW} {HIGH} {Y - 1} {HIGH} stone')
        self.ask('kill @e[type=!player]')

    def build(self, scene):
        """Clear the field and build a scene while the game stands still: what went wrong."""
        self.ask('tick unfreeze')
        self.clear()
        time.sleep(1)
        self.ask('tick freeze')
        said = self.ask(*scene.build())
        time.sleep(1)
        return [l.strip() for l in said if 'stress:mark' not in l and re.search(r'rror|nknown|xpected|ncorrect|nvalid|not loaded|Too many|HERE', l)][:5]

    def game_time(self):
        said = self.ask('time query gametime')
        for line in said:
            m = re.search(r'(?:ime is|ime:?|is) (\d+)', line)
            if m:
                return int(m.group(1)), time.time()
        raise RuntimeError(f'no game time in {said}')

    def ticks(self):
        """`tick query`: average and slowest of the last 100 ticks."""
        said = ''.join(self.ask('tick query'))
        avg, pct = run_bench.AVG.search(said), run_bench.PCT.search(said)
        return (float(avg.group(1)), float(pct.group(3))) if avg and pct else None

    def sent(self):
        """Bytes sent to the players so far."""
        out = subprocess.run(['ss', '-tinH', 'state', 'established', f'( sport = :{compare.PORT} )'], capture_output=True, text=True).stdout
        return sum(int(b) for b in re.findall(r'bytes_sent:(\d+)', out))

    def count(self, kind):
        m = re.search(r'Count: (\d+)', ''.join(self.ask(f'execute if entity @e[type={kind}]')))
        return int(m.group(1)) if m else 0

    def filled(self, box):
        """How many blocks of a box are not air."""
        x0, y0, z0, x1, y1, z1 = box
        m = re.findall(r'Count: (\d+)', ''.join(self.ask(*(f'execute if blocks {x0} {y} {z0} {x1} {y} {z1} {x0} {y} {z0} masked' for y in range(y0, y1 + 1)))))
        return sum(map(int, m))

    def measure(self, scene):
        out = {}
        wrong = self.build(scene)
        if wrong:
            out['wrong'] = wrong
        stop, ticker = threading.Event(), None
        if scene.every:
            pause, what = scene.every
            def go():
                n = 0
                while not stop.wait(pause):
                    for c in what(n):
                        self.srv.send(c)
                    n += 1
            ticker = threading.Thread(target=go, daemon=True)
            ticker.start()
        extra = self.players(*scene.bots, int(scene.wait + WARM_S + SAMPLE_S + 6)) if scene.bots else None
        time.sleep(scene.wait)
        try:
            self.ask('tick unfreeze')
            time.sleep(WARM_S)
            asks = (SAMPLE_S, SAMPLE_S * 2 - 1)
            if scene.soon_over:
                self.build(scene)
                time.sleep(5)  # `tick query` is about the last 100 ticks: none of them built this
                asks = (10, 20)
            pid = self.srv.pid
            g0, t0 = self.game_time()
            c0, s0, rss, asked = run_bench.proc_cpu(pid), self.sent(), [], []
            if scene.soon_over:
                self.ask('tick unfreeze')
            for i in range(SAMPLE_S * 2):
                time.sleep(max(0, t0 + (i + 1) / 2 - time.time()))
                rss.append(run_bench.proc_rss_mb(pid))
                if i + 1 in asks:
                    asked.append(self.ticks())
            g1, t1 = self.game_time()
            asked = [a for a in asked if a]
            out |= {
                'cpu_pct': round(100 * (run_bench.proc_cpu(pid) - c0) / (time.time() - t0), 1),
                'ram_mb': round(max(rss)),
                'tick_ms': round(statistics.mean(a for a, _ in asked), 2),
                'worst_ms': max(w for _, w in asked),
                # (Of the 20 there should be.)
                'tps': round(min(20, (g1 - g0) / (t1 - t0)), 2),
                'sent_mb_s': round((self.sent() - s0) / 1e6 / (t1 - t0), 2),
            }
            if scene.alive:
                out['alive'] = self.count(scene.alive[0])
            if scene.blocks:
                out['blocks'] = self.filled(scene.blocks)
        finally:
            stop.set()
        if ticker:
            ticker.join()
        if extra:
            extra.wait()
        return out

    def trace(self, scene, ticks=64):
        """Which of the scene's probes are true after each of the first ticks, as text."""
        self.build(scene)
        rows = []
        for _ in range(ticks):
            before, _t = self.game_time()
            self.ask('tick step 1')
            while self.game_time()[0] == before:
                pass
            said = [l for l in self.ask(*(f'execute if {p}' for p in scene.probes)) if 'Test ' in l]
            if len(said) != len(scene.probes):  # (Pumpkin does not say each time that a test failed.)
                said = [''.join(self.ask(f'execute if {p}')) for p in scene.probes]
            rows.append(''.join('1' if 'passed' in l else '0' for l in said))
        return rows

    def look_later(self, scene):
        self.build(scene)
        start = self.game_time()[0]
        self.ask('tick unfreeze')
        time.sleep(30)
        self.ask('tick freeze')
        places, may_be = scene.later
        said = self.ask(*(f'execute if {p}' for p in may_be))
        return {'ticks': self.game_time()[0] - start, 'so': sum('passed' in l for l in said), 'of': places}


# ---- run and check ----

def results(work, sub):
    d = os.path.join(work, sub)
    os.makedirs(d, exist_ok=True)
    return d

def each(field, scenes, seconds, use):
    """Call use(name, scene) for scenes on one server with watchers over them; one that fails is
    noted and the server started again."""
    out, up = {}, False
    try:
        for name in scenes:
            try:
                if not up:
                    field.start()
                    field.players(WATCHERS, 'hover:45', seconds)
                    time.sleep(12)
                    up = True
                out[name] = use(name, SCENES[name])
            except Exception as e:
                out[name] = {'error': str(e)[-300:]}
                if field.srv.p.poll() is None:
                    field.srv.p.kill()
                field.stop()
                up = False
                time.sleep(3)
            print(time.strftime('%H:%M:%S'), field.name, name, out[name] if isinstance(out[name], dict) else '', flush=True)
    finally:
        field.stop()
    return out

def run(work, servers, scenes, rounds, minutes):
    t0 = time.time()
    for r in range(rounds):
        order = servers[r % len(servers):] + servers[:r % len(servers)]
        for s in order:
            path = os.path.join(results(work, 'stress'), f'{r + 1}-{s}.json')
            old = {}
            if os.path.exists(path):
                with open(path) as f:
                    old = json.load(f)
            field = Field(work, s)
            # What was measured before may have been another build.
            if old.get('about') != field.about['about']:
                old = {'about': field.about['about']}
            todo = [n for n in scenes if n not in old]
            if not todo:
                continue
            if minutes and time.time() - t0 > minutes * 60:
                print('out of time, run again for the rest')
                sys.exit(3)
            new, _ = compare.undisturbed(lambda: each(field, todo, 60 * len(todo) + 60, lambda n, scene: field.measure(scene)))
            with open(path, 'w') as f:
                json.dump(old | new, f, indent=1)

def check(work, servers, scenes):
    def look(name, scene):
        out = {}
        if scene.probes:
            out['ticks'] = field.trace(scene)
        if scene.later:
            out['later'] = field.look_later(scene)
        return out
    scenes = [n for n in scenes if SCENES[n].probes or SCENES[n].later]
    for s in servers:
        field = Field(work, s)
        got = each(field, scenes, 120 * len(scenes), look)
        path = os.path.join(results(work, 'stress'), f'check-{s}.json')
        if os.path.exists(path):
            with open(path) as f:
                got = json.load(f) | got
        with open(path, 'w') as f:
            json.dump(got, f, indent=1)
    for n, r in same_ticks(work, servers).items():
        print(n, r)

def same_ticks(work, servers):
    """What `check` found: {scene: {server: {ticks just as in vanilla, of how many, later}}}."""
    seen, out = {}, {}
    for s in {'vanilla', *servers}:
        path = os.path.join(work, 'stress', f'check-{s}.json')
        if os.path.exists(path):
            with open(path) as f:
                seen[s] = json.load(f)
    for s, got in seen.items():
        for n, r in got.items():
            right = seen.get('vanilla', {}).get(n, {}).get('ticks')
            if n in SCENES and right and r.get('ticks'):
                out.setdefault(n, {}).setdefault(s, {})['same'] = [sum(a == b for a, b in zip(r['ticks'], right)), len(right)]
            if n in SCENES and r.get('later'):
                out.setdefault(n, {}).setdefault(s, {})['later'] = [r['later']['so'], r['later']['of']]
    return out


# ---- report ----

GROUPS = [
    ('Redstone and other machines', 'tick_ms', ['calm', 'contraption', 'dust', 'repeaters', 'pistons', 'bulbs', 'hoppers', 'storage', 'furnaces', 'streams', 'carts', 'crops']),
    ('Crowds of mobs', 'tick_ms', ['herd', 'crowd', 'siege', 'village']),
    ('Blasts, sand and floods', 'worst_ms', ['tnt_100', 'tnt_1000', 'sand', 'flood']),
    ('Building', 'cpu_pct', ['edits', 'builders']),
]
WHAT = {
    'tick_ms': 'Average time per tick. A server that cannot keep up runs slower than the 20 ticks a second the game should have: then the speed it reached stands behind.',
    'worst_ms': 'The slowest tick of all, which is the hitch players feel. The second table has the CPU over the first 12 seconds.',
    'cpu_pct': "CPU in percent of one core. (Flint carries out commands and clicks between its ticks and the others within them, so times per tick would not be fair here.)",
}

def collect(work, servers, rounds, where):
    with open(os.path.join(work, 'servers.json')) as f:
        about = json.load(f)
    doc = {'date': datetime.date.today().isoformat(), 'minecraft': compare.supported_version(), 'where': where, 'machine': compare.machine(), 'system': compare.system(), 'rounds': rounds,
           'servers': {s: about[s]['about'] for s in servers}, 'results': {}, 'failed': []}
    for s in servers:
        seen = {}
        for r in range(1, rounds + 1):
            path = os.path.join(work, 'stress', f'{r}-{s}.json')
            if not os.path.exists(path):
                continue
            with open(path) as f:
                for name, got in json.load(f).items():
                    if name == 'about':
                        continue
                    # (A server that cannot reach some web service of its maker says so whenever it likes.)
                    wrong = got.get('error') or [l for l in got.get('wrong', []) if 'UnknownHostException' not in l]
                    if wrong:
                        doc['failed'].append(f"{compare.NAMES[s]}, round {r}, {name}: {wrong}")
                    if 'error' not in got and name in SCENES:
                        for m, v in got.items():
                            if m != 'wrong':
                                seen.setdefault(name, {}).setdefault(m, []).append(v)
        # Each number: the median of the rounds, the lowest and the highest.
        doc['results'][s] = {n: {m: [round(statistics.median(v), 2), min(v), max(v)] for m, v in ms.items()} for n, ms in seen.items()}
    doc['check'] = same_ticks(work, servers)
    return doc

def not_done(doc, name, s):
    """Why a server's number is not for the same work as the others'."""
    if SCENES[name].soon_over and doc['results'][s][name].get('alive', [0])[0] > 0:
        return 'not finished'
    later = {k: r['later'][0] for k, r in doc['check'].get(name, {}).items() if 'later' in r}
    if later.get(s, 0) < later.get('vanilla', 0) / 2:
        return 'work not done'

def cell(metric, r, why):
    v = r[metric][0]
    text = f'{v:,.0f} %' if metric == 'cpu_pct' else f'{v:,.1f} ms' if v < 100 else f'{v:,.0f} ms'
    tps = r['tps'][0]
    return text + (f' ({why})' if why else f' ({tps:.1f} ticks a second)' if tps < 19 else '')

def row(doc, n, metric):
    """One scene: ({server: its numbers}, {server: why its number does not count}, who kept up and
    did the work, with the number of each)."""
    got = {s: doc['results'][s].get(n) for s in SERVERS if s in doc['results']}
    # (Whoever falls behind has not done the work: it cannot be the best.)
    why = {s: not_done(doc, n, s) for s, r in got.items() if r}
    return got, why, {s: r[metric][0] for s, r in got.items() if r and r['tps'][0] >= 19 and not why[s]}

def lost(doc):
    """The scenes in which another server was better than Flint, and who: ([(title, servers)], how
    many scenes there are)."""
    out, scenes = [], 0
    for _, metric, names in GROUPS:
        for n in names:
            got, _, kept_up = row(doc, n, metric)
            scenes += any(got.values())
            better = [s for s, v in kept_up.items() if s != 'flint' and v < kept_up.get('flint', float('inf'))]
            if better:
                out.append((SCENES[n].title, better))
    return out, scenes

def table(doc, names, metric):
    servers = [s for s in SERVERS if s in doc['results']]
    out = ['| | ' + ' | '.join(compare.NAMES[s] for s in servers) + ' |', '|---|' + '---:|' * len(servers)]
    for n in names:
        got, why, kept_up = row(doc, n, metric)
        if not any(got.values()):
            continue
        best = min(kept_up.values(), default=None)
        cells = ['failed' if not got[s] else f'**{cell(metric, got[s], why[s])}**' if kept_up.get(s) == best and best is not None else cell(metric, got[s], why[s]) for s in servers]
        out.append(f'| {SCENES[n].title} | ' + ' | '.join(cells) + ' |')
    return '\n'.join(out)

LATER = {'furnaces': 'furnaces that made 3 or 4 ingots in 30 seconds', 'crops': 'plants that have grown after 30 seconds'}

def work_done(doc):
    """What was left at the end of a scene, for those where it can be counted."""
    servers = [s for s in SERVERS if s in doc['results']]
    out = ['| | ' + ' | '.join(compare.NAMES[s] for s in servers) + ' |', '|---|' + '---:|' * len(servers)]
    for n, scene in SCENES.items():
        found = doc['check'].get(n, {})
        for key, label in (('same', 'ticks just as in vanilla'), ('later', LATER.get(n))):
            if any(key in r for r in found.values()):
                out.append(f'| {scene.title}: {label} | ' + ' | '.join('{} of {}'.format(*found[s][key]) if key in found.get(s, {}) else 'n/a' for s in servers) + ' |')
        for m, label in (('alive', {'tnt': 'TNT still to go off', 'falling_block': 'blocks still falling'}.get(scene.alive[0], 'still there') if scene.alive else ''), ('blocks', 'blocks there at the end')):
            v = {s: doc['results'][s].get(n, {}).get(m) for s in servers}
            if any(v.values()):
                out.append(f'| {scene.title}: {label} | ' + ' | '.join(f'{v[s][0]:,.0f}' if v[s] else 'n/a' for s in servers) + ' |')
    return '\n'.join(out)

def page(doc, where, others):
    """The page of one machine. `others`: the machines that have one too."""
    parts = []
    for title, metric, names in GROUPS:
        parts.append(f'## {title}\n\n{WHAT[metric]}\n\n{table(doc, names, metric)}')
        if metric == 'worst_ms':
            parts.append(table(doc, names, 'cpu_pct'))
    versions = '\n'.join(f'- **{compare.NAMES[s]}:** {a}' for s, a in doc['servers'].items())
    failed = ''.join(f'\n- {w}' for w in doc['failed'])
    failed = f'\n\nWhat went wrong:\n{failed}' if failed else ''
    folder = 'stress' + ('' if where == compare.HOME else '/' + where)
    elsewhere = ''.join(f'\nThe same on {compare.WHERE[o]}: [{name}]({name}).' for o in others for name in [compare.page_name(o, 'stress')])
    return f"""# Stress scenes{'' if where == compare.HOME else f': {compare.WHERE[where]}'}

Big machines, blasts, floods and crowds on Flint and other servers. This page is written
by [`tools/benchmarks/stress.py`](../tools/benchmarks/stress.py); the numbers behind it, with memory and data sent, are in
[`{folder}/`]({folder}). How the servers do with many players is on the [benchmark page]({compare.page_name(where)}).{elsewhere}

Measured on {doc['date']}, Minecraft {doc['minecraft']}, {doc['rounds']} {'round' if doc['rounds'] == 1 else 'rounds (the tables show the median)'}:

{versions}

A server keeps up with the game as long as a tick takes less than 50 ms. The best of each row that
kept up is bold.

{chr(10).join(p + chr(10) for p in parts)}
## Did they all do the same work?

Two kinds of proof: machines are run tick by tick and their blocks compared with vanilla's after
each of 64 ticks, and what is left at the end of a scene is counted. Blasts and mobs have chance
in them, so small differences there are normal.

{work_done(doc)}{failed}

## How it is measured

- Every scene is built by commands on a superflat world around the spawn point, while the game is
  frozen, and ten players in creative mode hover 45 blocks over it.
- Lasting scenes run for {WARM_S} seconds and are then measured for {SAMPLE_S}. A blast or a flood is done
  once to warm up, and measured from its first tick the second time.
- Times per tick come from each server's own `tick query`, CPU from the system.
- One server runs all scenes in a row, so Java has compiled most of what it needs. All servers use
  their default settings. Paper's leave out some of the work for mobs far from players and set
  off at most 100 TNT a tick, which spreads a big blast out.
- "Work not done": the check above found less than half of what vanilla got done.
- **Not here:** Folia and Canvas have no `tick` command to freeze and step the game with, and Minestom
  has no redstone, mobs or blasts of its own.
- **Same machine:** {doc['machine']}{', ' + doc['system'] if 'system' in doc else ''}, {compare.WHERE[where]}.
  Players and server share it.

To run it yourself: `tools/benchmarks/compare.py setup`, then `tools/benchmarks/stress.py check`, `run` and `report`.
"""

def write_pages():
    docs = {w: found[0] for w in compare.WHERE if (found := compare.results_of(w, 'stress'))}
    for w, doc in docs.items():
        with open(os.path.join(REPO, 'docs', compare.page_name(w, 'stress')), 'w') as f:
            f.write(page(doc, w, [o for o in docs if o != w]))

def report(work, servers, rounds, where):
    doc = collect(work, servers, rounds, where)
    with open(os.path.join(compare.folder_of(where, 'stress'), doc['date'] + '.json'), 'w') as f:
        json.dump(doc, f, indent=1)
        f.write('\n')
    write_pages()
    better, scenes = lost(doc)
    print(f'Flint is the best in {scenes - len(better)} of {scenes} scenes.' + ''.join(f"\n- {title}: {', '.join(who)}" for title, who in better))


def main():
    a = sys.argv[1:]
    if not a or a[0] not in ('run', 'check', 'report', 'page', 'list') or len(a) % 2 == 0:
        sys.exit(__doc__)
    opts = {'--work': os.path.expanduser('~/flint-bench'), '--servers': ','.join(SERVERS), '--scenes': ','.join(SCENES), '--rounds': '3', '--minutes': '0', '--machine': compare.HOME}
    for k, v in zip(a[1::2], a[2::2]):
        if k not in opts:
            sys.exit(__doc__)
        opts[k] = v
    work, servers, scenes = os.path.abspath(opts['--work']), opts['--servers'].split(','), opts['--scenes'].split(',')
    if opts['--machine'] not in compare.WHERE:
        sys.exit(f"--machine is one of {', '.join(compare.WHERE)} (WHERE in compare.py has them)")
    if a[0] in ('run', 'check'):
        compare.use_port(work, '')
        with open(os.path.join(work, 'servers.json')) as f:
            known = json.load(f)
        servers = [s for s in servers if s in known]
    if a[0] == 'run':
        if not shutil.which('ss'):
            sys.exit('needs `ss` (Ubuntu: apt-get install iproute2)')
        run(work, servers, scenes, int(opts['--rounds']), float(opts['--minutes']))
    elif a[0] == 'check':
        check(work, servers, scenes)
    elif a[0] == 'report':
        report(work, servers, int(opts['--rounds']), opts['--machine'])
    elif a[0] == 'page':
        write_pages()
    else:
        for n, s in SCENES.items():
            print(f'{n:12} {s.title}')

if __name__ == '__main__':
    main()
