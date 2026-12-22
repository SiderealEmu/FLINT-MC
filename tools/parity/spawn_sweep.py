#!/usr/bin/env python3
"""What every mob is like when it comes into the world with nothing said about it, on vanilla and
on Flint: variant, size, gear and its enchantments, health, speed, the odd left-hander, who rides
whom. Hundreds of each kind are summoned at once in a frozen game and what comes up how often is
compared.

usage: spawn_sweep.py run OUT_JSON RCON_PORT PASSWORD [scenes=a,b] [mobs=a,b] [count=N]
       spawn_sweep.py compare VANILLA_JSON FLINT_JSON [SURE]

Both servers: a flat world, RCON on, nobody online. A scene takes about half a minute.
"""
import json, os, re, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE]
from interact_sweep import save
from mob_sweep import flat, snbt, types
from place_sweep import GROUND, SKIP, Stage

# Where and when: the biome, the difficulty, the day (gear and its enchantments depend on how old
# the world is, black cats on the moon).
YOUNG, OLD, FULL_MOON = 24000 * 4 + 18000, 24000 * 100 + 18000, 24000 * 8 + 18000
SCENES = {
    "easy": ("plains", "easy", YOUNG), "normal": ("plains", "normal", OLD), "hard": ("plains", "hard", OLD), "full_moon": ("forest", "hard", FULL_MOON), "peaceful": ("plains", "peaceful", YOUNG),
    **{b: (b, "hard", OLD) for b in ("desert", "snowy_taiga", "jungle", "savanna_plateau", "old_growth_pine_taiga", "wooded_badlands", "swamp", "mangrove_swamp", "warm_ocean", "cold_ocean",
                                     "meadow", "cherry_grove", "flower_forest", "soul_sand_valley", "warped_forest", "the_end", "lush_caves", "sulfur_caves", "mushroom_fields", "grove", "snowy_plains", "sparse_jungle")},
}
LEFT_OUT = ("UUID", "Pos", "Motion", "Tags", "OnGround", "fall_distance", "Air", "Brain", "HurtTime", "HurtByTimestamp", "EggLayTime", "scute_time", "home_pos", "Rotation", "next_weather_age")


def plain(d):
    """The data without what is different every time, the riders' too."""
    d = {k: v for k, v in d.items() if k not in LEFT_OUT}
    if "Passengers" in d:
        d["Passengers"] = {str(i): plain(p) for i, p in enumerate(d["Passengers"])}
    out = {}
    for k, v in d.items():
        if k == "attributes":
            for a in v:
                a = {**a, **{m["id"]: m["amount"] for m in a.pop("modifiers", [])}}
                # (Until its first tick a mob of vanilla's does not know that it has a speed.)
                if len(a) > 2 or not a["id"].endswith("movement_speed"):
                    out.update({f"@{a['id'].split(':')[-1]} {m}": w for m, w in a.items() if m != "id"})
        elif isinstance(v, dict):
            out.update({f"{k}.{x}": w for x, w in (flat(v) if k != "Passengers" else {f"{n}.{x}": w for n, p in v.items() for x, w in p.items()}).items()} or {k: "{}"})
        else:
            out[k] = v if isinstance(v, str) else json.dumps(v)
    return out


class Crowds(Stage):
    def __init__(self, port, password, only, count):
        super().__init__(port, password, only, "")
        self.count = count
        self.clear()

    def scene(self, name):
        biome, difficulty, day = SCENES[name]
        r = self.r
        self.clear()
        for c in (f"fillbiome -48 {GROUND} -48 -17 {GROUND + 8} -17 {biome}", f"difficulty {difficulty}", f"time set {day}", "weather clear"):
            r.cmd(c)
        side = int(self.count**0.5 + 0.999)
        for i in range(self.count):
            r.cmd(f'summon marker {-46 + (i % side) * 24 / side:.2f} {GROUND} {-46 + (i // side) * 24 / side:.2f}')
        found = {}
        for kind in self.kinds:
            r.cmd(f"execute at @e[type=marker] run summon {kind} ~ ~ ~")
            r.cmd("execute as @e[type=!marker] on passengers run tag @s add rider")
            text = r.cmd("execute as @e[type=!marker,tag=!rider] run data get entity @s")
            found[kind] = [{**plain(snbt(t[: t.rindex("}") + 1])), "what": re.search(r'"?(\w+)"?', kind)[1]} for t in text.split("has the following entity data: ")[1:]]
            # (Large cubes would come apart, and the dead lie there for a second.)
            r.cmd("execute as @e[type=!marker] if data entity @s Size run data merge entity @s {Size:0}")
            r.cmd("tp @e[type=!marker] 0 -300 0")
            r.cmd("kill @e[type=!marker]")
            self.step(22)
            while "passed" in r.cmd("execute if entity @e[type=!marker]"):
                r.cmd("kill @e[type=!marker]")
                self.step(22)
        return found


def number(v):
    try:
        return float(re.sub(r'^"?(-?[\d.E-]+)[bsfdL]?"?$', r"\1", str(v)))
    except ValueError:
        return None


def differences(a, b):
    """(how sure, what, field: both) for two {name: [{field: value}]}. Of what is one of a few
    values how often each comes up, of long numbers how far their distributions are apart."""
    out = []
    for name in a:
        x, y = a[name], b.get(name)
        if not y or not x:
            if bool(x) != bool(y):
                out.append((99, name, f"{len(x)} there | {len(y or [])}"))
            continue
        n, m = len(x), len(y)
        for k in sorted({k for r in x + y for k in r}):
            us, vs = [r.get(k) for r in x], [r.get(k) for r in y]
            nums = [[number(v) for v in l if v is not None] for l in (us, vs)]
            if len({json.dumps(v) for v in us + vs}) > 12 and all(nums) and all(q is not None for l in nums for q in l):
                (p, q) = (sorted(l) for l in nums)
                gap = i = j = 0
                for at in sorted(set(p + q)):
                    while i < len(p) and p[i] <= at:
                        i += 1
                    while j < len(q) and q[j] <= at:
                        j += 1
                    gap = max(gap, abs(i / len(p) - j / len(q)))
                out.append((2 * gap * (len(p) * len(q) / (len(p) + len(q))) ** 0.5, name, f"{k}: {p[0]:.5g}..{p[len(p) // 2]:.5g}..{p[-1]:.5g} | {q[0]:.5g}..{q[len(q) // 2]:.5g}..{q[-1]:.5g}"))
                us, vs = [v is not None for v in us], [v is not None for v in vs]
            seen = {}
            for side, l in enumerate((us, vs)):
                for v in l:
                    seen.setdefault(json.dumps(v), [0, 0])[side] += 1
            for v, (p, q) in seen.items():
                share = (p + q + 1) / (n + m + 2)
                out.append((abs(p / n - q / m) / (share * (1 - share) * (1 / n + 1 / m)) ** 0.5, name, f"{k} is {v}: {p} of {n} | {q} of {m}"))
    return sorted(out, reverse=True)


if __name__ == "__main__":
    if sys.argv[1] == "compare":
        sure = float(sys.argv[4]) if len(sys.argv) > 4 else 4
        a, b = (json.load(open(f)) for f in sys.argv[2:4])
        for scene in a:
            found = differences(a[scene], b.get(scene, {}))
            odd = [d for d in found if d[0] > sure]
            print(f"== {scene}: {len(odd)} of {len(found)}")
            for z, name, what in odd:
                print(f"  {z:.1f} {name}: {what}")
    else:
        opts = dict(o.split("=", 1) for o in sys.argv[5:])
        out, done, started = sys.argv[2], {}, time.time()
        crowds = Crowds(int(sys.argv[3]), sys.argv[4], opts["mobs"].split(",") if "mobs" in opts else None, int(opts.get("count", 200)))
        for name in opts["scenes"].split(",") if "scenes" in opts else SCENES:
            done[name] = crowds.scene(name)
            save(out, done)
            print(f"{name}: {time.time() - started:.0f} s", flush=True)
        for c in ("tick unfreeze", "tick rate 20", "forceload remove all", "difficulty easy"):
            crowds.r.cmd(c)
