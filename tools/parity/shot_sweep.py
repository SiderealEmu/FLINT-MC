#!/usr/bin/env python3
"""Everything that flies and hits (arrows, fireballs, potions, wind charges, falling anvils...) let
go at everything that lives, boats and carts: what it does to them and what is left of it, on
vanilla and on Flint.

usage: shot_sweep.py run OUT_JSON RCON_PORT PASSWORD [scenes=a,b] [shots=a,b] [mobs=a,b]
       shot_sweep.py compare VANILLA_JSON FLINT_JSON

Both servers: a flat world, RCON on, nobody online. Four hundred pairs at a time, ten blocks
apart, in a frozen game; a scene of 5,000 pairs takes about a minute.

Scenes: `nobody` shot it, `own_kind` (another one like the mob did), `zombie` and `player_pet`
(a wolf with an owner did, at tame ones of the same owner).
"""
import json, os, re, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE]
from behave_sweep import SETUP, wait_ticks
from grid_sweep import Console, short
from mob_sweep import types

SIDE, APART = 20, 10
FAST = "Motion:[3d,0d,0d]"


def potion(kind, effect):
    return kind, FAST + ',Item:{id:"minecraft:%s",count:1,components:{potion_contents:{potion:"%s"}}}' % (kind, effect)


# What is summoned beside the mob, moving towards it.
SHOTS = {
    "arrow": ("arrow", FAST), "slow_arrow": ("arrow", "Motion:[0.9d,0d,0d]"), "burning_arrow": ("arrow", FAST + ",Fire:100s,HasVisualFire:1b"), "piercing_arrow": ("arrow", FAST + ",PierceLevel:2b"),
    "strong_arrow": ("arrow", FAST + ",damage:9d"), "tipped_arrow": ("arrow", FAST + ',item:{id:"minecraft:tipped_arrow",count:1,components:{potion_contents:{potion:"poison"}}}'),
    "harming_arrow": ("arrow", FAST + ',item:{id:"minecraft:tipped_arrow",count:1,components:{potion_contents:{potion:"harming"}}}'), "spectral_arrow": ("spectral_arrow", FAST),
    "punch_arrow": ("arrow", FAST + ',weapon:{id:"minecraft:bow",count:1,components:{enchantments:{punch:2}}}'), "power_arrow": ("arrow", FAST + ',weapon:{id:"minecraft:bow",count:1,components:{enchantments:{power:5,flame:1}}}'),
    "trident": ("trident", FAST), "impaling_trident": ("trident", FAST + ',item:{id:"minecraft:trident",count:1,components:{enchantments:{impaling:5}}}'),
    "snowball": ("snowball", FAST), "egg": ("egg", FAST), "ender_pearl": ("ender_pearl", FAST), "experience_bottle": ("experience_bottle", FAST), "llama_spit": ("llama_spit", FAST), "shulker_bullet": ("shulker_bullet", FAST),
    **{f"splash_{e}": potion("splash_potion", e) for e in ("water", "strong_healing", "harming", "poison", "slowness", "weakness", "infested")}, "lingering_harming": potion("lingering_potion", "harming"), "lingering_water": potion("lingering_potion", "water"),
    "small_fireball": ("small_fireball", FAST), "fireball": ("fireball", FAST), "strong_fireball": ("fireball", FAST + ",ExplosionPower:3b"), "dragon_fireball": ("dragon_fireball", FAST),
    "wither_skull": ("wither_skull", FAST), "blue_skull": ("wither_skull", FAST + ",dangerous:1b"), "wind_charge": ("wind_charge", FAST), "breeze_wind_charge": ("breeze_wind_charge", FAST),
    "firework": ("firework_rocket", FAST + ',ShotAtAngle:1b,LifeTime:20,FireworksItem:{id:"minecraft:firework_rocket",count:1,components:{fireworks:{flight_duration:1b,explosions:[{shape:"large_ball",colors:[I;255]},{shape:"star",colors:[I;255]}]}}}'),
    "fangs": ("evoker_fangs", "Warmup:0"), "anvil": ("falling_block", 'BlockState:{Name:"minecraft:anvil"},HurtEntities:1b,FallHurtAmount:2f,FallHurtMax:40,Time:1,fall_distance:6d'),
    "stalactite": ("falling_block", 'BlockState:{Name:"minecraft:pointed_dripstone",Properties:{vertical_direction:"down",thickness:"tip"}},HurtEntities:1b,FallHurtAmount:6f,FallHurtMax:40,Time:1,fall_distance:3d'),
    "cloud": ("area_effect_cloud", 'Radius:3f,Duration:60,WaitTime:0,ReapplicationDelay:5,potion_contents:{potion:"regeneration"}'),
}
ON_IT, ABOVE = ("fangs", "cloud"), ("anvil", "stalactite")
TAME = "Owner:[I;1,2,3,4],Tame:1b"
SCENES = {"nobody": None, "own_kind": "", "zombie": "zombie", "player_pet": "wolf"}
# (These blow up and take their neighbours with them.)
LEFT_OUT = ("player", "ender_dragon", "tnt_minecart")
LOOKS = (1, 2, 9)


def spot(n):
    return n % SIDE * APART + 0.5, n // SIDE * APART + 0.5


def batch(r, scene, pairs):
    rows = [{} for _ in pairs]
    by = SCENES[scene]
    tame = TAME + "," if scene == "player_pet" else ""
    for n, (shot, mob) in enumerate(pairs):
        x, z = spot(n)
        still = "NoAI:1b,Silent:1b,PersistenceRequired:1b"
        r.cmd(f'summon {mob} {x} -60 {z} {{{still},{tame}Tags:["g","m"],CustomName:"g{n}mg"}}')
        if by is not None:
            r.cmd(f'summon {by or mob} {x} -60 {z + 4.5} {{{still},{tame}Tags:["g","o"],CustomName:"g{n}og",UUID:[I;7,7,7,{n}]}}')
    wait_ticks(r, 2)
    for n, (shot, mob) in enumerate(pairs):
        x, z = spot(n)
        kind, nbt = SHOTS[shot]
        at = f"{x} -60 {z}" if shot in ON_IT else f"{x} -57 {z}" if shot in ABOVE else f"{x - 2.9} -59.85 {z}"
        r.cmd(f'summon {kind} {at} {{{nbt},{f"Owner:[I;7,7,7,{n}]," if by is not None else ""}Tags:["g","p"],CustomName:"g{n}pg"}}')
    done = 0
    for tick in LOOKS:
        wait_ticks(r, tick - done)
        done = tick
        for path in ("Health", "Motion", "Pos", "Fire", "active_effects", "inGround", "TicksFrozen", "AbsorptionAmount"):
            for n, who, data in re.findall(r"g(\d+)([mop])g has the following entity data: (.*?)(?=g\d+[mop]g has the following|$)", r.long(f"execute as @e[tag=g] run data get entity @s {path}"), re.S):
                n = int(n)
                if path in ("Motion", "Pos"):
                    v = [float(p.strip(" d")) for p in data.strip()[1:-1].split(",")]
                    if path == "Pos":
                        x, z = spot(n)
                        v = [v[0] - x, v[1] + 60, v[2] - z]
                    data = str([round(p, 3) + 0.0 for p in v])
                    if who == "p" and path == "Motion":
                        data = str(round(sum(p * p for p in v) ** 0.5, 3))
                rows[n][f"{tick} {who} {path}"] = short(data) if path == "active_effects" else data.strip()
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
    kinds = [t for t, living in types() if (living or re.search("boat|raft|minecart", t)) and t not in LEFT_OUT]
    shots, mobs = opts["shots"].split(",") if "shots" in opts else list(SHOTS), opts["mobs"].split(",") if "mobs" in opts else kinds
    found = json.load(open(out)) if os.path.exists(out) else {}
    for scene in opts["scenes"].split(",") if "scenes" in opts else SCENES:
        started = time.time()
        pairs = [(a, b) for a in shots for b in mobs]
        rows = found.setdefault(scene, {})
        for i in range(0, len(pairs), SIDE * SIDE):
            some = pairs[i : i + SIDE * SIDE]
            rows.update({f"{a} at {b}": row for (a, b), row in zip(some, batch(r, scene, some))})
            for y in (-60, -59, -58):
                r.cmd(f"fill -8 {y} -8 {side} {y} {side} air")
        json.dump(found, open(out, "w"))
        print(f"{scene}: {len(pairs)} pairs, {time.time() - started:.0f} s", flush=True)
    r.cmd("tick unfreeze")
    r.cmd("forceload remove all")


def compare(a, b):
    a, b = json.load(open(a)), json.load(open(b))
    for scene in a:
        groups, both = {}, set(a[scene]) & set(b.get(scene, {}))
        for pair in sorted(both):
            x, y = a[scene][pair], b[scene][pair]
            shot, mob = pair.split(" at ")
            for k in sorted(set(x) | set(y)):
                if x.get(k) != y.get(k):
                    groups.setdefault((k, str(x.get(k)), str(y.get(k))), []).append(pair)
        print(f"== {scene}: {len(both)} pairs, {len({p for g in groups.values() for p in g})} differ")
        for (k, u, v), pairs in sorted(groups.items(), key=lambda g: -len(g[1]))[:80]:
            print(f"  {len(pairs)}x {k}: vanilla {u[:110]} | flint {v[:110]}   ({', '.join(pairs[:4])})")


if __name__ == "__main__":
    if sys.argv[1] == "compare":
        compare(sys.argv[2], sys.argv[3])
    else:
        run(sys.argv[2], int(sys.argv[3]), sys.argv[4], dict(o.split("=", 1) for o in sys.argv[5:]))
