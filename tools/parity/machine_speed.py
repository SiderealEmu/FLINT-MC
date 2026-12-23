#!/usr/bin/env python3
"""How long machines take: the same redstone, pistons, hoppers, water... on vanilla and on Flint,
timed by `/tick sprint`.

  python3 machine_speed.py <name>=<rcon port>:<server log> ... [-r rounds] [-c case,...]

Servers: flat world, RCON password `parity`, `pause_when_empty_seconds` 0, nobody online. Each case
is built once in a field of 96 by 96 blocks and then sprints a few times. What counts is the
median time of a tick, less that of the empty field. (Java compiles while it runs: give it
5 rounds or more.)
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


def repeaters():
    for x, z in grid(16, 2):
        yield f'fill {x + 2} {Y} {z} {x + 13} {Y} {z} repeater[facing=west]'
        yield from clock(x, z)


def lamps():
    for x, z in grid(6, 6):
        yield f'setblock {x + 2} {Y} {z} redstone_lamp'
        yield from clock(x, z)


def pistons():
    for x, z in grid(6, 3):
        yield f'setblock {x + 2} {Y} {z} piston[facing=up]'
        yield from clock(x, z)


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


# name: (what builds it, ticks of a sprint, built anew for each sprint)
CASES = {
    'nothing': (lambda: [], 400, False),
    'dust': (dust, 200, False),
    'dust_field': (dust_field, 100, False),
    'repeaters': (repeaters, 200, False),
    'lamps': (lamps, 200, False),
    'pistons': (pistons, 200, False),
    'hopper_rings': (hopper_rings, 400, False),
    'hoppers_empty': (hoppers_empty, 400, False),
    'hoppers_full': (hoppers_full, 400, False),
    'hall_and_pistons': (hall_and_pistons, 400, False),
    'furnaces_cold': (furnaces_cold, 400, False),
    'furnaces': (furnaces, 400, False),
    'comparators': (comparators, 400, False),
    'water': (water, 80, True),
    'sand': (sand, 60, True),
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


def main():
    args = sys.argv[1:]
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


if __name__ == '__main__':
    main()
