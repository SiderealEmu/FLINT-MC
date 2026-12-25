#!/usr/bin/env python3
"""How long machines take: the same redstone, pistons, hoppers, water... on vanilla and on Flint,
timed by `/tick sprint`.

  python3 machine_speed.py <name>=<rcon port>:<server log> ... [-r rounds] [-c case,...]

Servers: flat world, RCON password `parity`, `pause_when_empty_seconds` 0, nobody online. Each case
is built once in a field of 96 by 96 blocks and then sprints a few times. What counts is the
median time of a tick, less that of the empty field. (Java compiles while it runs: give it
5 rounds or more.)

With `-w` it is the slowest tick instead, the hitch that players feel: the game stands still and
goes on tick by tick, each with a time of its own. (The median of the rounds; behind it, which
tick that was.)
"""
import os, re, statistics, sys, time

Y = -60  # the first block above a flat world's ground


def grid(dx, dz, x0=2, z0=2, w=94):
    return [(x, z) for x in range(x0, w - dx + 2, dx) for z in range(z0, w - dz + 2, dz)]


def clock(x, z, y=Y):
    """Two observers that watch each other: the one at x gives its signal to x - 1, the other to x + 2."""
    return [f'setblock {x} {y} {z} observer[facing=east]', f'setblock {x + 1} {y} {z} observer[facing=west]']


def dust():
    for x, z in grid(32, 3):
        yield f'fill {x} {Y} {z} {x + 13} {Y} {z} redstone_wire'
        yield f'fill {x + 16} {Y} {z} {x + 29} {Y} {z} redstone_wire'
        yield from clock(x + 14, z)


def dust_field():
    for x, z in grid(12, 12):
        yield f'fill {x} {Y} {z} {x + 7} {Y} {z + 7} redstone_wire'
        yield from clock(x + 8, z + 4)


def dust_works():
    # Dust with others listening: lamps along it, repeaters out of it, a torch at its end.
    for x, z in grid(14, 7):
        yield f'fill {x} {Y} {z} {x + 9} {Y} {z} redstone_wire'
        yield from clock(x + 10, z)
        for i in (1, 4, 7):
            yield f'setblock {x + i} {Y} {z + 1} repeater[facing=north]'
            yield f'setblock {x + i} {Y} {z - 1} redstone_lamp'
        yield f'fill {x} {Y} {z + 2} {x + 8} {Y} {z + 3} redstone_wire'
        yield f'setblock {x + 9} {Y} {z + 2} stone'
        yield f'setblock {x + 10} {Y} {z + 2} redstone_wall_torch[facing=east]'


def repeaters():
    for x, z in grid(16, 2):
        yield f'fill {x + 2} {Y} {z} {x + 13} {Y} {z} repeater[facing=west]'
        yield from clock(x, z)


def lamps():
    for x, z in grid(6, 6):
        yield f'setblock {x + 2} {Y} {z} redstone_lamp'
        yield from clock(x, z)


def bulbs():
    """Copper bulbs that go on and off, a second for both."""
    for x, z in grid(6, 6):
        yield f'setblock {x + 2} {Y} {z} copper_bulb'
        yield from clock(x, z)


def pistons():
    for x, z in grid(6, 3):
        yield f'setblock {x + 2} {Y} {z} piston[facing=up]'
        yield from clock(x, z)


def slime_pistons():
    """Pistons that push rows of ten blocks and pull them back."""
    for x, z in grid(17, 4):
        yield f'fill {x + 3} {Y - 1} {z} {x + 13} {Y - 1} {z} obsidian'
        yield f'setblock {x + 2} {Y} {z} sticky_piston[facing=east]'
        yield f'fill {x + 3} {Y} {z} {x + 12} {Y} {z} slime_block'
        yield f'setblock {x + 1} {Y} {z + 1} comparator[facing=south]'
        yield f'setblock {x + 1} {Y} {z} stone'
        yield f'setblock {x + 1} {Y} {z + 2} copper_bulb'
        yield from clock(x + 2, z + 2)


def hopper_rings():
    for x, z in grid(3, 3):
        item = '{Items:[{Slot:0b,id:"minecraft:stone",count:32}]}'
        yield f'setblock {x} {Y} {z} hopper[facing=east]{item}'
        yield f'setblock {x + 1} {Y} {z} hopper[facing=south]{item}'
        yield f'setblock {x + 1} {Y} {z + 1} hopper[facing=west]{item}'
        yield f'setblock {x} {Y} {z + 1} hopper[facing=north]{item}'


def hoppers_empty():
    yield f'fill 2 {Y} 2 50 {Y} 50 hopper[facing=down]'


def hoppers_full():
    # Chests above and below that have nothing to give and no room: a storage hall at rest.
    for x in range(2, 90, 2):
        yield f'fill {x} {Y} 2 {x} {Y} 90 chest[facing=west]{{Items:[]}}'
        yield f'fill {x} {Y + 1} 2 {x} {Y + 1} 90 hopper[facing=down]'
        yield f'fill {x} {Y + 2} 2 {x} {Y + 2} 90 chest[facing=west]'


def hall_and_pistons():
    # The same with a few machines at work beside it, which make and take away block entities.
    for x in range(2, 90, 2):
        yield f'fill {x} {Y} 2 {x} {Y} 70 chest[facing=west]{{Items:[]}}'
        yield f'fill {x} {Y + 1} 2 {x} {Y + 1} 70 hopper[facing=down]'
        yield f'fill {x} {Y + 2} 2 {x} {Y + 2} 70 chest[facing=west]'
    for x in range(2, 90, 6):
        yield f'setblock {x + 2} {Y} 80 piston[facing=up]'
        yield from clock(x, 80)


def furnaces_cold():
    for x in range(2, 90, 3):
        yield f'fill {x} {Y} 2 {x} {Y} 60 furnace'


def furnaces():
    for x in range(2, 90, 3):
        yield f'fill {x} {Y} 2 {x} {Y} 60 furnace{{Items:[{{Slot:0b,id:"minecraft:raw_iron",count:64}},{{Slot:1b,id:"minecraft:coal",count:64}}]}}'


def comparators():
    for x, z in grid(6, 4):
        yield f'setblock {x} {Y} {z} hopper[facing=south]{{Items:[{{Slot:0b,id:"minecraft:stone",count:16}}]}}'
        yield f'setblock {x} {Y} {z + 1} hopper[facing=north]'
        yield f'setblock {x + 1} {Y} {z} comparator[facing=west]'
        yield f'fill {x + 2} {Y} {z} {x + 4} {Y} {z} redstone_wire'


def water():
    for x, z in grid(12, 12):
        yield f'setblock {x + 5} {Y + 6} {z + 5} stone'
        yield f'setblock {x + 5} {Y + 7} {z + 5} water'


def sand():
    yield f'fill 2 {Y + 20} 2 33 {Y + 23} 33 sand'
    yield f'fill 2 {Y + 24} 2 33 {Y + 24} 33 sand'


def many(kind, data, step=2, up=0.0, more=lambda i: ''):
    """The same thing every so many blocks."""
    for i, (x, z) in enumerate(grid(step, step)):
        yield f'summon {kind} {x + 0.5} {Y + up} {z + 0.5} {{{data}{more(i)}}}'


def items():
    """Full stacks, which do not join, lying about."""
    return many('item', 'Item:{id:"minecraft:stone",count:64},Age:-32768s')


def items_piled():
    """The same number in a few heaps: a farm that nobody empties."""
    for x, z in grid(24, 24):
        for i in range(140):
            yield f'summon item {x + 0.3 + i % 7 / 10} {Y} {z + 0.3 + i // 7 % 7 / 10} {{Item:{{id:"minecraft:stone",count:64}},Age:-32768s}}'


def items_streams():
    """Items carried round and round: water that flows to a place where a bubble column lifts them."""
    for x, z in grid(9, 6):
        yield f'fill {x} {Y} {z} {x + 8} {Y + 1} {z + 2} stone'
        yield f'fill {x + 1} {Y + 1} {z + 1} {x + 7} {Y + 1} {z + 1} water'
        for i in range(6):
            yield f'summon item {x + 1.5 + i} {Y + 1.5} {z + 1.5} {{Item:{{id:"minecraft:stone",count:64}},Age:-32768s}}'


def fields(water=True):
    """Wheat on wet farmland, with a ditch in the middle of every nine rows, growing thirty times faster."""
    yield 'gamerule random_tick_speed 100'
    yield f'fill 0 {Y - 1} 0 95 {Y - 1} 95 farmland[moisture=7]'
    yield f'fill 0 {Y} 0 95 {Y} 95 wheat'
    for z in range(4, 96, 9) if water else ():
        yield f'fill 0 {Y} {z} 95 {Y} {z} air'
        yield f'fill 0 {Y - 1} {z} 95 {Y - 1} {z} water'


def orbs():
    return many('experience_orb', 'Age:-32768s,Count:1', more=lambda i: f',Value:{i % 40 + 1}')


def arrows():
    return many('arrow', 'life:-30000s,pickup:1b')


def stands():
    return many('armor_stand', '')


def boats():
    return many('oak_boat', '', 3)


def carts():
    for z in range(2, 94, 3):
        yield f'fill 2 {Y} {z} 93 {Y} {z} rail[shape=east_west]'
    for x, z in grid(3, 3):
        yield f'summon minecart {x + 0.5} {Y} {z + 0.5}'


def carts_rolling():
    """Round and round on powered rails."""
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


def tnt():
    """A block of TNT, lit at one side."""
    yield f'fill 40 {Y} 40 49 {Y + 5} 49 tnt'
    yield f'setblock 39 {Y} 45 redstone_block'


def tnt_cannon():
    """Many that fly through each other's blasts and break nothing (they are in water)."""
    yield f'fill 30 {Y} 30 60 {Y + 3} 60 water'
    for i in range(400):
        yield f'summon tnt {40.5 + i % 10} {Y + 1} {40.5 + i // 10 % 10} {{fuse:{20 + i % 40}s}}'


# name: (what builds it, ticks of a sprint, built anew for each sprint)
CASES = {
    'nothing': (lambda: [], 400, False),
    'dust': (dust, 200, False),
    'dust_field': (dust_field, 100, False),
    'dust_works': (dust_works, 200, False),
    'repeaters': (repeaters, 200, False),
    'lamps': (lamps, 200, False),
    'bulbs': (bulbs, 240, False),
    'pistons': (pistons, 200, False),
    'slime_pistons': (slime_pistons, 240, False),
    'hopper_rings': (hopper_rings, 400, False),
    'hoppers_empty': (hoppers_empty, 400, False),
    'hoppers_full': (hoppers_full, 400, False),
    'hall_and_pistons': (hall_and_pistons, 400, False),
    'furnaces_cold': (furnaces_cold, 400, False),
    'furnaces': (furnaces, 400, False),
    'comparators': (comparators, 400, False),
    'water': (water, 80, True),
    'sand': (sand, 60, True),
    'items': (items, 400, False),
    'items_piled': (items_piled, 200, False),
    'items_streams': (items_streams, 200, False),
    'fields': (fields, 200, True),
    'fields_dry': (lambda: fields(False), 200, True),
    'orbs': (orbs, 200, False),
    'arrows': (arrows, 400, False),
    'stands': (stands, 400, False),
    'boats': (boats, 200, False),
    'carts': (carts, 200, False),
    'carts_rolling': (carts_rolling, 200, False),
    'tnt': (tnt, 160, True),
    'tnt_cannon': (tnt_cannon, 65, True),
}


class Server:
    def __init__(self, port, log):
        from vanilla_run import Rcon
        self.rcon, self.log = Rcon(port, 'parity'), log
        self.at = os.path.getsize(log)
        for c in ('gamerule spawn_mobs false', 'gamerule random_tick_speed 0', 'gamerule max_block_modifications 1000000', 'forceload add 0 0 95 95'):
            self.rcon.cmd(c)
        time.sleep(3)

    def clear(self):
        self.rcon.cmd('gamerule random_tick_speed 0')
        for y in range(Y, Y + 32, 4):
            self.rcon.cmd(f'fill 0 {y} 0 95 {y + 3} 95 air strict')
        self.rcon.cmd(f'fill 0 {Y - 1} 0 95 {Y - 1} 95 stone')
        self.rcon.cmd('kill @e[type=!player]')

    def sprint(self, ticks):
        self.at = os.path.getsize(self.log)
        self.rcon.cmd(f'tick sprint {ticks}')
        until = time.time() + 120
        while time.time() < until:
            time.sleep(0.02)
            with open(self.log, 'rb') as f:
                f.seek(self.at)
                got = re.search(rb'or ([\d.]+) ms per tick', f.read())
            if got:
                return float(got[1])
        sys.exit('the sprint did not end')

    def slowest(self, ticks):
        """The time of the slowest of so many ticks, and which it was."""
        return max((self.sprint(1), i) for i in range(1, ticks + 1))


def main():
    args = sys.argv[1:]
    if '-w' in args:
        return worst(args)
    opts = {a: args[args.index(a) + 1] for a in ('-r', '-c') if a in args}
    servers = {a.split('=')[0]: a.split('=')[1].split(':', 1) for a in args if '=' in a}
    servers = {name: Server(int(port), log) for name, (port, log) in servers.items()}
    cases = opts['-c'].split(',') if '-c' in opts else list(CASES)
    rounds = int(opts.get('-r', 5))
    print(f'{"ms a tick":14}' + ''.join(f'{n:>12}' for n in servers), flush=True)
    empty = {}
    for case in dict.fromkeys(['nothing'] + cases):
        build, ticks, anew = CASES[case]
        took = {n: [] for n in servers}
        for n, s in servers.items():
            s.clear()
        for r in range(rounds):
            for n, s in servers.items():
                if anew and r:
                    s.clear()
                if anew or not r:
                    for c in build():
                        said = s.rcon.cmd(c)
                        if r == 0 and ('rror' in said or 'nknown' in said or 'xpected' in said):
                            print(n, c, said)
                took[n].append(s.sprint(ticks))
        mid = {n: statistics.median(t) for n, t in took.items()}
        if case == 'nothing':
            empty = mid
        print(f'{case:14}' + ''.join(f'{v - (0 if case == "nothing" else empty[n]):12.3f}' for n, v in mid.items()), flush=True)
    for s in servers.values():
        s.clear()


def worst(args):
    servers = {a.split('=')[0]: Server(int(a.split('=')[1].split(':', 1)[0]), a.split(':', 1)[1]) for a in args if '=' in a}
    cases = args[args.index('-c') + 1].split(',') if '-c' in args else [n for n, c in CASES.items() if c[2]]
    rounds = int(args[args.index('-r') + 1]) if '-r' in args else 5
    print(f'{"slowest, ms":14}' + ''.join(f'{n:>18}' for n in servers), flush=True)
    for case in cases:
        build, ticks, _ = CASES[case]
        took = {n: [] for n in servers}
        for _ in range(rounds):
            for n, s in servers.items():
                s.clear()
                s.rcon.cmd('tick freeze')
                for c in build():
                    s.rcon.cmd(c)
                took[n].append(s.slowest(ticks))
                s.rcon.cmd('tick unfreeze')
        mid = {n: sorted(t)[len(t) // 2] for n, t in took.items()}
        print(f'{case:14}' + ''.join(f'{f"{v:.1f} ({i})":>18}' for v, i in mid.values()), flush=True)
    for s in servers.values():
        s.clear()


if __name__ == '__main__':
    main()
