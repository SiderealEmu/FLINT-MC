#!/usr/bin/env python3
"""Every mob with every item at its feet or in a dispenser, with every effect, in every kind of
armour under every kind of damage: what became of it, on vanilla and on Flint.

usage: grid_sweep.py run OUT_JSON RCON_PORT PASSWORD [scene=..] [mobs=a,b] [things=a,b]
       grid_sweep.py compare VANILLA_JSON FLINT_JSON

Both servers: a flat world, RCON on. Four hundred pairs of a mob without AI and a thing at a
time, six blocks apart, in a frozen game; a scene takes about half a minute.

Items at its feet (which it takes, how many, where it keeps them, what it drops for them):
`plain` (as summoned), `taker` (CanPickUpLoot), `baby`, `worn` (in iron, with an iron sword and a
shield, all sure to drop), `gold` (the same in gold), `same` (holding such an item).
Items in a dispenser: `dispenser`, `dispenser_tame`, `dispenser_taker`, `dispenser_worn`.
Effects for three seconds: `effects`, `effects_strong` (level IV), `effects_death` (then killed).
Damage of ten on `armour:SET` (see ARMOUR), one of each kind.
"""
import json, os, re, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
from behave_sweep import SETUP, wait_ticks
from entity_run import Rcon
from mob_sweep import damage_kinds, snbt, types

SURE = "drop_chances:{mainhand:2.0f,offhand:2.0f,head:2.0f,chest:2.0f,legs:2.0f,feet:2.0f,body:2.0f,saddle:2.0f}"


def worn(kind, held):
    parts = {"mainhand": held, "offhand": "shield", "head": kind + "_helmet", "chest": kind + "_chestplate", "legs": kind + "_leggings", "feet": kind + "_boots"}
    return "equipment:{" + ",".join(f'{s}:{{id:"minecraft:{i}",count:1}}' for s, i in parts.items()) + "}," + SURE


TAME = "Tame:1b,Owner:[I;1,2,3,4],Trusted:[[I;1,2,3,4]]"
SCENES = {
    "plain": "", "taker": "CanPickUpLoot:1b", "baby": "CanPickUpLoot:1b,Age:-24000,IsBaby:1b",
    "worn": "CanPickUpLoot:1b," + worn("iron", "iron_sword"), "gold": "CanPickUpLoot:1b," + worn("golden", "golden_sword"),
    "same": 'CanPickUpLoot:1b,equipment:{mainhand:{id:"minecraft:%s",count:1}},' + SURE,
    "dispenser": "", "dispenser_tame": TAME, "dispenser_taker": "CanPickUpLoot:1b", "dispenser_worn": worn("iron", "iron_sword"),
}
METALS = ("iron", "golden", "diamond", "netherite", "copper", "leather", "chainmail", "turtle", "wooden", "stone")
OTHERS = """trident mace bow crossbow shield elytra carved_pumpkin skeleton_skull creeper_head piglin_head shears fishing_rod
saddle white_carpet blue_harness wolf_armor lead chest white_banner glow_ink_sac nautilus_shell totem_of_undying
egg blue_egg brown_egg bread potato carrot beetroot wheat wheat_seeds beetroot_seeds torchflower_seeds pitcher_pod pumpkin_seeds
bone_meal bamboo cake sweet_berries glow_berries apple golden_apple golden_carrot cooked_beef porkchop rotten_flesh spider_eye chorus_fruit
cod salmon pufferfish dandelion sugar gold_ingot gold_nugget raw_gold gold_block gold_ore bell clock leather
stone sand ice magma_block slime_block tnt sponge white_wool oak_planks copper_block sulfur sulfur_block dirt stick arrow potion
splash_potion milk_bucket snowball ender_pearl book paper feather""".split()
# Dispensers throw these out in front of anybody.
FOR_HANDS = OTHERS[OTHERS.index("egg"):]
GEAR = ("helmet", "chestplate", "leggings", "boots", "sword", "axe", "pickaxe", "shovel", "hoe", "spear", "horse_armor", "nautilus_armor")
SKIP = ("player", "ender_dragon", "mannequin")
SIDE, APART = 20, 6
PATHS = ("equipment", "Inventory", "drop_chances", "Health")


class Console(Rcon):
    def long(self, text):
        """An answer in several pieces: a second question marks its end."""
        said = piece = self.cmd(text)
        if len(piece.encode()) < 4000:
            return said
        self.id += 1
        body = b"list\0\0"
        self.s.sendall((len(body) + 8).to_bytes(4, "little") + self.id.to_bytes(4, "little") + (2).to_bytes(4, "little") + body)
        parts = [said.encode()]
        while True:
            data = self._read(int.from_bytes(self._read(4), "little"))
            if int.from_bytes(data[:4], "little") == self.id:
                return b"".join(parts).decode(errors="replace")
            parts.append(data[8:-2])


EFFECTS = """speed slowness haste mining_fatigue strength instant_health instant_damage jump_boost nausea regeneration resistance
fire_resistance water_breathing invisibility blindness night_vision hunger weakness poison wither health_boost absorption saturation
glowing levitation luck unluck slow_falling conduit_power dolphins_grace bad_omen hero_of_the_village darkness trial_omen raid_omen
wind_charged weaving oozing infested breath_of_the_nautilus""".split()


def dressed(material, enchantments="", others="", slots=("head", "chest", "legs", "feet")):
    names = {"head": "helmet", "chest": "chestplate", "legs": "leggings", "feet": "boots", "body": "horse_armor"}
    tag = f",components:{{enchantments:{{{enchantments}}}}}" if enchantments else ""
    parts = [f'{s}:{{id:"minecraft:{material}_{names[s]}",count:1{tag}}}' for s in slots] + ([others] if others else [])
    return "equipment:{" + ",".join(parts) + "}"


# Who takes the blow, and in what.
ARMOUR = {
    "none": ("zombie", ""), "iron": ("zombie", dressed("iron")), "netherite": ("zombie", dressed("netherite")), "protection": ("zombie", dressed("iron", "protection:4")),
    "fire": ("zombie", dressed("iron", "fire_protection:4")), "blast": ("zombie", dressed("iron", "blast_protection:4")),
    "projectile": ("zombie", dressed("iron", "projectile_protection:4")), "falling": ("zombie", dressed("iron", "feather_falling:4", slots=("feet",))),
    "thorns": ("zombie", dressed("iron", "thorns:3")), "breaking": ("zombie", dressed("iron", "unbreaking:3")),
    "shield": ("zombie", 'equipment:{offhand:{id:"minecraft:shield",count:1}}'), "skull": ("zombie", 'equipment:{head:{id:"minecraft:creeper_head",count:1}}'),
    "horse": ("horse", dressed("diamond", slots=("body",)) + ",Tame:1b"), "horse_protected": ("horse", dressed("diamond", "protection:4", slots=("body",)) + ",Tame:1b"),
    "wolf": ("wolf", 'equipment:{body:{id:"minecraft:wolf_armor",count:1}},Owner:[I;1,2,3,4]'),
    "resistant": ("zombie", 'active_effects:[{id:"resistance",amplifier:1b,duration:999}]'), "fireproof": ("zombie", 'active_effects:[{id:"fire_resistance",duration:999}]'),
    "absorbing": ("zombie", 'active_effects:[{id:"absorption",amplifier:1b,duration:999}],AbsorptionAmount:8f'), "witch": ("witch", ""),
}
EFFECT_SCENES = {"effects": 0, "effects_strong": 3, "effects_death": 0}
SCENES |= {s: "" for s in EFFECT_SCENES} | {f"armour:{a}": "" for a in ARMOUR}


def things(scene, which):
    """What each mob of a scene meets."""
    if which:
        return which.split(",")
    if scene in EFFECT_SCENES:
        return EFFECTS
    if scene.startswith("armour"):
        return damage_kinds()
    gear = [f"{m}_{g}" for g in GEAR for m in METALS]
    return gear + [i for i in OTHERS if not (scene.startswith("dispenser") and i in FOR_HANDS)]


STACKS = {}


def stacks(r, item):
    if item not in STACKS:
        r.cmd("setblock -5 -60 -5 dispenser")
        STACKS[item] = "Replaced" in r.cmd(f"item replace block -5 -60 -5 container.0 with {item} 3")
    return STACKS[item]


def place(n):
    return (n % SIDE * APART + 0.5, n // SIDE * APART + 0.5)


def short(text):
    """The data without what does not matter: quotes, spaces, the order of keys and of named things."""

    def tidy(v):
        if isinstance(v, dict):
            return "{" + ",".join(f"{k}:{tidy(w)}" for k, w in sorted(v.items())) + "}"
        return "[" + ",".join(sorted(map(tidy, v))) + "]" if isinstance(v, list) else v

    return tidy(snbt(text)).replace("minecraft:", "")


def batch(r, scene, pairs):
    """What became of each pair: the mob's gear and bag, and the items around it."""
    give, extra = scene.startswith("dispenser"), SCENES[scene]
    if scene.startswith("armour"):
        extra = ARMOUR[scene.split(":")[1]][1]
    alone = scene in EFFECT_SCENES or scene.startswith("armour")
    if give:
        r.cmd(f"fill -3 -60 -3 {SIDE * APART} -60 {SIDE * APART} air")
    for n, (mob, item) in enumerate(pairs):
        x, z = place(n)
        nbt = extra % item if "%s" in extra else extra
        r.cmd(f'summon {mob} {x} -60 {z} {{NoAI:1b,Silent:1b,PersistenceRequired:1b,Tags:["g","g{n}"],CustomName:"g{n}g"{"," if nbt else ""}{nbt}}}')
        if give:
            r.cmd(f"setblock {int(x - 0.5) - 1} -60 {int(z - 0.5)} dispenser[facing=east]")
            slot = f"item replace block {int(x - 0.5) - 1} -60 {int(z - 0.5)} container.4 with {item}"
            r.cmd(slot + " 3" if stacks(r, item) else slot)
        elif scene in EFFECT_SCENES:
            r.cmd(f"effect give @e[tag=g{n},limit=1] {item} 30 {EFFECT_SCENES[scene]}")
        elif alone:
            r.cmd(f"damage @e[tag=g{n},limit=1] 10 {item}")
        else:
            r.cmd(f'summon item {x} -60 {z} {{Item:{{id:"minecraft:{item}",count:3}},PickupDelay:0}}')
    if give:
        side = SIDE * APART - 1
        r.cmd(f"fill -1 -61 0 {side} -61 {side} redstone_block")
        wait_ticks(r, 8)
        r.cmd(f"fill -1 -61 0 {side} -61 {side} grass_block")
    else:
        wait_ticks(r, 60 if scene in EFFECT_SCENES else 1 if alone else 4)
    if scene == "effects_death":
        r.cmd("kill @e[tag=g]")
        wait_ticks(r, 25)
    rows = [{} for _ in pairs]
    for path in PATHS + (("active_effects", "AbsorptionAmount", "attributes", "Fire", "Air", "fall_distance", "TicksFrozen") if alone else ()):
        for n, data in re.findall(r"g(\d+)g has the following entity data: (.*?)(?=g\d+g has the following|$)", r.long(f"execute as @e[tag=g] run data get entity @s {path}"), re.S):
            rows[int(n)][path] = short(data)

    def near(data):
        x, _, z = (float(v) for v in re.search(r"\[(-?[\d.E-]+)d, (-?[\d.E-]+)d, (-?[\d.E-]+)d\]", data).groups())
        return round((x - 0.5) / APART) + SIDE * round((z - 0.5) / APART)

    if scene == "effects_death":
        # Who came out of them: slimes, silverfish...
        for who, data in re.findall(r"(?:^|(?<=\]))([A-Z][\w ]*?) has the following entity data: (\[.*?\])", r.long("execute as @e[tag=!g,type=!item] run data get entity @s Pos")):
            if 0 <= (n := near(data)) < len(rows):
                rows[n].setdefault("others", []).append(who)
    for data in r.long("execute as @e[type=item] run data get entity @s").split("has the following entity data: ")[1:]:
        n = near(data[data.index("Pos: "):])
        found = re.search(r'Item: \{.*?id: "minecraft:(\w+)".*?\}', data)
        count = re.search(r"count: (\d+)", found[0])
        if 0 <= n < len(rows):
            rows[n].setdefault("items", []).append(f"{found[1]} x{count[1] if count else 1}")
    if give:
        for n in range(len(pairs)):
            x, z = place(n)
            left = r.cmd(f"data get block {int(x - 0.5) - 1} -60 {int(z - 0.5)} Items[0].count")
            rows[n]["left"] = left.split(": ")[-1] if "data: " in left else "0"
    # Cubes fall apart into smaller ones.
    while "Killed" in r.cmd("kill @e[type=!player]"):
        wait_ticks(r, 22)
    for row in rows:
        for k in {"items", "others"} & set(row):
            row[k] = sorted(row[k])
    return rows


def run(out, port, password, scenes, mobs, which):
    r = Console(port, password)
    side = SIDE * APART + 8
    for c in SETUP + ["gamerule mob_griefing true", "gamerule max_block_modifications 100000", "tick freeze", "time set midnight", "kill @e[type=!player]", "forceload remove all", f"forceload add -8 -8 {side} {side}",
                      *(f"fill -8 {y} -8 {side} {y} {side} air" for y in range(-45, -61, -1)), f"fill -8 -61 -8 {side} -61 {side} grass_block"]:
        said = r.cmd(c)
        if "No blocks" not in said and "fill" in c:
            print(c, "->", said[:120])
    time.sleep(3)
    r.cmd("kill @e[type=!player]")
    kinds = [t for t, living in types() if living and t not in SKIP and (not mobs or t in mobs)]
    known = {}
    found = json.load(open(out)) if os.path.exists(out) else {}
    for scene in scenes:
        started = time.time()
        rows = found.setdefault(scene, {})
        wanted = things(scene, which)
        if ":" not in scene and scene not in EFFECT_SCENES:
            for i in wanted:
                if i not in known:
                    known[i] = "Unknown" not in r.cmd(f"give nobody_here {i}")
            wanted = [i for i in wanted if known[i]]
        who = [ARMOUR[scene[7:]][0]] if scene.startswith("armour") else kinds
        pairs = [(t, i) for t in who for i in wanted]
        for at in range(0, len(pairs), SIDE * SIDE):
            some = pairs[at:at + SIDE * SIDE]
            for (t, i), row in zip(some, batch(r, scene, some)):
                rows.setdefault(t, {})[i] = row
        json.dump(found, open(out, "w"))
        print(f"{scene}: {len(pairs)} pairs, {time.time() - started:.0f} s", flush=True)
    r.cmd("tick unfreeze")


def compare(a, b):
    van, flint = json.load(open(a)), json.load(open(b))
    for scene in van:
        groups = {}
        total = 0
        for t, rows in van[scene].items():
            for i, x in rows.items():
                y = flint.get(scene, {}).get(t, {}).get(i)
                if y is None:
                    continue
                total += 1
                for k in sorted(set(x) | set(y)):
                    if x.get(k) != y.get(k):
                        groups.setdefault((k, str(x.get(k)).replace(i, "IT")[:200], str(y.get(k)).replace(i, "IT")[:200]), []).append(f"{t}/{i}")
        print(f"== {scene}: {total} pairs, {len({w for v in groups.values() for w in v})} differ")
        for (k, u, v), where in sorted(groups.items(), key=lambda g: -len(g[1]))[:60]:
            print(f"  {len(where)}x {k}: vanilla {u} | flint {v}   ({', '.join(where[:4])})")


if __name__ == "__main__":
    if sys.argv[1] == "compare":
        compare(sys.argv[2], sys.argv[3])
    else:
        opts = dict(o.split("=", 1) for o in sys.argv[5:])
        run(sys.argv[2], int(sys.argv[3]), sys.argv[4], opts["scene"].split(",") if "scene" in opts else list(SCENES), opts["mobs"].split(",") if "mobs" in opts else None, opts.get("things"))
