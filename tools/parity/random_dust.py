#!/usr/bin/env python3
"""Make random redstone scenarios for tools/parity/run.sh: dust over two layers, pistons that
want the same blocks, repeaters and lamps, with levers thrown a few times.

usage: random_dust.py OUT_DIR COUNT FIRST_SEED

Every scenario gets its own origin (64 blocks apart, by its number in the run), so use a fresh
world for another run. Odd ones also hold observers and torches. In a world with
`redstone_experiments` some signals start in a random direction: where a scenario differs, run
Flint a few times more and look whether vanilla's outcome is one of them.
"""
import os, random, sys

OUT, COUNT, FIRST = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
SIDES = {"north": (0, -1), "south": (0, 1), "west": (-1, 0), "east": (1, 0)}
H = list(SIDES)
N = 11


def layout(r, pure):
    g = {}
    for x in range(N):
        for z in range(N):
            v = r.random()
            at = (x, -60, z)
            if v < 0.50:
                g[at] = "redstone_wire"
            elif v < 0.60:
                g[at] = "stone"
                if r.random() < 0.6:
                    g[(x, -59, z)] = "redstone_wire"
            elif v < 0.66:
                g[at] = "redstone_lamp"
            elif v < 0.84:
                g[at] = "%s[facing=%s]" % (r.choice(["piston", "sticky_piston", "sticky_piston"]), r.choice(H))
            elif v < 0.90:
                g[at] = "repeater[facing=%s,delay=%d]" % (r.choice(H), r.randint(1, 3))
            elif v < 0.93 and not pure:
                g[at] = "observer[facing=%s]" % r.choice(H)
            elif v < 0.95 and not pure:
                g[at] = "redstone_torch"
            elif v < 0.97:
                g[at] = "glass"
    # Up to three inputs, each a lever behind a repeater.
    levers = []
    for _ in range(3):
        x, z = r.randint(1, N - 2), r.randint(1, N - 2)
        d = r.choice(H)
        lx, lz = x + SIDES[d][0], z + SIDES[d][1]
        if any(abs(x - a) + abs(z - b) < 3 for a, _, b in levers):
            continue
        g[(x, -60, z)] = "repeater[facing=%s]" % d
        g[(lx, -60, lz)] = "lever"
        g.pop((x, -59, z), None)
        g.pop((lx, -59, lz), None)
        levers.append((lx, -60, lz))
    return g, [p for p, s in g.items() if s == "lever"]


def rank(s):
    return 0 if s in ("stone", "glass") else 1 if s == "lever" else 3 if s == "redstone_wire" else 2


def lever(p, on):
    return "set %d %d %d lever[face=floor,facing=north,powered=%s]" % (*p, "true" if on else "false")


os.makedirs(OUT, exist_ok=True)
for k in range(COUNT):
    r = random.Random(FIRST + k)
    g, levers = layout(r, k % 2 == 0)
    lines = ["# random dust, pistons and repeaters, seed %d" % (FIRST + k), "origin %d 0 640" % (3200 + 64 * k), "area -1 -61 -1 %d -57 %d" % (N, N)]
    for p in sorted(sorted(g, key=lambda p: (p[1], p[0], p[2])), key=lambda p: rank(g[p])):
        lines.append(lever(p, False) if g[p] == "lever" else "set %d %d %d %s" % (*p, g[p]))
    lines.append("step 6")
    on = set()
    for _ in range(5):
        p = r.choice(levers)
        on ^= {p}
        lines += [lever(p, p in on), "step 7"]
    with open(os.path.join(OUT, "random_%d.txt" % (FIRST + k)), "w") as f:
        f.write("\n".join(lines) + "\n")
