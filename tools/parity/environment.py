#!/usr/bin/env python3
"""Environment attributes: random data packs with their own dimensions, biomes, world clocks
and timelines, and every attribute in them asked of vanilla and of Flint at many moments.

usage: environment.py pack <world folder> [seed]
       environment.py <vanilla rcon port> <flint rcon port> <flint log> [seed] [moments]

First `pack` the same seed into two new worlds, then start both servers on them (rcon
password "parity"; Flint with FLINT_LOG=trace, so that its log has the values: vanilla only
says of colours and the like whether they are what one asks for).
"""
import json, os, random, re, sys, time

OPS = {
    "num": ["override", "alpha_blend", "add", "subtract", "multiply", "minimum", "maximum"],
    "bool": ["override", "and", "nand", "or", "nor", "xor", "xnor"],
    "rgb": ["override", "alpha_blend", "add", "subtract", "multiply", "blend_to_gray"],
    "argb": ["override", "alpha_blend", "add", "subtract", "multiply", "blend_to_gray"],
}
EASES = """constant linear in_back in_bounce in_circ in_cubic in_elastic in_expo in_quad in_quart in_quint in_sine
in_out_back in_out_bounce in_out_circ in_out_cubic in_out_elastic in_out_expo in_out_quad in_out_quart in_out_quint in_out_sine
out_back out_bounce out_circ out_cubic out_elastic out_expo out_quad out_quart out_quint out_sine""".split()
MOONS = "full_moon waning_gibbous third_quarter waning_crescent new_moon waxing_crescent first_quarter waxing_gibbous".split()
ACTIVITIES = "core idle work play rest meet panic raid pre_raid hide fight celebrate admire_item avoid ride play_dead".split()

# name: (kind, lowest, highest value)
ATTRIBUTES = {
    "visual/fog_color": ("rgb",), "visual/fog_start_distance": ("num", -50, 50), "visual/fog_end_distance": ("num", 0, 2000),
    "visual/sky_fog_end_distance": ("num", 0, 900), "visual/cloud_fog_end_distance": ("num", 0, 900),
    "visual/water_fog_color": ("rgb",), "visual/water_fog_start_distance": ("num", -50, 50), "visual/water_fog_end_distance": ("num", 0, 200),
    "visual/sky_color": ("rgb",), "visual/sunrise_sunset_color": ("argb",), "visual/cloud_color": ("argb",), "visual/cloud_height": ("num", -100, 400),
    "visual/sun_angle": ("num", -400, 800), "visual/moon_angle": ("num", -400, 800), "visual/star_angle": ("num", -400, 800),
    "visual/moon_phase": ("word", MOONS), "visual/star_brightness": ("num", 0, 1), "visual/has_sky_occluder": ("bool",),
    "visual/block_light_tint": ("rgb",), "visual/sky_light_color": ("rgb",), "visual/sky_light_factor": ("num", 0, 1),
    "visual/night_vision_color": ("rgb",), "visual/ambient_light_color": ("rgb",),
    "audio/music_volume": ("num", 0, 1), "audio/firefly_bush_sounds": ("bool",),
    "gameplay/sky_light_level": ("num", 0, 15), "gameplay/can_start_raid": ("bool",), "gameplay/water_evaporates": ("bool",),
    "gameplay/respawn_anchor_works": ("bool",), "gameplay/nether_portal_spawns_piglin": ("bool",), "gameplay/fast_lava": ("bool",),
    "gameplay/increased_fire_burnout": ("bool",), "gameplay/eyeblossom_open": ("word", ["true", "false", "default"]),
    "gameplay/turtle_egg_hatch_chance": ("num", 0, 1), "gameplay/piglins_zombify": ("bool",), "gameplay/snow_golem_melts": ("bool",),
    "gameplay/creaking_active": ("bool",), "gameplay/surface_slime_spawn_chance": ("num", 0, 1), "gameplay/cat_waking_up_gift_chance": ("num", 0, 1),
    "gameplay/bees_stay_in_hive": ("bool",), "gameplay/monsters_burn": ("bool",), "gameplay/can_pillager_patrol_spawn": ("bool",),
    "gameplay/creature_world_gen_spawn_probability": ("num", 0, 0.99),
    "gameplay/villager_activity": ("word", ACTIVITIES), "gameplay/baby_villager_activity": ("word", ACTIVITIES),
}
EVERYWHERE = {"gameplay/sky_light_level", "gameplay/fast_lava"}
# (Asked with a value: what they hold is not made up by this program.)
DIMS, OWN = 8, "e"


class Maker:
    def __init__(self, seed):
        self.r = random.Random(seed)

    def value(self, a, wide=False):
        kind, *more = ATTRIBUTES[a]
        r = self.r
        if kind == "num":
            lo, hi = more
            return round(r.uniform(lo, hi) * (r.choice([1, 1, 3, -1]) if wide else 1), r.choice([0, 2, 5]))
        if kind == "bool":
            return r.random() < 0.5
        if kind == "word":
            return r.choice(more[0])
        n = 3 if kind == "rgb" else 4
        return self.color(n)

    def color(self, n):
        r = self.r
        return r.choice([
            lambda: "#" + "".join(r.choice("0123456789abcdef") for _ in range(n * 2)),
            lambda: r.randint(-(1 << 31), (1 << 31) - 1),
            lambda: [round(r.random(), 3) for _ in range(n)],
        ])()

    def argument(self, a, op):
        kind, r = ATTRIBUTES[a][0], self.r
        if op == "override":
            return self.value(a)
        if kind == "bool":
            return r.random() < 0.5
        if kind == "num":
            v = self.value(a, True)
            return r.choice([v, {"value": v, "alpha": round(r.random(), 3)}]) if op == "alpha_blend" else v
        if op == "blend_to_gray":
            return {"brightness": round(r.random(), 3), "factor": round(r.random(), 3)}
        return self.color(4 if op == "alpha_blend" or (op == "multiply" and kind == "argb") else 3)

    def op(self, a):
        return self.r.choice(OPS.get(ATTRIBUTES[a][0], ["override"]))

    def said(self, places):
        """What a dimension or a biome says of some attributes."""
        out = {}
        for a in self.r.sample(sorted(ATTRIBUTES), 22):
            if places and a in EVERYWHERE:
                continue
            op = self.op(a)
            out["minecraft:" + a] = self.value(a) if op == "override" and self.r.random() < 0.7 else {"modifier": op, "argument": self.argument(a, op)}
        return out

    def ease(self):
        r = self.r
        if r.random() < 0.2:
            return {"cubic_bezier": [round(r.random(), 3), round(r.uniform(-1, 2), 3), round(r.random(), 3), round(r.uniform(-1, 2), 3)]}
        return r.choice(EASES)

    def timeline(self, clock):
        r = self.r
        period = r.choice([None, 24000, 1000, 77, r.randint(20, 90000)])
        out = {"clock": clock, "tracks": {}}
        if period:
            out["period_ticks"] = period
        for a in r.sample(sorted(ATTRIBUTES), 12):
            op = self.op(a)
            n = r.choice([1, 2, 2, 3, 3, 5, 9])
            end = period or r.randint(100, 60000)
            ticks = sorted(r.sample(range(0, end + 1), min(n, end)))
            if len(ticks) > 2 and r.random() < 0.2:
                ticks[1] = ticks[0]
            t = {"keyframes": [{"ticks": t, "value": self.argument(a, op)} for t in ticks]}
            if op != "override" or r.random() < 0.3:
                t["modifier"] = op
            if r.random() < 0.8:
                t["ease"] = self.ease()
            out["tracks"]["minecraft:" + a] = t
        return out


def pack(world, seed):
    m = Maker(seed)
    root = os.path.join(world, "datapacks", "env")

    def put(path, v):
        p = os.path.join(root, path)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        json.dump(v, open(p, "w"), indent=1)

    put("pack.mcmeta", {"pack": {"description": "environment", "min_format": 129, "max_format": 129}})
    clocks = ["minecraft:overworld", "minecraft:the_end", f"{OWN}:slow", f"{OWN}:b/fast"]
    for c in clocks[2:]:
        put(f"data/{OWN}/world_clock/{c.split(':')[1]}.json", {})
    lines = []
    for i in range(DIMS * 2):
        t = m.timeline(m.r.choice(clocks))
        if i % 3 == 0:
            t["time_markers"] = {f"{OWN}:m{i}": m.r.randint(0, 19), f"{OWN}:shown{i}": {"ticks": m.r.randint(0, 19), "show_in_commands": True}}
        put(f"data/{OWN}/timeline/t{i}.json", t)
        lines.append(f"{OWN}:t{i}")
    put(f"data/{OWN}/tags/timeline/some.json", {"values": m.r.sample(lines, 4) + ["minecraft:day"]})
    for i in range(DIMS):
        sky = i % 4 != 3
        put(f"data/{OWN}/worldgen/biome/b{i}.json", {
            "has_precipitation": True, "temperature": 0.8, "downfall": 0.4, "effects": {"water_color": "#3f76e4"},
            "carvers": [], "features": [], "attributes": m.said(True)})
        ty = {
            "has_skylight": sky, "has_ceiling": False, "has_ender_dragon_fight": False, "coordinate_scale": 1.0, "min_y": 0, "height": 64,
            "logical_height": 64, "infiniburn": m.r.choice(["#minecraft:infiniburn_end", "netherrack", ["stone", "dirt"]]), "ambient_light": 0.0,
            "monster_spawn_light_level": 0, "monster_spawn_block_light_limit": 0, "attributes": m.said(False),
            "timelines": f"#{OWN}:some" if i == 1 else m.r.sample(lines, m.r.randint(1, 4))}
        if i != 2:
            ty["default_clock"] = m.r.choice(clocks)
        put(f"data/{OWN}/dimension_type/d{i}.json", ty)
        put(f"data/{OWN}/dimension/d{i}.json", {"type": f"{OWN}:d{i}", "generator": {"type": "flat", "settings": {
            "biome": f"{OWN}:b{i}", "lakes": False, "features": False, "layers": [{"block": "stone", "height": 1}], "structure_overrides": []}}})


def run(vanilla, flint, log, seed, moments):
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    from vanilla_run import Rcon
    v, f = Rcon(vanilla, "parity"), Rcon(flint, "parity")
    r = random.Random(seed + 1)
    log = open(log, errors="replace")
    asked = wrong = 0

    def both(c, close=False):
        nonlocal asked, wrong
        a, b = v.cmd(c), f.cmd(c)
        asked += 1
        if a != b:
            wrong += 1
            if wrong <= 40:
                print(c, "\n   V", a[:300], "\n   F", b[:300])
        return a

    for c in ["gamerule advance_time false", "gamerule advance_weather false", "gamerule spawn_mobs false", "weather clear 100000"]:
        v.cmd(c), f.cmd(c)
    dims = ["minecraft:overworld", "minecraft:the_nether", "minecraft:the_end"] + [f"{OWN}:d{i}" for i in range(DIMS)]
    for d in dims:
        for s in (v, f):
            s.cmd(f"execute in {d} run forceload add 0 0")
    time.sleep(3)
    clocks = ["minecraft:overworld", "minecraft:the_end", f"{OWN}:slow", f"{OWN}:b/fast"]

    def ask(d, a):
        kind, *more = ATTRIBUTES[a]
        at = f"execute in {d} positioned 3.5 10 3.5"
        if kind == "num":
            both(f"{at} run compute default float {{type:environment_attribute,attribute:'{a}'}}")
            return
        check = lambda w: f"{at} if predicate {{type:environment_attribute_check,attribute:'{a}',value:{w}}}"
        if kind == "bool":
            both(check("true"))
        else:
            # Flint's log says what it is there; vanilla has to agree.
            log.seek(0, 2)
            f.cmd(check('"#ff000000"' if kind == "argb" else '"#000000"' if kind == "rgb" else more[0][0]))
            said = None
            for _ in range(20):
                hits = re.findall(r"environment (\S+) is (\w+)\((.*)\)", log.read())
                if hits:
                    said = hits[-1][2]
                    break
                time.sleep(0.01)
            answer = both(check(said))
            if "passed" not in answer:
                print("   (not so on vanilla)", d, a, said)

    for i in range(moments):
        weather = ["clear", "rain", "thunder"][i % 3] if i >= moments // 2 else "clear"
        for c in clocks:
            both(f"time of {c} set {r.choice([0, 1, r.randint(0, 100), r.randint(0, 24000), r.randint(0, 200000), 24000 * r.randint(0, 9)])}")
        if weather != "clear" or i == moments // 2:
            both(f"weather {weather} 100000")
            time.sleep(6)
        for d in dims if i < 3 else r.sample(dims, 4):
            for a in ATTRIBUTES if i < 3 else r.sample(sorted(ATTRIBUTES), 20):
                ask(d, a)
        for t in r.sample(range(DIMS * 2), 4):
            for c in clocks:
                both(f"time of {c} query {OWN}:t{t}")
        for d in dims:
            both(f"execute in {d} run time query {OWN}:t{r.randrange(DIMS * 2)} repetition")
            both(f"execute in {d} run time query day")
        for _ in range(4):
            both(f"time of {r.choice(clocks)} set {OWN}:{r.choice(['m', 'shown'])}{r.choice([0, 3, 6, 9, 12, 15])}")
    print(f"{asked} answers, {wrong} differ")


if __name__ == "__main__":
    if sys.argv[1] == "pack":
        pack(sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else 1)
    else:
        run(int(sys.argv[1]), int(sys.argv[2]), sys.argv[3], int(sys.argv[4]) if len(sys.argv) > 4 else 1, int(sys.argv[5]) if len(sys.argv) > 5 else 12)
