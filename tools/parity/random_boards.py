#!/usr/bin/env python3
"""Write a scenario of random little redstone boards, each started by a repeater.

usage: random_boards.py SEED OUT.txt [boards per side, default 5]

Play it with tools/parity/run.sh like any other scenario. The boards stand on a place of
their own for each seed, so one vanilla world serves many.
"""
import random
import sys

SIZE, GAP = 8, 4
SIDES = ["north", "south", "east", "west"]


def pick(r):
    side, way = r.choice(SIDES), r.choice(SIDES + ["up", "down"])
    blocks = [
        (46, "redstone_wire"),
        (10, "stone"),
        (9, "repeater[facing=%s,delay=%d]" % (side, r.choice([1, 1, 2]))),
        (5, "comparator[facing=%s,mode=%s]" % (side, r.choice(["compare", "subtract"]))),
        (4, "redstone_torch"),
        (3, "redstone_wall_torch[facing=%s]" % side),
        (7, "piston[facing=%s]" % way),
        (5, "sticky_piston[facing=%s]" % way),
        (3, "slime_block"),
        (3, "observer[facing=%s]" % way),
        (3, "redstone_lamp"),
        (2, "glass"),
    ]
    return r.choices([b for _, b in blocks], [w for w, _ in blocks])[0]


def main():
    seed, out = int(sys.argv[1]), sys.argv[2]
    n = int(sys.argv[3]) if len(sys.argv) > 3 else 5
    r = random.Random(seed)
    pitch = SIZE + GAP
    lines = [
        "# %d random redstone boards, seed %d (random_boards.py)" % (n * n, seed),
        "origin %d 0 %d" % (seed % 50 * 160, 4096 + seed // 50 * 160),
        "area 0 -60 0 %d -56 %d" % (n * pitch - 1, n * pitch - 1),
    ]
    sources = []
    for i in range(n * n):
        x0, z0 = i // n * pitch + GAP // 2, i % n * pitch + GAP // 2
        full, upper = r.choice([0.5, 0.7, 0.9]), r.choice([0, 0.15, 0.35])
        for x in range(SIZE):
            for z in range(SIZE):
                # A block goes into the first cell, a repeater and a wire stand behind it.
                if z == 4 and x < 2:
                    continue
                if (x, z) != (2, 4) and r.random() >= full:
                    continue
                spec = "redstone_wire" if (x, z) == (2, 4) else pick(r)
                lines.append("set %d -60 %d %s" % (x0 + x, z0 + z, spec))
                if r.random() < upper:
                    lines.append("set %d -59 %d %s" % (x0 + x, z0 + z, pick(r)))
        lines.append("set %d -60 %d repeater[facing=west]" % (x0 + 1, z0 + 4))
        sources.append((x0, z0 + 4))
    lines.append("step 6")
    for block in ("redstone_block", "air"):
        lines += ["set %d -60 %d %s" % (x, z, block) for x, z in sources]
        lines.append("step 7")
    with open(out, "w") as f:
        f.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
