#!/usr/bin/env python3
"""Everything that lives, boats and carts sat on everything else, two of a kind at a time: who may
ride what (/ride), where each of the two sits and which way it looks, on vanilla and on Flint.

usage: ride_sweep.py run OUT_JSON RCON_PORT PASSWORD [scenes=a,b] [riders=a,b] [mounts=a,b]
       ride_sweep.py compare VANILLA_JSON FLINT_JSON

Both servers: a flat world, RCON on, nobody online. Four hundred pairs at a time, ten blocks
apart, in a frozen game; a scene of 12,000 pairs takes about a minute.
"""
import json, os, re, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE]
from behave_sweep import SETUP, wait_ticks
from grid_sweep import Console
from mob_sweep import types

BABY, SMALL, LARGE = ("IsBaby:1b,Age:-24000", *('attributes:[{id:"minecraft:scale",base:%sd}]' % s for s in ("0.6", "1.7")))
# What the riders and what the mounts are.
SCENES = {"grown": ("", ""), "young": (BABY, BABY), "young_riders": (BABY, ""), "young_mounts": ("", BABY), "large_riders": (LARGE, SMALL), "large_mounts": (SMALL, LARGE)}
SIDE, APART, HIGH = 20, 10, -52
YAW = 40


def spot(n):
    return (n % SIDE * APART + 0.5, n // SIDE * APART + 0.5)


def batch(r, scene, pairs):
    of_rider, of_mount = SCENES[scene]
    rows = [{} for _ in pairs]
    for n, (rider, mount) in enumerate(pairs):
        x, z = spot(n)
        for tag, kind, more in (("m", mount, of_mount), ("a", rider, of_rider), ("b", rider, of_rider)):
            r.cmd(f'summon {kind} {x} {HIGH} {z} {{NoAI:1b,Silent:1b,NoGravity:1b,PersistenceRequired:1b,Rotation:[{YAW}f,0f],Tags:["g","{tag}"],CustomName:"g{n}{tag}g"{"," if more else ""}{more}}}')
    # (Before its first tick a mob does not know where its head looks.)
    wait_ticks(r, 2)
    for n in range(len(pairs)):
        x, z = spot(n)
        for tag in "ab":
            here = f"x={x},y={HIGH},z={z},distance=..3,limit=1,sort=nearest"
            rows[n][f"ride {tag}"] = re.sub(r"g\d+(\w)g", r"\1", r.cmd(f"ride @e[tag={tag},{here}] mount @e[tag=m,{here}]"))
    wait_ticks(r, 3)
    at = {}
    for path in ("Pos", "Rotation"):
        for n, tag, data in re.findall(r"g(\d+)([mab])g has the following entity data: \[(.*?)\]", r.long(f"execute as @e[tag=g] run data get entity @s {path}")):
            at[path, int(n), tag] = [float(v.strip(" df")) for v in data.split(",")]
    # (The saved position of who rides is that of its vehicle, but for the height.)
    for n, tag, data in re.findall(r"Teleported g(\d+)([ab])g to ([-\d., E]+)", r.long("execute as @e[tag=g,tag=!m] at @s run tp @s ~ ~ ~")):
        at["Pos", int(n), tag] = [float(v) for v in data.split(",")]
    for n, row in enumerate(rows):
        mount = at.get(("Pos", n, "m"))
        for tag in "ab":
            pos, turn = at.get(("Pos", n, tag)), at.get(("Rotation", n, tag))
            row[f"seat {tag}"] = [round(p - q, 4) + 0.0 for p, q in zip(pos, mount)] if pos and mount else None
            row[f"looks {tag}"] = [round(v, 3) for v in turn] if turn else None
        row["mount looks"] = at.get(("Rotation", n, "m"))
    # (Large cubes would come apart.)
    r.cmd("execute as @e[type=!player] if data entity @s Size run data merge entity @s {Size:0}")
    r.cmd("tp @e[type=!player] 0 -300 0")
    while "Killed" in r.cmd("kill @e[type=!player]"):
        wait_ticks(r, 22)
    return rows


def run(out, port, password, opts):
    r = Console(port, password)
    side = SIDE * APART + 8
    for c in SETUP + ["gamerule max_block_modifications 100000", "gamerule max_entity_cramming 0", "tick freeze", "time set midnight", "forceload remove all", f"forceload add -8 -8 {side} {side}",
                      *(f"fill -8 {y} -8 {side} {y} {side} air" for y in range(-40, -61, -1)), f"fill -8 -61 -8 {side} -61 {side} grass_block"]:
        r.cmd(c)
    time.sleep(3)
    r.cmd("kill @e[type=!player]")
    wait_ticks(r, 25)
    kinds = [t for t, living in types() if (living or re.search("boat|raft|minecart", t)) and t not in ("player", "ender_dragon")]
    riders, mounts = (opts[k].split(",") if k in opts else kinds for k in ("riders", "mounts"))
    found = json.load(open(out)) if os.path.exists(out) else {}
    for scene in opts["scenes"].split(",") if "scenes" in opts else SCENES:
        started = time.time()
        pairs = [(a, b) for b in mounts for a in riders]
        rows = found.setdefault(scene, {})
        for i in range(0, len(pairs), SIDE * SIDE):
            some = pairs[i : i + SIDE * SIDE]
            rows.update({f"{a} on {b}": row for (a, b), row in zip(some, batch(r, scene, some))})
        json.dump(found, open(out, "w"))
        print(f"{scene}: {len(pairs)} pairs, {time.time() - started:.0f} s", flush=True)
    r.cmd("tick unfreeze")
    r.cmd("forceload remove all")


def sides(row):
    """An animal in a full boat looks out to one side or the other, by its number."""
    return {k: [round(v[0] % 180, 3), v[1]] if "looks" in k and v else v for k, v in row.items()}


def compare(a, b):
    a, b = json.load(open(a)), json.load(open(b))
    for scene in a:
        groups, both = {}, set(a[scene]) & set(b.get(scene, {}))
        for pair in sorted(both):
            x, y = a[scene][pair], b[scene][pair]
            if re.search("boat|raft", pair):
                x, y = sides(x), sides(y)
            for k in x:
                if x[k] != y.get(k):
                    groups.setdefault((k, str(x[k]), str(y.get(k))), []).append(pair)
        print(f"== {scene}: {len(both)} pairs, {len({p for g in groups.values() for p in g})} differ")
        for (k, u, v), pairs in sorted(groups.items(), key=lambda g: -len(g[1]))[:80]:
            print(f"  {len(pairs)}x {k}: vanilla {u[:110]} | flint {v[:110]}   ({', '.join(pairs[:4])})")


if __name__ == "__main__":
    if sys.argv[1] == "compare":
        compare(sys.argv[2], sys.argv[3])
    else:
        run(sys.argv[2], int(sys.argv[3]), sys.argv[4], dict(o.split("=", 1) for o in sys.argv[5:]))
