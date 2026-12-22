#!/usr/bin/env python3
"""Who fights whom: every kind of mob shut in a dark room with every other kind for ten seconds, on
vanilla and on Flint. What each has lost by then says who goes for whom, and how fast; how far
apart they stand says who keeps away from whom.

usage: pair_sweep.py run OUT_JSON RCON_PORT PASSWORD [runs=N] [mobs=a,b] [with=a,b] [wet=1] [data=SNBT] [first=SNBT] [kin=1]
       pair_sweep.py again OUT_JSON RCON_PORT PASSWORD pairs=VANILLA_JSON,FLINT_JSON [runs=N]   (only those that differ)
       pair_sweep.py compare VANILLA_JSON FLINT_JSON

`first` is data for the first of the two only, `kin` shuts each kind in with its own (a calf with a cow, say).

Both servers: a flat world, RCON on, nobody online. A run of all 3,403 pairs takes half a minute on Flint, a minute on vanilla.
"""
import collections, itertools, json, os, re, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE]
from behave_sweep import SETUP
from interact_sweep import save
from mob_sweep import types
from place_sweep import GROUND, SKIP, Stage

CELL, ROW = 8, 12
# (They leave their room, reach through its walls or do not fit in it.)
APART = ("ender_dragon", "giant", "warden", "wither", "vex", "enderman", "shulker", "ghast", "happy_ghast", "player", "mannequin", "armor_stand")
WHEN = (40, 100, 200)


def room(i):
    return (i % ROW - ROW // 2) * CELL + 4, (i // ROW - ROW // 2) * CELL + 4


class Rooms(Stage):
    def __init__(self, port, password, extra, wet, first=""):
        super().__init__(port, password, None, extra)
        self.first = first
        self.wet = wet
        for c in ("difficulty hard", "time set midnight", "gamerule max_entity_cramming 24", "forceload add -48 -48 63 63"):
            self.r.cmd(c)
        self.build()

    def build(self):
        r = self.r
        self.clear()
        for y in range(GROUND, GROUND + 6, 3):
            r.cmd(f"fill -48 {y} -48 48 {y + 2} 48 stone")
        for i in range(ROW * ROW):
            x, z = room(i)
            r.cmd(f"fill {x - 3} {GROUND} {z - 3} {x + 3} {GROUND + 4} {z + 3} air")
            if self.wet:
                r.cmd(f"fill {x - 3} {GROUND} {z - 3} {x + 3} {GROUND + 2} {z + 3} water")
        self.step(5)

    def empty(self):
        for _ in range(9):
            self.r.cmd("tp @e[type=!player] 0 -300 0")
            self.r.cmd("kill @e[type=!player]")
            self.step(20)
            if "failed" in self.r.cmd("execute if entity @e[type=!player]"):
                return

    def look(self):
        """{room and side: (health, x, z)} of all that live."""
        names = [re.findall(r'"([ab])(\d+)"', t) for t in self.r.cmd("execute as @e[tag=t] run data get entity @s Tags").split("has the following entity data: ")[1:]]
        health = [float(h) for h in re.findall(r"entity data: ([\d.E-]+)f", self.r.cmd("execute as @e[tag=t] run data get entity @s Health"))]
        pos = [[float(c) for c in p] for p in re.findall(r"entity data: \[(\S+)d, (\S+)d, (\S+)d\]", self.r.cmd("execute as @e[tag=t] run data get entity @s Pos"))]
        assert len(names) == len(health) == len(pos), (len(names), len(health), len(pos))
        # (Slimes come apart: the parts carry the tag.)
        out = {}
        for n, h, p in zip(names, health, pos):
            if n and h > 0:
                was = out.get(n[0])
                out[n[0]] = (h + (was[0] if was else 0), p[0], p[2])
        return out

    def run(self, pairs):
        """[[lost by a at each time, lost by b, how far apart]] for each pair"""
        self.empty()
        for i, (a, b) in enumerate(pairs):
            x, z = room(i)
            for side, t, dx in (("a", a, -2), ("b", b, 2)):
                self.r.cmd(f'summon {t} {x + dx + .5} {GROUND} {z + .5} {{Tags:["t","{side}{i}"],PersistenceRequired:1b{self.extra}{self.first if side == "a" else ""}}}')
        first, now = self.look(), 0
        rows = [[[], [], []] for _ in pairs]
        for at in WHEN:
            self.step(at - now)
            now, there = at, self.look()
            for i, row in enumerate(rows):
                a, b = there.get(("a", str(i))), there.get(("b", str(i)))
                for k, (side, m) in enumerate((("a", a), ("b", b))):
                    was = first.get((side, str(i)), (0,))[0]
                    row[k].append(round(was - m[0], 2) if m else "dead")
                row[2].append(round(((a[1] - b[1]) ** 2 + (a[2] - b[2]) ** 2) ** 0.5, 2) if a and b else None)
        return rows


def run(out, port, password, pairs, opts):
    found = json.load(open(out)) if os.path.exists(out) else {}
    rooms, started = Rooms(port, password, opts.get("data", ""), "wet" in opts, opts.get("first", "")), time.time()
    for n in range(int(opts.get("runs", 1))):
        for k in range(0, len(pairs), ROW * ROW):
            batch = pairs[k : k + ROW * ROW]
            for (a, b), row in zip(batch, rooms.run(batch)):
                found.setdefault(f"{a} {b}", []).append(row)
            print(f"run {n + 1}, {k + len(batch)} of {len(pairs)}: {time.time() - started:.0f} s", flush=True)
        save(out, found)
    rooms.empty()
    for c in ("tick unfreeze", "tick rate 20", "forceload remove all", "difficulty easy"):
        rooms.r.cmd(c)


def mean(xs):
    """The mean, and how far off it may be (squared)."""
    m = sum(xs) / len(xs)
    return m, (sum((x - m) ** 2 for x in xs) / max(1, len(xs) - 1) + 0.05) / len(xs)


def differences(a, b):
    """(how sure, pair, what)"""
    a, b, out = json.load(open(a)), json.load(open(b)), []
    for pair in a:
        x, y = a[pair], b.get(pair)
        if not y:
            continue
        for k, who in enumerate(pair.split(" ")):
            other = pair.split(" ")[1 - k]
            for j, at in enumerate(WHEN):
                # How often it was hurt by then, and how often it was dead.
                for what, f in (("hurt", lambda v: v == "dead" or v > 0), ("dead", lambda v: v == "dead")):
                    (p, u), (q, v) = (mean([float(f(r[k][j])) for r in rs]) for rs in (x, y))
                    if abs(p - q) > 0.2:
                        out.append((abs(p - q) / (u + v) ** 0.5, pair, f"{who} (with {other}) {what} by tick {at}: {p:.0%} | {q:.0%}"))
        for j, at in enumerate(WHEN):
            far = [[r[2][j] for r in rs if r[2][j] is not None] for rs in (x, y)]
            if min(map(len, far)) >= 3:
                (p, u), (q, v) = map(mean, far)
                out.append((abs(p - q) / (u + v) ** 0.5, pair, f"{pair} apart at tick {at}: {p:.1f} | {q:.1f}"))
    return sorted(out, reverse=True)


if __name__ == "__main__":
    if sys.argv[1] == "compare":
        sure = float(sys.argv[4]) if len(sys.argv) > 4 else 3.5
        odd = [d for d in differences(sys.argv[2], sys.argv[3]) if d[0] > sure]
        for z, pair, what in odd:
            print(f"{z:.1f} {what}")
        print(len(odd), "differences,", len({d[1] for d in odd}), "pairs")
    else:
        opts = dict(o.split("=", 1) for o in sys.argv[5:])
        kinds = [t for t, living in types() if living and t not in SKIP and t not in APART]
        some = opts["mobs"].split(",") if "mobs" in opts else kinds
        other = opts["with"].split(",") if "with" in opts else kinds
        pairs = sorted({tuple(sorted(p)) for p in itertools.product(some, other)})
        if "kin" in opts:
            pairs = [(t, t) for t in kinds]
        if sys.argv[1] == "again":
            odd = {d[1] for d in differences(*opts["pairs"].split(",")) if d[0] > float(opts.get("sure", 1.9))}
            pairs = [tuple(p.split(" ")) for p in sorted(odd)]
        run(sys.argv[2], int(sys.argv[3]), sys.argv[4], pairs, opts)
