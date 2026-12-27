#!/usr/bin/env python3
"""What is set going in one dimension from another, tick by tick, on vanilla and on Flint.

Functions that run between two ticks (from the console), every tick (`#tick`), by /schedule, by an
advancement that asks every tick, and by command blocks of each dimension set the same things going in the
overworld, the Nether and the End: repeaters, observers, lamps, sand, water, lava, TNT, items about to
vanish, clouds, command blocks and scheduled functions. A second function looks at all of them every tick. Both
servers must have seen the same after the same number of ticks.

    python3 tools/parity/other_levels.py pack FOLDER        writes the data pack
    python3 tools/parity/other_levels.py VANILLA_GAME:RCON FLINT_GAME:RCON [TICKS]

The servers are flat test worlds with that pack in them (vanilla-harness: rcon password `parity`, offline mode).
"""
import json
import os
import re
import sys
import time

DIMS = {"o": "overworld", "n": "the_nether", "e": "the_end"}
WAYS = ["console", "tick", "schedule", "advancement", "block_o", "block_n", "block_e"]
# Where, what is done, what is looked for.
THINGS = {
    "lamp": (["setblock ~1 ~ ~1 redstone_lamp[lit=true]", "setblock ~1 ~1 ~1 stone"], "if block ~1 ~ ~1 redstone_lamp[lit=true]"),
    "repeater": (["setblock ~4 ~ ~1 repeater[facing=east,delay=2]", "setblock ~3 ~ ~1 repeater[facing=east,delay=1]", "setblock ~5 ~ ~1 redstone_block"], "if block ~4 ~ ~1 repeater[powered=true]"),
    "second": ([], "if block ~3 ~ ~1 repeater[powered=true]"),
    "observer": (["setblock ~7 ~ ~1 observer[facing=up]", "setblock ~7 ~1 ~1 dirt"], "if block ~7 ~ ~1 observer[powered=true]"),
    "sand": (["setblock ~10 ~5 ~1 sand"], "if entity @e[type=falling_block,x=~10,y=~2,z=~1,distance=..6]"),
    "landed": ([], "if block ~10 ~ ~1 sand"),
    "water": (["setblock ~2 ~ ~8 water"], "if block ~3 ~ ~8 water"),
    "lava": (["setblock ~10 ~ ~8 lava"], "if block ~11 ~ ~8 lava"),
    "tnt": (["summon tnt ~13 ~3 ~13 {fuse:6,explosion_power:0f}"], "if entity @e[type=tnt,x=~13,y=~2,z=~13,distance=..6]"),
    "item": (["summon item ~6 ~ ~13 {Item:{id:stone},Age:5993s}"], "if entity @e[type=item,x=~6,y=~,z=~13,distance=..3]"),
    "cloud": (["summon area_effect_cloud ~1 ~ ~13 {Duration:5}"], "if entity @e[type=area_effect_cloud,x=~1,y=~,z=~13,distance=..3]"),
    "scheduled": (["schedule function o:{me}/one 1t append", "schedule function o:{me}/three 3t append"], "if score {me}_s n matches 1"),
    "after": ([], "if score {me}_s n matches 2"),
}


def pack(folder):
    files = {"pack.mcmeta": json.dumps({"pack": {"description": "other levels", "min_format": 100, "max_format": 200}})}

    def fn(name, lines):
        files[f"data/o/function/{name}.mcfunction"] = "\n".join(lines) + "\n"

    look, clear, loads = ["scoreboard players add #ticks n 1"], [], []
    for w, way in enumerate(WAYS):
        go = []
        for d, dim in DIMS.items():
            me, x = f"{way}_{d}", 16 * w + 160
            loads.append(f"execute in {dim} run forceload add {x} 160 {x + 15} 175")
            clear.append(f"execute in {dim} run fill {x} 149 160 {x + 15} 156 175 air")
            clear.append(f"execute in {dim} run fill {x} 149 160 {x + 15} 149 175 stone")
            go.append(f"execute in {dim} positioned {x} 150 160 run function o:{me}/go")
            lines = [f"execute store result score {me}_time n run time query gametime"]
            lines += [c.replace("{me}", me) for does, _ in THINGS.values() for c in does]
            lines.append(f"setblock ~13 ~ ~1 repeating_command_block{{auto:1b,Command:\"scoreboard players add {me}_r n 1\"}}")
            fn(f"{me}/go", lines)
            fn(f"{me}/one", [f"scoreboard players set {me}_s n 1"])
            fn(f"{me}/three", [f"scoreboard players set {me}_s n 2"])
            for thing, (_, there) in THINGS.items():
                at = re.sub(r"([xyz])=~(\d*)", lambda m: f"{m[1]}={dict(x=x, y=150, z=160)[m[1]] + int(m[2] or 0) + 0.5}", there.replace("{me}", me))
                look += [f"execute in {dim} positioned {x} 150 160 store success score #it n {at}", f"execute store result storage o:seen {me}.{thing}[-1] int 1 run scoreboard players get #it n"]
                look.insert(-2, f"data modify storage o:seen {me}.{thing} append value 0")
            look += [f"data modify storage o:seen {me}.blocks append value 0", f"execute store result storage o:seen {me}.blocks[-1] int 1 run scoreboard players get {me}_r n"]
        fn(f"{way}/all", go)
    fn("ready", ["scoreboard objectives add n dummy", *loads])
    fn("clear", ["scoreboard players set * n 0", *clear])
    fn("tick", ["execute if score #look n matches 1 run function o:look", "execute if score #tick n matches 1 run scoreboard players set #ask n 1", "execute if score #tick n matches 1 run function o:tick/all", "scoreboard players set #tick n 0"])
    fn("look", look)
    fn("asked", ["advancement revoke @s only o:asks", "execute if score #ask n matches 1 run function o:advancement/all", "scoreboard players set #ask n 0"])
    files["data/minecraft/tags/function/tick.json"] = json.dumps({"values": ["o:tick"]})
    files["data/o/advancement/asks.json"] = json.dumps({"criteria": {"x": {"trigger": "minecraft:tick"}}, "rewards": {"function": "o:asked"}})
    for path, text in files.items():
        path = os.path.join(folder, path)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            f.write(text)


def play(ports, ticks):
    import command_fuzz as cf
    import typed_fuzz as tf
    game, rcon = map(int, ports.split(":"))
    r = cf.Rcon(rcon)
    tf.join(game, ["Ann"])
    for c in ("function o:ready", "gamerule max_command_sequence_length 1000000", "gamerule spawn_mobs false", "gamerule random_tick_speed 0", "gamemode creative Ann", "tick freeze", "tick rate 100"):
        r.cmd(c)

    def step(n):
        now = lambda: int(re.findall(r"(\d+) tick", r.cmd("time query gametime"))[0])  # noqa: E731
        goal = now() + n
        r.cmd(f"tick step {n}")
        for _ in range(3000):
            if now() >= goal:
                return
            time.sleep(0.01)
        raise SystemExit(f"{ports}: the ticks do not go on")

    for _ in range(600):  # (Land that has to be made first.)
        if all("passed" in r.cmd(f"execute in {d} if loaded {16 * w + 160} 150 160") for d in DIMS.values() for w in range(len(WAYS))):
            break
        time.sleep(0.05)
    step(5)
    r.cmd("function o:clear")
    step(5)
    start = int(re.findall(r"(\d+) tick", r.cmd("time query gametime"))[0])
    for c in ("scoreboard players set #look n 1", "scoreboard players set #tick n 1", "schedule function o:schedule/all 1t"):
        r.cmd(c)
    for d, dim in DIMS.items():
        r.cmd(f"execute in {dim} run setblock 175 156 175 command_block{{auto:1b,Command:\"function o:block_{d}/all\"}}")
    r.cmd("function o:console/all")
    step(ticks)
    out = {}
    for way in WAYS:
        for d in DIMS:
            me = f"{way}_{d}"
            said = r.cmd(f"data get storage o:seen {me}")
            for name, values in re.findall(r"(\w+): \[([^\]]*)\]", said):
                out[f"{me}.{name}"] = values.replace(" ", "")
            got = re.findall(r"has (-?\d+)", r.cmd(f"scoreboard players get {me}_time n"))
            out[f"{me}.time"] = str(int(got[0]) - start) if got else "never"
    return out


def a_tick_apart(a, b):
    """One of the two saw something a tick longer."""
    a, b = sorted((a.split(","), b.split(",")), key=lambda x: x.count("1"))
    first = b.index("1") if "1" in b else 0
    return a == b[:first] + b[first + 1:] + ["0"]


def main():
    if sys.argv[1] == "pack":
        return pack(sys.argv[2])
    args, sys.argv = sys.argv, ["x", "0", "0", "0", "1", "1"]
    import concurrent.futures as c
    ticks = int(args[3]) if len(args) > 3 else 40
    with c.ThreadPoolExecutor() as pool:
        v, f = pool.map(lambda p: play(p, ticks), args[1:3])
    apart = [k for k in sorted(v.keys() | f.keys()) if v.get(k) != f.get(k)]
    # (Whether the Nether or the End ticks first hangs on how vanilla's registry of dimensions is hashed.)
    order = [k for k in apart if k.startswith(("block_n_e.", "block_e_n.")) and a_tick_apart(v.get(k, ""), f.get(k, ""))]
    apart = [k for k in apart if k not in order]
    still = sum(len(set(x.split(","))) < 2 for k, x in v.items() if not k.endswith(".time"))
    for k in apart:
        print(k, "\n  V", v.get(k), "\n  F", f.get(k))
    print(f"{len(v)} things looked at for {ticks} ticks ({still} of them never changed), {len(apart)} different, {len(order)} by the order of the Nether and the End")
    return bool(apart)


if __name__ == "__main__":
    sys.dont_write_bytecode = True
    sys.path[:0] = [os.path.dirname(os.path.abspath(__file__)), os.path.dirname(os.path.dirname(os.path.abspath(__file__)))]
    sys.exit(main())
