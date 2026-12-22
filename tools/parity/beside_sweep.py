#!/usr/bin/env python3
"""Every kind of mob left alone for half a minute in a room with something it may care about (crops, a chest,
a hive, turtle eggs, soul fire, a door...), on vanilla and on Flint: what it breaks, eats or changes, how much
of the time it is near it, how high it stands, what it has lost, whether it sits, sleeps or carries.

usage: beside_sweep.py run OUT_JSON GAME_PORT RCON_PORT PASSWORD [runs=N] [mobs=a,b] [beside=a,b] [data=SNBT] [ticks=N] [time=N]
       beside_sweep.py compare VANILLA_JSON FLINT_JSON [HOW_SURE]

Both servers: a flat world, RCON on, offline mode, nobody else online. Four players sit in closed cells above
the rooms: with nobody within 32 blocks mobs do not stroll. All 3,600 pairs take some three minutes a run.
"""
import json, os, re, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
import javabot
from behave_sweep import Watcher
from interact_sweep import save
from mob_sweep import flat, snbt, types
from place_sweep import GROUND, SKIP, Stage

CELL, ROW = 8, 10
ROOMS = ROW * ROW
APART = ("ender_dragon", "giant", "wither", "shulker", "ghast", "happy_ghast", "player", "mannequin", "armor_stand")
# What stands in the middle: [(x, y, z, block)] from the room's middle, or one block.
CROSS = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)]
FARM = lambda crop: [(x, -1, z, "farmland[moisture=7]") for x, z in CROSS] + [(x, 0, z, crop) for x, z in CROSS]
WALL = lambda block: [(0, y, z, block if (y, z) in ((0, 0), (1, 0)) else "stone") for y in range(5) for z in range(-3, 4)]
POOL = lambda block: [(x, -1, z, block) for x in (-1, 0, 1) for z in (-1, 0, 1)]
FIELD = lambda block: [(x, 0, z, block) for x, z in CROSS]
DOOR = [(0, y, z, "stone") for y in range(5) for z in range(-3, 4) if (y, z) not in ((0, 0), (1, 0))]
THINGS = {
    "nothing": [], "carrots": FARM("carrots[age=7]"), "wheat": FARM("wheat[age=7]"), "torchflower": FARM("torchflower_crop[age=1]"),
    "berries": FIELD("sweet_berry_bush[age=3]"), "grass": FIELD("short_grass"), "flowers": FIELD("dandelion"), "wither_roses": FIELD("wither_rose"),
    "hive": [(0, 0, 0, "bee_nest[honey_level=5]"), (1, 0, 0, "poppy"), (0, 0, 1, "poppy")],
    "chest": [(0, 0, 0, "chest")], "furnace": [(0, 0, 0, "furnace[lit=true]")], "bed": [(0, 0, 0, "red_bed[part=foot,facing=south]"), (0, 0, 1, "red_bed[part=head,facing=south]")],
    "turtle_eggs": [(x, -1, z, "sand") for x, z in CROSS] + FIELD("turtle_egg[eggs=4]"), "stones": FIELD("infested_stone"), "stone": FIELD("stone"),
    "pool": POOL("water"), "lava": POOL("lava"), "powder_snow": POOL("powder_snow"), "mud": POOL("mud"), "sand": POOL("sand"), "magma": POOL("magma_block"),
    "honey": POOL("honey_block"), "soul_sand": POOL("soul_sand"),
    "soul_fire": [(0, -1, 0, "soul_sand"), (0, 0, 0, "soul_fire")], "soul_torch": [(0, 0, 0, "soul_torch")], "warped_fungus": [(0, 0, 0, "warped_fungus")],
    "anchor": [(0, 0, 0, "respawn_anchor[charges=1]")], "fire": [(0, -1, 0, "netherrack"), (0, 0, 0, "fire")], "campfire": FIELD("campfire"),
    "cactus": [(0, -1, 0, "sand"), (0, 0, 0, "cactus")], "cobweb": FIELD("cobweb"), "bell": [(0, 0, 0, "bell")], "composter": [(0, 0, 0, "composter[level=8]")],
    "scaffolding": [(0, 0, 0, "scaffolding[distance=0]"), (0, 1, 0, "scaffolding[distance=0]")], "ladder": [(0, y, 0, "stone") for y in range(3)] + [(0, y, 1, "ladder[facing=south]") for y in range(3)],
    "log": [(0, y, 0, "oak_log") for y in range(3)] + [(x, 2, z, "oak_leaves[persistent=true]") for x, z in CROSS[1:]],
    "bamboo": [(0, y, 0, "bamboo") for y in range(4)], "copper_chest": [(0, 0, 0, "copper_chest")], "lily_pads": POOL("water") + [(x, 0, z, "lily_pad") for x, z in CROSS],
    "door": DOOR + [(0, 0, 0, "oak_door[half=lower,facing=east]"), (0, 1, 0, "oak_door[half=upper,facing=east]")],
    "gate": DOOR + [(0, 0, 0, "oak_fence_gate[facing=east]"), (0, 1, 0, "stone")], "fence": WALL("air") + [(0, 0, 0, "oak_fence")],
    "plate": FIELD("oak_pressure_plate"), "sculk": FIELD("sculk_sensor"), "dripleaf": [(0, 0, 0, "big_dripleaf")],
}
SAMPLES = 20


def room(i):
    return (i % ROW - ROW // 2) * CELL + 4, (i // ROW - ROW // 2) * CELL + 4


class Sitter(Watcher):
    """Somebody who is there and does nothing."""

    def on_packet(self, pid, d):
        if self.state != "play" or pid in (12, 46, 51, 74):
            super().on_packet(pid, d)


class Garden(Stage):
    def __init__(self, game, port, password, opts, sitter=Sitter):
        super().__init__(port, password, None, "," + opts["data"] if "data" in opts else "")
        self.ticks = int(opts.get("ticks", 600))
        for c in ("difficulty hard", f"time set {opts.get('time', 6000)}", "gamerule mob_griefing true", "gamerule max_entity_cramming 24", "forceload add -48 -48 63 63"):
            self.r.cmd(c)
        self.clear()
        javabot.setup("127.0.0.1", game, "/tmp/behave", {})
        self.sitters = [sitter(f"Sitter{i}", {}) for i in range(4)]
        for i, w in enumerate(self.sitters):
            while not (w.pos and w.id):
                time.sleep(0.02)
            x, y, z = i % 2 * 40 - 20, GROUND + 7, i // 2 * 40 - 20
            self.r.cmd(f"fill {x - 1} {y - 1} {z - 1} {x + 1} {y + 2} {z + 1} bedrock")
            self.r.cmd(f"fill {x} {y} {z} {x} {y + 1} {z} air")
            for c in (f"gamemode creative {w.name}", f"tp {w.name} {x + .5} {y} {z + .5}"):
                self.r.cmd(c)

    def build(self, things):
        """A thing for each room, and the same once more far above, to compare with."""
        r, self.things = self.r, things
        for top in (GROUND, GROUND + 30):
            for y in range(top - 1, top + 6):
                r.cmd(f"fill -40 {y} -40 40 {y} 40 {'glowstone' if y == top + 5 else 'stone'}")
        for i, name in enumerate(things):
            x, z = room(i)
            for top in (GROUND + 30, GROUND):
                r.cmd(f"fill {x - 3} {top - 1} {z - 3} {x + 3} {top - 1} {z + 3} grass_block")
                r.cmd(f"fill {x - 3} {top} {z - 3} {x + 3} {top + 4} {z + 3} air")
                for dx, dy, dz, block in THINGS[name]:
                    r.cmd(f"setblock {x + dx} {top + dy} {z + dz} {block} strict")
        self.step(3)

    def leave(self):
        self.empty()
        self.clear()
        for w in self.sitters:
            w.open = False
        self.r.cmd(f"fill -22 {GROUND + 6} -22 22 {GROUND + 9} 22 air")
        for c in ("tick unfreeze", "tick rate 20", "forceload remove all", "difficulty easy", "gamerule mob_griefing false"):
            self.r.cmd(c)

    def changed(self, i):
        x, z = room(i)
        return "passed" not in self.r.cmd(f"execute if blocks {x - 3} {GROUND - 1} {z - 3} {x + 3} {GROUND + 4} {z + 3} {x - 3} {GROUND + 29} {z - 3} all")

    def mend(self):
        """All rooms as they were."""
        for i in range(len(self.things)):
            if self.changed(i):
                x, z = room(i)
                self.r.cmd(f"clone {x - 3} {GROUND + 29} {z - 3} {x + 3} {GROUND + 34} {z + 3} {x - 3} {GROUND - 1} {z - 3} replace force")

    def empty(self):
        for _ in range(9):
            self.r.cmd("tp @e[type=!player] 0 -300 0")
            self.r.cmd("kill @e[type=!player]")
            self.step(20)
            if "failed" in self.r.cmd("execute if entity @e[type=!player]"):
                return

    def where(self):
        names = re.findall(r'"r(\d+)"', self.r.cmd("execute as @e[tag=t] run data get entity @s Tags"))
        pos = [[float(c) for c in p] for p in re.findall(r"entity data: \[(\S+)d, (\S+)d, (\S+)d\]", self.r.cmd("execute as @e[tag=t] run data get entity @s Pos"))]
        assert len(names) == len(pos), (len(names), len(pos))
        return {int(n): p for n, p in zip(names, pos)}

    def data(self):
        out = {}
        for text in self.r.cmd("execute as @e[tag=t] run data get entity @s").split("has the following entity data: ")[1:]:
            text = text[: text.rindex("}") + 1]
            out[int(re.search(r'"r(\d+)"', text)[1])] = text
        return out

    def run(self, kinds):
        """[{what: how much}] for each room"""
        self.empty()
        self.mend()
        r = self.r
        for i, t in enumerate(kinds):
            x, z = room(i)
            r.cmd(f'summon {t} {x + 2.5} {GROUND} {z + 2.5} {{Tags:["t","r{i}"],PersistenceRequired:1b{self.extra}}}')
        self.step(2)
        before = self.data()
        rows = [{"near": 0.0, "height": 0.0, "far": 0.0} for _ in kinds]
        for _ in range(SAMPLES):
            self.step(self.ticks // SAMPLES)
            there = self.where()
            for i, row in enumerate(rows):
                x, z = room(i)
                if i in there:
                    px, py, pz = there[i]
                    d = max(abs(px - x - 0.5), abs(pz - z - 0.5))
                    row["near"] += (d < 1.3) / SAMPLES
                    row["far"] += (px < x) / SAMPLES
                    row["height"] += (py - GROUND) / SAMPLES
        after = self.data()
        for i, row in enumerate(rows):
            row["changed"] = float(self.changed(i))
            row["gone"] = float(i not in after)
            if i in before and i in after:
                a, b = flat(snbt(before[i])), flat(snbt(after[i]))
                number = lambda v: float(re.sub(r"[^\d.eE-]", "", v)) if isinstance(v, str) and re.fullmatch(r'"?-?[\d.]+(E-?\d+)?[bsfdL]?"?', v) else None
                row["lost"] = max(0.0, (number(a.get("Health")) or 0) - (number(b.get("Health")) or 0))
                for k in set(a) | set(b):
                    if a.get(k) != b.get(k) and not re.match(r"Pos|Motion|Rotation|UUID|Tags|Health|fall_distance|OnGround|Age|Brain|Air|attributes", k):
                        v = number(b.get(k)) if b.get(k) is not None else None
                        row["now " + k] = 1.0 if v is None or v != 0 else 0.0
        return rows


def run(out, game, port, password, opts):
    found = json.load(open(out)) if os.path.exists(out) else {}
    kinds = [t for t, living in types() if living and t not in SKIP and t not in APART]
    if "mobs" in opts:
        kinds = opts["mobs"].split(",")
    things = opts["beside"].split(",") if "beside" in opts else list(THINGS)
    garden, started = Garden(game, port, password, opts), time.time()
    for n in range(int(opts.get("runs", 1))):
        # (A few things at a time, so that rooms are built once for all kinds.)
        for k in range(0, len(things), 10):
            some = things[k:k + 10]
            each = ROOMS // len(some)
            garden.build([t for t in some for _ in range(each)])
            for j in range(0, len(kinds), each):
                batch = kinds[j:j + each]
                batch = batch + [batch[m % len(batch)] for m in range(each - len(batch))]
                rows = garden.run([t for _ in some for t in batch])
                for i, row in enumerate(rows):
                    found.setdefault(some[i // each], {}).setdefault(batch[i % each], []).append(row)
            print(f"run {n + 1}, {k + len(some)} of {len(things)} things: {time.time() - started:.0f} s", flush=True)
            save(out, found)
    garden.leave()


def compare(a, b, sure):
    a, b, odd = json.load(open(a)), json.load(open(b)), []
    for thing in a:
        for t in a[thing]:
            x, y = a[thing][t], b.get(thing, {}).get(t)
            if not y:
                continue
            for k in sorted({k for r in x + y for k in r}):
                (p, u), (q, v) = (stats([r.get(k, 0.0) for r in rows]) for rows in (x, y))
                z = abs(p - q) / (u + v) ** 0.5
                if z > sure:
                    odd.append((z, f"{t} beside {thing}: {k}: {p:.2f} | {q:.2f}  ({len(x)}, {len(y)} runs)"))
    for z, what in sorted(odd, reverse=True):
        print(f"{z:.1f} {what}")
    print(len(odd), "differences")


def stats(xs):
    """The mean, and how far off it may be (squared); a few runs that agree prove little."""
    n, m = len(xs), sum(xs) / len(xs)
    return m, (sum((x - m) ** 2 for x in xs) + 0.25) / max(1, n - 1) / n


if __name__ == "__main__":
    if sys.argv[1] == "compare":
        compare(sys.argv[2], sys.argv[3], float(sys.argv[4]) if len(sys.argv) > 4 else 3.0)
    else:
        run(sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5], dict(o.split("=", 1) for o in sys.argv[6:]))
