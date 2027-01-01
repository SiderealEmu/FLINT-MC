"""What the scenes of stress.py are made of: big machines, blasts, floods and crowds, built by commands on a superflat
world. (tools/profiled_build.py plays them too, on every system: nothing here may need Linux.)"""

Y = -60  # the first block above a flat world's ground
LOW, HIGH = -96, 95  # the field, in x and z
TOP = Y + 27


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
