#!/usr/bin/env python3
"""How every mob falls, sinks, floats, slides and lands, on vanilla and on Flint: one of each kind
is let go in a glass shaft filled with air, water, lava, cobweb and so on, and its height, speed
and health are read tick by tick.

usage: fall_sweep.py run OUT_JSON RCON_PORT PASSWORD [shafts=a,b] [mobs=a,b] [runs=N] [copies=N] [data=SNBT]
       fall_sweep.py compare VANILLA_JSON FLINT_JSON   (values at each tick)
       fall_sweep.py steps VANILLA_JSON FLINT_JSON     (what each tick adds to the speed, for those who roll dice)

Both servers: a flat world, RCON on, nobody online. The mobs have their wits but no legs
(movement speed 0) and nobody to fight; what they do of their own (swim up, flap) rolls dice, so
a difference is what no run of one server shares with any of the other.
"""
import collections, json, os, re, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE]
from interact_sweep import save
from mob_sweep import flat, snbt
from place_sweep import GROUND, Stage, spot

HIGH = 12
# What fills the shaft, what is its floor, and what else is done to the mob.
SHAFTS = {
    "air": {}, "water": {"fill": "water"}, "lava": {"fill": "lava"}, "cobweb": {"fill": "cobweb"}, "powder_snow": {"fill": "powder_snow"},
    "bubbles": {"fill": "water", "floor": "soul_sand"}, "bubbles_down": {"fill": "water", "floor": "magma_block"}, "berries": {"floor": "dirt", "fill": "sweet_berry_bush[age=3]", "deep": 1},
    "slime": {"floor": "slime_block"}, "honey": {"floor": "honey_block"}, "hay": {"floor": "hay_block"}, "bed": {"floor": "red_bed"}, "pool": {"fill": "water", "deep": 2},
    "dripstone": {"fill": "pointed_dripstone", "deep": 1}, "ladder": {"fill": "ladder"}, "scaffolding": {"fill": "scaffolding"}, "vines": {"fill": "vine[north=true]"},
    "slow_falling": {"effect": "slow_falling"}, "levitation": {"effect": "levitation"}, "slow_water": {"fill": "water", "effect": "slow_falling"},
    "heavy": {"attribute": "gravity base set 0.2"}, "safe": {"attribute": "safe_fall_distance base set 20"},
}
WHEN = range(1, 61)


class Shafts(Stage):
    def __init__(self, port, password, only, extra, copies):
        super().__init__(port, password, only, extra)
        self.kinds, self.copies = self.kinds * copies, copies

    def build(self, shaft):
        what, r = SHAFTS[shaft], self.r
        r.cmd("time set midnight")
        top = GROUND + HIGH + 4
        for i in range(len(self.kinds)):
            x, z = spot(i)
            r.cmd(f"fill {x - 3} {GROUND} {z - 3} {x + 3} {top} {z + 3} glass hollow")
            r.cmd(f"fill {x - 2} {GROUND - 1} {z - 2} {x + 2} {GROUND - 1} {z + 2} {what.get('floor', 'stone')}")
            r.cmd(f"fill {x - 2} {GROUND} {z - 2} {x + 2} {GROUND} {z + 2} air")
            if "fill" in what:
                r.cmd(f"fill {x - 2} {GROUND} {z - 2} {x + 2} {GROUND + what.get('deep', HIGH + 3) - 1} {z + 2} {what['fill']}")
        if shaft.startswith("bubbles"):
            self.step(100)

    def clear(self):
        super().clear()
        for y in range(6, 18, 3):
            self.r.cmd(f"fill -48 {GROUND + y} -48 47 {GROUND + y + 2} 47 air")

    def run(self, shaft):
        """[{mob: {field: [its value at each time]}}], one for each copy of the mobs"""
        self.clear()
        self.build(shaft)
        what, r = SHAFTS[shaft], self.r
        for i, t in enumerate(self.kinds):
            x, z = spot(i)
            r.cmd(f'summon {t} {x + .5} {GROUND + HIGH} {z + .5} {{Tags:["t","t{i}"],PersistenceRequired:1b{self.extra}}}')
        r.cmd("team join calm @e[tag=t]")
        r.cmd("execute as @e[tag=t] run attribute @s movement_speed base set 0")
        if "effect" in what:
            r.cmd(f"effect give @e[tag=t] {what['effect']} infinite")
        if "attribute" in what:
            r.cmd(f"execute as @e[tag=t] run attribute @s {what['attribute']}")
        out, now = [collections.defaultdict(lambda: collections.defaultdict(list)) for _ in range(self.copies)], 0
        for at in WHEN:
            self.step(at - now)
            now = at
            seen = {}
            for text in r.cmd("execute as @e[tag=t] run data get entity @s").split("has the following entity data: ")[1:]:
                seen[int(re.search(r'"t(\d+)"', text)[1])] = {
                    "y": re.search(r" Pos: \[[^,]+, (-?[\d.E-]+)d", text), "speed": re.search(r"Motion: \[[^,]+, (-?[\d.E-]+)d", text),
                    "health": re.search(r" Health: ([\d.E-]+)f", text), "ground": re.search(r"OnGround: (\d)", text), "fallen": re.search(r"fall_distance: ([\d.E-]+)d", text)}
            for i, t in enumerate(self.kinds):
                for k in ("y", "speed", "health", "ground", "fallen"):
                    m = seen.get(i, {}).get(k)
                    out[i * self.copies // len(self.kinds)][t][k].append(m and round(float(m[1]), 6))
        return out


def run(out, port, password, opts):
    found = json.load(open(out)) if os.path.exists(out) else {}
    stage, started = Shafts(port, password, opts["mobs"].split(",") if "mobs" in opts else None, opts.get("data", ""), int(opts.get("copies", 1))), time.time()
    stage.r.cmd("team add calm")
    stage.r.cmd("team modify calm friendlyFire false")
    stage.r.cmd("team modify calm collisionRule never")
    for shaft in opts["shafts"].split(",") if "shafts" in opts else SHAFTS:
        for _ in range(int(opts.get("runs", 1))):
            found.setdefault(shaft, []).extend(stage.run(shaft))
        save(out, found)
        print(f"{shaft}: {time.time() - started:.0f} s", flush=True)
    stage.clear()
    for c in ("tick unfreeze", "tick rate 20", "forceload remove all"):
        stage.r.cmd(c)


def compare(a, b):
    """The first time at which no value is seen on both."""
    a, b = json.load(open(a)), json.load(open(b))
    n = 0
    for shaft in a:
        for t in a[shaft][0] if shaft in b else ():
            for k in a[shaft][0][t]:
                x, y = ([run[t][k] for run in runs if t in run] for runs in (a[shaft], b[shaft]))
                for i, at in enumerate(WHEN):
                    u, v = {r[i] for r in x}, {r[i] for r in y}
                    if not u & v and not any(p is not None and q is not None and abs(p - q) < 1e-5 for p in u for q in v):
                        n += 1
                        print(f"{shaft} {t} {k} from tick {at}: vanilla {sorted(u, key=str)[:3]} | flint {sorted(v, key=str)[:3]}")
                        break
    print(n, "differences")


def steps(a, b):
    """What a tick adds to the speed once the drag of the shaft is taken out: a few numbers for each
    mob, each at its own rate, whatever the dice said before. (Wants eight mobs of a kind or more:
    what one of them does goes on for a while, so each counts once.)"""
    a, b = json.load(open(a)), json.load(open(b))
    n = 0
    for shaft in a:
        fill = SHAFTS[shaft].get("fill", "")
        drag = 0.8 if "water" in fill else 0.5 if "lava" in fill else 0.98
        for t in a[shaft][0] if shaft in b else ():
            sides = []
            for runs in (a[shaft], b[shaft]):
                sides.append([])
                for run in runs:
                    v = run.get(t, {}).get("speed", [])
                    c = collections.Counter(round(q - drag * p, 3) + 0.0 for p, q in zip(v, v[1:]) if p is not None and q is not None)
                    if c:
                        sides[-1].append({k: x / sum(c.values()) for k, x in c.items()})
            if min(map(len, sides)) < 2:
                continue
            odd = []
            for k in {k for side in sides for c in side for k in c}:
                (x, u), (y, v) = (mean([c.get(k, 0) for c in side]) for side in sides)
                if abs(x - y) > 4 * (u + v) ** 0.5 + 0.02:
                    odd.append(f"{k:+.3f}: {x:.0%} | {y:.0%}")
            if odd:
                n += 1
                print(f"{shaft} {t}: {', '.join(sorted(odd))}")
    print(n, "differences")


def mean(xs):
    """The mean, and how far off it may be (squared)."""
    m = sum(xs) / len(xs)
    return m, (sum((x - m) ** 2 for x in xs) / (len(xs) - 1) + 0.01) / len(xs)


if __name__ == "__main__":
    if sys.argv[1] in ("compare", "steps"):
        {"compare": compare, "steps": steps}[sys.argv[1]](sys.argv[2], sys.argv[3])
    else:
        run(sys.argv[2], int(sys.argv[3]), sys.argv[4], dict(o.split("=", 1) for o in sys.argv[5:]))
