#!/usr/bin/env python3
"""What a data pack finds of a player at each moment of a tick, on vanilla and on Flint.

A tick asks functions at many moments: `#tick`, /schedule, command blocks, advancements that ask every tick, what a
mob wears (among the entities), what the player wears and `location` (in the player's own turn). All sorts of
things are done to a player at each of these moments (harm, effects, food, fire, water, experience, items, seats ...), and
at every moment of the ticks that follow a function writes down what it finds: health, food, air, effects, scores
of criteria and statistics, the inventory. Both servers must have written the same.

    python3 tools/parity/moments.py pack FOLDER [MOB]    writes the data pack (with a mob: all that is done to one of these)
    python3 tools/parity/moments.py VANILLA_GAME:RCON:WORLD FLINT_GAME:RCON:WORLD [-d DEED,...] [-v]

(`OnGround` may differ for a tick or two: it depends on when the answers of the test clients come.)
The servers are flat test worlds with that pack in them (vanilla-harness: rcon password `parity`, offline mode).
"""
import glob
import gzip
import json
import math
import os
import re
import sys
import time

MOMENTS = ["tick", "schedule", "block", "old_mob", "asked", "asked_bob", "mob", "worn", "worn_bob"]  # (the old mob was there before the players)
FROM = ["tick", "schedule", "block", "asked", "mob", "worn"]  # when things are done
GAP, SEEN, OVER = 24, 16, 17  # ticks for each thing, how many of them are looked at, when all is put right again
DEEDS = {
    "nothing": [],
    "harm": ["damage @s 3 generic"],
    "harm_twice": ["damage @s 3 generic", "damage @s 5 generic"],
    "harm_by_mob": ["execute as @e[tag=wears] run damage @p[name=Ann] 4 mob_attack by @s"],
    "heal": ["damage @s 9 generic", "effect give @s instant_health 1 0"],
    "instant_damage": ["effect give @s instant_damage 1 0"],
    "poison": ["effect give @s poison 3 2"],
    "wither": ["effect give @s wither 3 2"],
    "regeneration": ["damage @s 9 generic", "effect give @s regeneration 3 3"],
    "hunger": ["effect give @s hunger 3 200"],
    "saturation": ["effect give @s hunger 1 255", "effect give @s saturation 1 3"],
    "absorption": ["effect give @s absorption 1 1", "damage @s 3 generic"],
    "health_boost": ["effect give @s health_boost 1 1", "effect give @s instant_health 1 3"],
    "levitation": ["effect give @s levitation 1 3"],
    "effects": ["effect give @s speed 1", "effect give @s haste 2 1", "effect give @s speed 1 2", "effect give @s glowing 1"],
    "experience": ["experience add @s 40 points"],
    "levels": ["experience add @s 3 levels", "experience add @s 5 points"],
    "orb": ["summon experience_orb ~ ~ ~ {Value:7}"],
    "item": ["summon item ~ ~ ~ {Item:{id:stone,count:3},PickupDelay:0,Motion:[0d,0d,0d]}"],
    "arrow": ["summon arrow ~ ~4 ~ {Motion:[0d,-2d,0d],damage:2d}"],
    "potion": ["summon splash_potion ~ ~3 ~ {Item:{id:splash_potion,components:{potion_contents:{potion:harming}}},Motion:[0d,-1d,0d]}"],
    "cloud": ["summon area_effect_cloud ~ ~ ~ {Duration:12,Radius:2f,potion_contents:{custom_effects:[{id:weakness,duration:9}]}}"],
    "fire": ["setblock ~ ~ ~ fire"],
    "lava": ["setblock ~ ~ ~ lava"],
    "burning": ["damage @s 1 on_fire", "setblock ~ ~ ~ soul_fire", "effect give @s fire_resistance 1"],
    "under_water": ["fill ~ ~ ~ ~ ~1 ~ water"],
    "powder_snow": ["fill ~ ~ ~ ~ ~1 ~ powder_snow"],
    "berries": ["setblock ~ ~ ~ sweet_berry_bush[age=3]"],
    "in_a_wall": ["fill ~ ~ ~ ~ ~1 ~ stone"],
    "cactus": ["setblock ~ ~ ~ cactus"],
    "helmet": ["item replace entity @s armor.head with diamond_helmet", "damage @s 5 mob_attack"],
    "items": ["give @s stone 5", "clear @s stone 2", "item replace entity @s weapon with bread 3"],
    "less_health": ["attribute @s max_health base set 7"],
    "armour": ["attribute @s armor base set 6"],
    "creative": ["gamemode creative @s", "damage @s 3 generic"],
    "spectator": ["effect give @s poison 2 3", "gamemode spectator @s"],
    "seat": ["summon pig ~ ~ ~ {Tags:[seat],NoAI:1b,Silent:1b}", "ride @s mount @n[tag=seat]"],
    "elsewhere": ["tp @s ~3 ~ ~2 90 10"],
    "above": ["tp @s ~ ~5 ~"],
    "totem": ["item replace entity @s weapon.offhand with totem_of_undying", "damage @s 100 generic"],
    "cooldown": ["damage @s 1 generic", "schedule function m:again 5t append"],
    "tnt": ["summon tnt ~ ~ ~2 {fuse:3,explosion_power:2f}"],
    "creeper": ["summon creeper ~ ~ ~3 {ignited:1b,Fuse:3s,NoAI:1b,Silent:1b}"],
    "firework": ["summon firework_rocket ~ ~1 ~1 {Life:0,LifeTime:2,Motion:[0d,0d,0d],FireworksItem:{id:firework_rocket,components:{fireworks:{flight_duration:1,explosions:[{shape:small_ball,colors:[I;255]}]}}}}"],
    "fangs": ["summon evoker_fangs ~ ~ ~ {Warmup:2}"],
    "snowball": ["summon snowball ~ ~4 ~ {Motion:[0d,-1d,0d]}"],
    "fireball": ["summon small_fireball ~ ~4 ~ {Motion:[0d,-1d,0d],acceleration_power:0d}"],
    "skull": ["summon wither_skull ~ ~5 ~ {Motion:[0d,-1d,0d],acceleration_power:0d}"],
    "bullet": ["summon shulker_bullet ~ ~4 ~ {Motion:[0d,-0.5d,0d],Steps:20,TXD:0d,TYD:-0.5d,TZD:0d}"],
    "trident": ["summon trident ~ ~4 ~ {Motion:[0d,-1d,0d]}"],
    "anvil": ["summon falling_block ~ ~5 ~ {BlockState:{Name:anvil},HurtEntities:1b,FallHurtAmount:2f,FallHurtMax:40,DropItem:0b}"],
    "magma": ["setblock ~ ~-1 ~ magma_block"],
    "campfire": ["setblock ~ ~ ~ campfire"],
    "bubbles": ["setblock ~ ~-1 ~ soul_sand", "fill ~ ~ ~ ~ ~4 ~ water"],
    "honey": ["setblock ~ ~-1 ~ honey_block", "tp @s ~ ~2 ~"],
    "web": ["setblock ~ ~ ~ cobweb", "setblock ~ ~1 ~ cobweb"],
    "portal": ["fill ~ ~ ~ ~ ~1 ~ nether_portal"],
    "turtle": ["item replace entity @s armor.head with turtle_helmet"],
    "wither_rose": ["setblock ~ ~ ~ wither_rose"],
    "void": ["damage @s 4 out_of_world"],
    "starve": ["damage @s 4 starve", "damage @s 6 magic"],
    "adventure": ["gamemode adventure @s", "damage @s 2 generic"],
    "modifiers": ["attribute @s max_health modifier add m:x 6 add_value", "attribute @s safe_fall_distance modifier add m:y -3 add_value", "tp @s ~ ~2 ~"],
    "infinite": ["effect give @s resistance infinite 0", "effect give @s absorption infinite 0", "damage @s 6 generic", "effect clear @s absorption"],
    "protection": ["item replace entity @s armor.chest with iron_chestplate[enchantments={protection:4},damage=238]", "execute as @e[tag=wears] run damage @p[name=Ann] 6 mob_attack by @s"],
    "steps": ["tp @s ~1 ~ ~", "tp @s ~1 ~ ~", "damage @s 1 fall"],
    "weather": ["weather rain 1", "damage @s 1 on_fire", "setblock ~ ~ ~ fire"],
    "sizes": ["attribute @s scale base set 2", "fill ~ ~ ~ ~ ~2 ~ water"],
    "fast_fall": ["tp @s ~ ~9 ~", "effect give @s slow_falling 1", "effect give @s jump_boost 1 3"],
    "unmount": ["summon minecart ~ ~ ~ {Tags:[seat]}", "ride @s mount @n[tag=seat]", "schedule function m:off 3t append"],
}
FIELDS = """Health AbsorptionAmount foodLevel foodSaturationLevel foodExhaustionLevel foodTickTimer Air Fire HurtTime HurtByTimestamp DeathTime XpTotal XpLevel XpP Score
TicksFrozen PortalCooldown Pos Motion fall_distance OnGround FallFlying active_effects Inventory equipment SelectedItemSlot playerGameType attributes""".split()
OF_MOBS = """Health AbsorptionAmount Air Fire HurtTime HurtByTimestamp DeathTime TicksFrozen PortalCooldown Pos Motion fall_distance OnGround FallFlying active_effects equipment
attributes Age InLove last_hurt_by_player_memory_time ticks_since_last_hurt_by_mob""".split()
FOR_PLAYERS = ("experience ", "gamemode ", "give ", "clear ")
SCORES = {
    "health": "health", "food": "food", "air": "air", "armor": "armor", "xp": "xp", "level": "level", "deaths": "deathCount",
    "taken": "minecraft.custom:minecraft.damage_taken", "absorbed": "minecraft.custom:minecraft.damage_absorbed", "played": "minecraft.custom:minecraft.play_time",
    "since": "minecraft.custom:minecraft.time_since_death", "picked": "minecraft.picked_up:minecraft.stone", "totems": "minecraft.used:minecraft.totem_of_undying",
}


def pack(folder, mob=None):
    who = "@e[tag=subject,limit=1]" if mob else "Ann"
    scores, fields = ({}, OF_MOBS) if mob else (SCORES, FIELDS)
    files = {"pack.mcmeta": json.dumps({"pack": {"description": "moments", "min_format": 100, "max_format": 200}})}

    def fn(name, lines):
        files[f"data/m/function/{name}.mcfunction"] = "\n".join(lines) + "\n"

    def put(kind, name, what):
        files[f"data/m/{kind}/{name}.json"] = json.dumps(what)

    fn("ready", ["scoreboard objectives add m dummy", *(f"scoreboard objectives add {k} {v}" for k, v in scores.items()),
                 "scoreboard players set #c m -20", "scoreboard players set #w m 0", "scoreboard players set #go m 0"])
    def zombie(at, tags, enchantment):
        boots = '{id:leather_boots,components:{enchantments:{"m:' + enchantment + '":1},unbreakable:{}}}'
        return f"summon zombie {at} {{Tags:[{tags}],NoAI:1b,Silent:1b,PersistenceRequired:1b,Invulnerable:1b,equipment:{{feet:{boots},head:{{id:stone}}}}}}"

    boots = "item replace entity @s armor.feet with leather_boots[enchantments={\"m:worn\":1},unbreakable={}]"
    fn("begin", ["fill -4 -61 -4 10 -61 10 stone", "fill -4 -60 -4 10 -50 10 air", "setblock 9 -61 9 repeating_command_block{auto:1b,Command:\"execute as " + who + " at @s run function m:at/block\"}",
                 "gamerule spawn_mobs false", "gamerule random_tick_speed 0", "gamerule fire_spread_radius_around_player 0", "gamerule send_command_feedback false",
                 "gamerule respawn_radius 0", "gamerule mob_drops false", "gamerule block_drops false", "difficulty normal", "weather clear",
                 # (Nobody is after the players, and the sun wears down no helmets.)
                 *(["time set midnight", "gamemode creative @a"] if mob else ["time set day"]),
                 zombie("8.5 -60 8.5", "wears,stays", "mob"),
                 f"execute as Bob run {boots}", "tp Bob 6.5 -60 0.5", *(["tp Ann 3.5 -60 7.5", "function m:anew"] if mob else ["tp Ann 0.5 -60 0.5 0 0"]), *([] if mob else [f"execute as {who} at @s run function m:right"]), 
                 *(f"scoreboard players set Ann {k} 0" for k in ("played", "since", "taken", "absorbed", "picked", "totems", "deaths")), "schedule function m:schedule 1t", "scoreboard players set #go m 1"])
    fn("tick", ["execute if score #go m matches 1 run function m:goes"])
    fn("goes", ["scoreboard players add #c m 1", f"execute if score #c m matches {GAP} run scoreboard players add #w m 1", f"execute if score #c m matches {GAP} run scoreboard players set #c m 0",
                f"execute if score #c m matches {OVER} as {who} at @s run function m:over", f"execute if score #c m matches {OVER + 2} {'' if mob else f'as {who} at @s '}run function m:right",
                f"execute as {who} at @s run function m:at/tick"])
    fn("schedule", ["schedule function m:schedule 1t", f"execute as {who} at @s run function m:at/schedule"])
    # (A drop of water puts out what burns.)
    fn("over", ["kill @e[type=!player,tag=!stays]", "effect clear @s", "gamemode survival @s", "ride @s dismount", "tp @s 0.5 -60 0.5 0 0", "fill -3 -60 -3 5 -50 5 air", "fill -3 -61 -3 5 -61 5 stone", "setblock 0 -60 0 water"])
    fn("right", ["fill -3 -60 -3 5 -50 5 air", "fill -3 -61 -3 5 -61 5 stone", "attribute @s max_health base reset", "attribute @s armor base reset", "attribute @s scale base reset", "attribute @s max_health modifier remove m:x",
                 "attribute @s safe_fall_distance modifier remove m:y", "weather clear", "effect give @s instant_health 1 9 true", "effect give @s saturation 1 9 true",
                 "experience set @s 0 points", "experience set @s 0 levels", "clear @s", boots, "kill @e[type=!player,tag=!stays]"])
    if mob:
        # (The old one dies far off.)
        fn("right", ["fill -3 -60 -3 5 -50 5 air", "fill -3 -61 -3 5 -61 5 stone", "weather clear", "kill @e[type=!player,tag=!stays]", "execute as @e[tag=subject] run function m:goes_off", "function m:anew"])
        fn("goes_off", ["tag @s remove subject", "tag @s remove stays", "tp @s 9.5 -60 0.5", "kill @s"])
        fn("anew", [f"summon {mob} 0.5 -60 0.5 {{Tags:[subject,stays],PersistenceRequired:1b,Silent:1b,equipment:{{head:{{id:stone}},feet:{{id:leather_boots,components:{{enchantments:{{\"m:worn\":1}},unbreakable:{{}}}}}}}},"
                    "attributes:[{id:movement_speed,base:0d},{id:jump_strength,base:0d}]}"])
    fn("again", [f"execute as {who} run damage @s 2 generic"])
    fn("off", ["ride Ann dismount"])
    for d, lines in DEEDS.items():
        lines = [x.replace("@p[name=Ann]", who) for x in lines if not mob or not x.startswith(FOR_PLAYERS)]
        fn(f"deed/{d}", lines or ["scoreboard players add #n m 1"])
    log = ["data modify storage m:log l append value {}"]
    for k, (to, what) in {"w": ("#w", "m"), "c": ("#c", "m"), **{f"s_{s}": ("@s", s) for s in scores}}.items():
        log.append(f"execute store result storage m:log l[-1].{k} int 1 run scoreboard players get {to} {what}")
    log += [f"data modify storage m:log l[-1].{f} set from entity @s {f}" for f in fields]
    fn("look", log)
    for m in MOMENTS:
        lines = [f"execute if score #c m matches 0..{SEEN} run function m:look", f"execute if score #c m matches 0..{SEEN} run data modify storage m:log l[-1].at set value {m}"]
        if m in FROM:
            lines.append(f"execute if score #c m matches 1 run function m:do/{m}")
            fn(f"do/{m}", [f"execute if score #w m matches {i * len(FROM) + FROM.index(m)} run function m:deed/{d}" for i, d in enumerate(DEEDS)])
        fn(f"at/{m}", lines)
    fn("asks", ["advancement revoke @s only m:asks", f"execute if entity @s[name=Ann] as {who} at @s run function m:at/asked", f"execute if entity @s[name=Bob] as {who} at @s run function m:at/asked_bob"])
    put("advancement", "asks", {"criteria": {"x": {"trigger": "minecraft:tick"}}, "rewards": {"function": "m:asks"}})
    fn("wears", [f"execute if entity @s[{'tag=subject' if mob else 'name=Ann'}] at @s run function m:at/worn", f"execute if entity @s[name=Bob] as {who} at @s run function m:at/worn_bob"])
    fn("wears_mob", [f"execute as {who} at @s run function m:at/mob"])
    fn("wears_old", [f"execute as {who} at @s run function m:at/old_mob"])
    fn("early", [zombie("9.5 -60 5.5", "stays", "old")])
    cost = {"base": 1, "per_level_above_first": 1}
    for name, f in (("worn", "m:wears"), ("mob", "m:wears_mob"), ("old", "m:wears_old")):
        put("enchantment", name, {"description": name, "supported_items": "#minecraft:enchantable/armor", "weight": 1, "max_level": 1, "min_cost": cost, "max_cost": cost, "anvil_cost": 1,
                                  "slots": ["armor"], "effects": {"minecraft:tick": [{"effect": {"type": "minecraft:run_function", "function": f}}]}})
    files["data/minecraft/tags/function/tick.json"] = json.dumps({"values": ["m:tick"]})
    for path, text in files.items():
        path = os.path.join(folder, path)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            f.write(text)


def said(field, x, start, mob):
    """A value without what is left to chance: the way of a blow from nowhere, the order of effects and attributes,
    and what adds up over all deeds (`start`: what was found as this deed began)."""
    if mob and field == "Pos" and x and start:
        (x, y, z), (a, _, b) = ([float(n[:-1]) for n in p] for p in (x, start))
        return [round(math.hypot(x - a, z - b), 2), y]
    if field == "Motion" and x:
        x, y, z = (float(n[:-1]) for n in x)
        return [round(math.hypot(x, z), 2 if mob else 9), y]
    if field in ("active_effects", "attributes") and x:
        return sorted(x, key=lambda e: e["id"])
    if field in ("foodExhaustionLevel", "Score", "XpTotal", "s_xp", "s_taken") and x and start:
        return round(float(x.rstrip("f")) - float(start.rstrip("f")), 4)
    return x


def play(where, deeds):
    import command_fuzz as cf
    import typed_fuzz as tf
    import world_swap as ws
    game, rcon, world = where.split(":")
    r = cf.Rcon(int(rcon))
    r.cmd("function m:ready")
    r.cmd("forceload add -1 -1 12 12")
    time.sleep(2)
    r.cmd("function m:early")
    for name in ("Ann", "Bob"):  # (One after the other: their turns go by that.)
        tf.join(int(game), [name])
    for c in ("gamemode survival @a", "gamerule max_command_sequence_length 1000000", "tick rate 100"):
        r.cmd(c)
    time.sleep(1)
    score = lambda who: int((re.findall(r"has (-?\d+)", r.cmd(f"scoreboard players get {who} m")) or [0])[0])  # noqa: E731
    first, last = 0, len(DEEDS)
    if deeds:
        at = [list(DEEDS).index(d) for d in deeds]
        first, last = min(at), max(at) + 1
    r.cmd(f"scoreboard players set #w m {first * len(FROM)}")
    r.cmd("function m:begin")
    end = time.time() + 300
    while score("#w") < last * len(FROM):
        if time.time() > end:
            raise SystemExit(f"{where}: it does not go on: {score('#w')} {score('#c')}")
        time.sleep(0.2)
    r.cmd("scoreboard players set #go m 0")
    r.cmd("tick rate 20")
    r.cmd("save-all flush")
    time.sleep(1)
    files = [f for f in glob.glob(f"{world}/data/**/*command_storage*", recursive=True) if "m" in re.split(r"[/_.]", f[len(world):])]
    out = {}
    for path in files:
        raw = open(path, "rb").read()
        said = ws.nbt(gzip.decompress(raw) if raw[:2] == b"\x1f\x8b" else raw)
        for e in said.get("data", said).get("contents", {}).get("log", {}).get("l", []):
            out.setdefault((int(e.pop("w")), int(e.pop("c"))), []).append((e.pop("at"), e))
    if not out:
        raise SystemExit(f"{where}: nothing was written down ({files})")
    return out


def main():
    if sys.argv[1] == "pack":
        return pack(*sys.argv[2:4])
    args, sys.argv = sys.argv[1:], ["x", "0", "0", "0", "1", "1"]
    import concurrent.futures as c
    deeds = args[args.index("-d") + 1].split(",") if "-d" in args else []
    with c.ThreadPoolExecutor() as pool:
        v, f = pool.map(lambda p: play(p, deeds), args[:2])
    ways, looks, apart = 0, 0, {}
    names = list(DEEDS)
    for key in sorted(k for k in v.keys() | f.keys() if not deeds or k[0] < len(FROM) * len(DEEDS) and names[k[0] // len(FROM)] in deeds):
        w, tick = key
        if w >= len(FROM) * len(DEEDS) or tick < 0:
            continue
        ways += tick == 0
        a, b = v.get(key, []), f.get(key, [])
        looks += len(a)
        deed = f"{names[w // len(FROM)]} from {FROM[w % len(FROM)]}"
        if [x[0] for x in a] != [x[0] for x in b]:
            apart.setdefault((deed, "the order"), []).append((tick, "", [x[0] for x in a], [x[0] for x in b]))
            continue
        for (at, x), (_, y) in zip(a, b):
            for k in sorted(x.keys() | y.keys()):
                p, q = (said(k, e.get(k), s[(w, 0)][0][1].get(k), "foodLevel" not in x) for e, s in ((x, v), (y, f)))
                if p != q:
                    apart.setdefault((deed, k), []).append((tick, at, p, q))
    for (deed, k), found in apart.items():
        print(f"{deed}: {k}, {len(found)} times")
        for tick, at, x, y in found[:200 if "-v" in args else 2]:
            print(f"    tick {tick} {at}\n      V {x}\n      F {y}")
    print(f"{ways} things done, looked at {looks} times, {len({d for d, _ in apart})} of them differ")
    return bool(apart)


if __name__ == "__main__":
    sys.dont_write_bytecode = True
    sys.path[:0] = [os.path.dirname(os.path.abspath(__file__)), os.path.dirname(os.path.dirname(os.path.abspath(__file__)))]
    sys.exit(main())
