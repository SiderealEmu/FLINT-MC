#!/usr/bin/env python3
"""What a place does to every mob, on vanilla and on Flint: one of each kind stands in water, lava,
fire, powder snow, a wall and so on in a frozen game, and its saved data is read as time goes by.

usage: place_sweep.py run OUT_JSON RCON_PORT PASSWORD [places=a,b] [mobs=a,b] [runs=N] [data=SNBT]
       place_sweep.py compare VANILLA_JSON FLINT_JSON

Both servers: a flat world, RCON on, nobody online. The mobs have no AI, so they stay where they
are and only suffer; `data` is added to their own (`data=,IsBaby:1b,Age:-24000`).
"""
import collections, json, os, re, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
from behave_sweep import SETUP
from interact_sweep import save
from loot_sweep import Console
from mob_sweep import flat, snbt, types

CELL, ROW, GROUND = 8, 10, -60
# What is around a mob: the block that fills its box, the one under it, when, and the weather.
PLACES = {
    "air": {}, "day": {"time": "noon"}, "day_rain": {"time": "noon", "weather": "rain"}, "rain": {"weather": "rain"},
    "water": {"fill": "water"}, "lava": {"fill": "lava"}, "fire": {"fill": "fire", "layer": 1}, "soul_fire": {"fill": "soul_fire", "layer": 1, "under": "soul_soil"},
    "campfire": {"fill": "campfire", "layer": 1}, "soul_campfire": {"fill": "soul_campfire", "layer": 1}, "magma": {"under": "magma_block"},
    "cactus": {"fill": "cactus", "layer": 1, "under": "sand"}, "berries": {"fill": "sweet_berry_bush[age=3]", "layer": 1, "under": "dirt"},
    "wither_rose": {"fill": "wither_rose", "layer": 1, "under": "dirt"}, "powder_snow": {"fill": "powder_snow"}, "cobweb": {"fill": "cobweb"},
    "stone": {"fill": "stone"}, "glass": {"fill": "glass"}, "honey": {"fill": "honey_block"}, "slab": {"fill": "stone_slab", "layer": 1},
    "bubbles": {"fill": "water", "under": "soul_sand"}, "bubbles_down": {"fill": "water", "under": "magma_block"},
    "lava_cauldron": {"fill": "lava_cauldron", "layer": 1}, "water_cauldron": {"fill": "water_cauldron[level=3]", "layer": 1}, "snow_cauldron": {"fill": "powder_snow_cauldron[level=3]", "layer": 1},
    "eyeblossom": {"fill": "open_eyeblossom", "layer": 1, "under": "dirt"}, "farmland": {"under": "farmland"}, "void": {"y": -200},
}
# Game ticks at which everybody is looked at.
WHEN = [1, 2, 3, 10, 11, 21, 40, 41, 80, 141, 200, 301, 340]
# Dice and the time of day of the test.
RANDOM = {"next_weather_age", "LastPoseTick", "LastGossipDecay", "LastRestock", "VillagerData.profession", "EggLayTime", "scute_time", "Rotation", "EatingHaystack"}
SKIP = ("player", "ender_dragon", "mannequin")


def spot(i):
    return (i % ROW - ROW // 2) * CELL, (i // ROW - ROW // 2) * CELL


class Stage:
    def __init__(self, port, password, only, extra):
        self.r, self.extra, self.ticks = Console(port, password), extra, 0
        self.kinds = [t for t, living in types() if living and t not in SKIP and (not only or t in only)]
        for c in SETUP + ["tick freeze", "tick rate 1000", "gamerule fire_damage true", "gamerule max_entity_cramming 0", "forceload add -48 -48 47 47"]:
            self.r.cmd(c)

    def step(self, n):
        clock = lambda: int(re.search(r"\d+", self.r.cmd("time query gametime"))[0])
        until = clock() + n
        self.r.cmd(f"tick step {n}")
        while clock() < until:
            time.sleep(0.002)

    def clear(self):
        for _ in range(9):
            self.r.cmd("tp @e[type=!player] 0 -300 0")
            self.r.cmd("kill @e[type=!player]")
            self.step(25)
            if "failed" in self.r.cmd("execute if entity @e[type=!player]"):
                break
        self.r.cmd(f"fill -48 {GROUND - 1} -48 47 {GROUND - 1} 47 grass_block")
        for y in range(0, 6, 3):
            self.r.cmd(f"fill -48 {GROUND + y} -48 47 {GROUND + y + 2} 47 air")

    def build(self, place):
        what, r = PLACES[place], self.r
        for c in (f"time set {what.get('time', 'midnight')}", f"weather {what.get('weather', 'clear')}"):
            r.cmd(c)
        # (Rain falls once it has gathered.)
        self.step(120 if "weather" in what else 2)
        for i in range(len(self.kinds)):
            x, z = spot(i)
            y, top = GROUND, GROUND + what.get("layer", 4) - 1
            if "under" in what:
                r.cmd(f"fill {x - 1} {y - 1} {z - 1} {x + 1} {y - 1} {z + 1} {what['under']}")
            if "fill" in what:
                if top > y:
                    r.cmd(f"fill {x - 2} {y} {z - 2} {x + 2} {top + 1} {z + 2} glass")
                r.cmd(f"fill {x - 1} {y} {z - 1} {x + 1} {top} {z + 1} {what['fill']}")
        if place.startswith("bubbles"):
            self.step(30)

    def look(self):
        out = {}
        for text in self.r.cmd("execute as @e[tag=t] run data get entity @s").split("has the following entity data: ")[1:]:
            text = text[:text.rindex("}") + 1]
            row = flat(snbt(text))
            row["Motion"] = re.search(r"Motion: (\[.*?\])", text)[1]
            row["OnGround"] = re.search(r"OnGround: (\w+)", text)[1]
            out[int(re.search(r'"t(\d+)"', text)[1])] = row
        return out

    def run(self, place):
        """{mob: {tick: its data}}"""
        self.clear()
        self.build(place)
        for i, t in enumerate(self.kinds):
            x, z = spot(i)
            self.r.cmd(f'summon {t} {x + .5} {PLACES[place].get("y", GROUND)} {z + .5} {{Tags:["t","t{i}"],NoAI:1b,PersistenceRequired:1b,OnGround:1b{self.extra}}}')
        out, now = collections.defaultdict(dict), 0
        for at in WHEN:
            self.step(at - now)
            now = at
            seen = self.look()
            for i, t in enumerate(self.kinds):
                out[t][at] = seen.get(i, {"gone": "1"})
        return out


def run(out, port, password, opts):
    found = json.load(open(out)) if os.path.exists(out) else {}
    stage, started = Stage(port, password, opts["mobs"].split(",") if "mobs" in opts else None, opts.get("data", "")), time.time()
    for place in opts["places"].split(",") if "places" in opts else PLACES:
        for _ in range(int(opts.get("runs", 1))):
            found.setdefault(place, []).append(stage.run(place))
        save(out, found)
        print(f"{place}: {time.time() - started:.0f} s", flush=True)
    stage.clear()
    for c in ("tick unfreeze", "tick rate 20", "forceload remove all"):
        stage.r.cmd(c)


def compare(a, b):
    """The first tick at which a field never has the same value on both."""
    a, b = json.load(open(a)), json.load(open(b))
    groups = collections.defaultdict(list)
    for place in a:
        if place not in b:
            continue
        for t in a[place][0]:
            told = set()
            for at in map(str, WHEN):
                x, y = ([run[t][at] for run in runs if at in run.get(t, {})] for runs in (a[place], b[place]))
                if not x or not y:
                    continue
                for k in sorted({k for row in x + y for k in row} - RANDOM):
                    u, v = ({row.get(k) for row in rows} for rows in (x, y))
                    if not u & v and k not in told:
                        told.add(k)
                        groups[(place, k, f"tick {at}: vanilla {sorted(map(str, u))[:2]} | flint {sorted(map(str, v))[:2]}")].append(t)
    for (place, k, what), who in sorted(groups.items(), key=lambda g: (g[0][0], -len(g[1]))):
        print(f"{place} {k} {what[:200]}  [{len(who)}: {', '.join(who)[:160]}]")
    print(len(groups), "differences")


if __name__ == "__main__":
    if sys.argv[1] == "compare":
        compare(sys.argv[2], sys.argv[3])
    else:
        run(sys.argv[2], int(sys.argv[3]), sys.argv[4], dict(o.split("=", 1) for o in sys.argv[5:]))
