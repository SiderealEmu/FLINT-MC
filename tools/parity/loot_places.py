#!/usr/bin/env python3
"""What a data pack's loot table may ask of the place it is rolled in, on vanilla and on Flint.

    loot_places.py pack <vanilla world> <flint world>
    loot_places.py <vanilla port> <vanilla rcon> <vanilla world> <flint port> <flint rcon> <flint world> [scene...]

`pack` puts a data pack into both worlds, in which every loot table the scenes roll is the same one:
it gives a paper that carries the names of all the conditions that held (who took part, with what
tool, which block, where, what damage...), feathers for the luck, gold nuggets for Looting, and what
is in some slots. Then every scene does the same on both servers (blocks broken in every way, mobs
killed, sheared and bred, chests, fishing, trades...) and compares what came out.

Both servers: flat, offline mode, rcon password `parity`.
"""
import json
import os
import re
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from player_conditions import NAME, Pair  # noqa: E402
from javabot import vi  # noqa: E402

WHO = ["this", "attacker", "direct_attacker", "attacking_player", "interacting_entity", "target_entity"]
TYPES = ["player", "pig", "zombie", "creeper", "tnt", "tnt_minecart", "end_crystal", "fireball", "arrow", "trident", "villager", "fishing_bobber", "enderman", "sheep", "mooshroom", "bogged", "snow_golem", "chicken", "armadillo", "turtle", "piglin", "skeleton", "wither_skull", "chest_minecart", "item", "cat"]
ITEMS = ["shears", "diamond_pickaxe", "brush", "fishing_rod", "bow", "diamond_axe", "trial_key", "stick"]
BLOCKS = ["air", "stone", "tall_grass", "short_grass", "chest", "oak_door", "white_bed", "sunflower", "shulker_box", "beehive", "snow", "decorated_pot", "pumpkin", "sweet_berry_bush", "cave_vines", "suspicious_sand", "torch", "oak_leaves", "chorus_flower", "wheat", "moving_piston", "oak_log", "iron_door", "grass_block", "water", "carved_pumpkin", "oak_planks", "vault"]
DAMAGE = ["is_explosion", "is_fire", "is_projectile", "is_fall", "is_player_attack", "bypasses_armor", "is_drowning"]
STEPS = {"x": [-2, -0.5, 0, 0.5, 0.51, 1, 2, 2.5, 2.51, 3], "y": [-61, -60, -59.95, -59.5, -59.49, -59, -58.5, -58], "z": [-3, -1, 0, 0.5, 0.51, 1, 2.5, 3]}


def conditions():
    entity = lambda who, p: {"type": "entity_properties", "entity": who, "predicate": p}  # noqa: E731
    for w in WHO:
        yield f"{w} there", entity(w, {})
        for t in TYPES:
            yield f"{w} {t}", entity(w, {"entity_type": t})
        for f in ("is_on_fire", "is_baby", "is_sneaking", "is_on_ground"):
            yield f"{w} {f}", entity(w, {"flags": {f: True}})
        yield f"{w} near", entity(w, {"distance": {"absolute": {"max": 1.5}}})
        yield f"{w} tagged", entity(w, {"entity_tags": {"any_of": ["it"]}})
        yield f"{w} with stick", entity(w, {"equipment": {"mainhand": {"items": "stick"}}})
        yield f"{w} scores", {"type": "entity_scores", "entity": w, "scores": {"points": {"min": 3}}}
        yield f"{w} hurt", entity(w, {"effects": {"slowness": {}}})
    yield "tool", {"type": "match_tool"}
    yield "tool any", {"type": "match_tool", "predicate": {}}
    for i in ITEMS:
        yield f"tool {i}", {"type": "match_tool", "predicate": {"items": i}}
    yield "tool sharp", {"type": "match_tool", "predicate": {"predicates": {"enchantments": [{"levels": {"min": 1}}]}}}
    for b in BLOCKS:
        yield f"block {b}", {"type": "match_block", "blocks": b}
        yield f"at {b}", {"type": "location_check", "predicate": {"block": {"blocks": b}}}
        yield f"above {b}", {"type": "location_check", "offsetY": 1, "predicate": {"block": {"blocks": b}}}
        yield f"below {b}", {"type": "location_check", "offsetY": -1, "predicate": {"block": {"blocks": b}}}
    yield "block lower", {"type": "match_block", "state": {"half": "lower"}}
    yield "block upper", {"type": "match_block", "state": {"half": "upper"}}
    yield "block foot", {"type": "match_block", "state": {"part": "foot"}}
    yield "block named", {"type": "match_block", "nbt": "{CustomName:'Box'}"}
    yield "block holds", {"type": "match_block", "nbt": "{Items:[{id:'minecraft:egg'}]}"}
    for axis, at in STEPS.items():
        for v in at:
            yield f"{axis} {v}", {"type": "location_check", "predicate": {"position": {axis: {"min": v}}}}
    yield "damage", {"type": "damage_source_properties"}
    for t in DAMAGE:
        yield f"damage {t}", {"type": "damage_source_properties", "predicate": {"tags": [{"id": "#" + t, "expected": True}]}}
    yield "damage by zombie", {"type": "damage_source_properties", "predicate": {"source_entity": {"entity_type": "zombie"}}}
    yield "damage by arrow", {"type": "damage_source_properties", "predicate": {"direct_entity": {"entity_type": "arrow"}}}
    yield "damage straight", {"type": "damage_source_properties", "predicate": {"is_direct": True}}
    yield "by player", {"type": "killed_by_player"}
    yield "looting", {"type": "random_chance_with_enchanted_bonus", "enchantment": "looting", "unenchanted_chance": 0, "enchanted_chance": 1}
    yield "day", {"type": "time_check", "clock": "overworld", "value": {"max": 12000}}
    yield "rain", {"type": "weather_check", "raining": True}


def table():
    notes = [{"type": "set_custom_data", "tag": "{%s:1b}" % json.dumps(name), "condition": c} for name, c in conditions()]
    for source, what in (("this", "Tags"), ("attacker", "Tags"), ("block_entity", "Items"), ("block_entity", "CustomName"), ("target_entity", "Tags"), ("interacting_entity", "Tags")):
        notes.append({"type": "copy_custom_data", "source": source, "ops": [{"source": what, "target": f"{source}_{what}", "op": "replace"}]})
    slots = [{"type": "slot_range", "source": s, "slots": r} for s, r in (("this", "weapon.offhand"), ("attacker", "weapon.offhand"), ("block_entity", "container.*"), ("interacting_entity", "weapon.offhand"), ("target_entity", "weapon.offhand"))]
    pool = lambda entry, **more: {"rolls": 1, "entries": [entry], **more}  # noqa: E731
    return {"type": "generic", "pools": [
        pool({"type": "item", "name": "paper", "modifier": notes}),
        pool({"type": "item", "name": "feather"}, rolls=0, bonus_rolls=1),
        pool({"type": "item", "name": "gold_nugget", "modifier": {"type": "enchanted_count_increase", "enchantment": "looting", "count": 1}}),
        pool({"type": "item", "name": "iron_nugget", "modifier": [{"type": "set_count", "count": 64}, {"type": "explosion_decay"}]}),
        pool({"type": "dynamic", "name": "contents"}),
        pool({"type": "dynamic", "name": "sherds"}),
    ] + [pool({"type": "slots", "slot_source": s}) for s in slots]}


TABLES = """entities/pig entities/enderman entities/zombie entities/creeper charged_creeper/root shearing/sheep shearing/bogged shearing/mooshroom shearing/snow_golem
harvest/beehive harvest/sweet_berry_bush harvest/cave_vine carve/pumpkin brush/armadillo gameplay/fishing gameplay/piglin_bartering gameplay/chicken_lay gameplay/armadillo_shed
gameplay/turtle_grow chests/simple_dungeon archaeology/desert_well equipment/trial_chamber_melee""".split() + ["blocks/" + b for b in "stone tall_grass chest oak_door white_bed sunflower shulker_box beehive snow decorated_pot torch oak_leaves chorus_flower wheat iron_door oak_planks".split()]


def pack(worlds):
    for world in worlds:
        root = os.path.join(world, "datapacks", "loot_places")

        def put(path, value):
            path = os.path.join(root, path)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            json.dump(value, open(path, "w"))

        put("pack.mcmeta", {"pack": {"description": "loot places", "min_format": 1, "max_format": 999}})
        for t in TABLES + ["reward"]:
            put(f"data/minecraft/loot_table/{t}.json", table())
        put("data/places/advancement/given.json", {"criteria": {"a": {"trigger": "impossible"}}, "rewards": {"loot": ["minecraft:reward"]}})


def braces(text):
    """The outermost {...} of a text."""
    out, depth, start, quoted = [], 0, 0, False
    for i, c in enumerate(text):
        if c == '"' and text[i - 1] != "\\":
            quoted = not quoted
        elif quoted:
            continue
        elif c == "{":
            if depth == 0:
                start = i
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0:
                out.append(text[start:i + 1])
    return out


def tidy(items):
    """What some items say that matters here: every paper, and how many there are of the rest."""
    papers, counts = [], {}
    for nbt in items:
        # (What the item holds is told first.)
        item = re.findall(r'id: "(?:minecraft:)?(\w+)"', nbt)[-1]
        if item == "paper":
            held = re.findall(r'"([^"]+)": 1b', nbt)
            copied = re.findall(r'(\w+_(?:Tags|Items|CustomName): (?:\[.*?\]|"[^"]*"))', nbt)
            papers.append("paper " + "; ".join(sorted(held) + sorted(copied)))
        else:
            counts[item] = counts.get(item, 0) + int(re.findall(r"count: (\d+)", nbt)[-1])
    # (How many of 64 are left of an explosion is up to chance.)
    return sorted(papers) + [f"{name} {n if name != 'iron_nugget' else 'all' if n == 64 * len(papers) else 'some'}" for name, n in sorted(counts.items())]


class Places(Pair):
    def __init__(self, a):
        super().__init__(a)
        self.scene = ""
        self.scenes = self.bad = 0

    def clear(self):
        self.do("kill @e[type=!player]", "kill @e[type=!player]", "fill -8 -60 -8 8 -45 8 air", "fill -8 -61 -8 8 -61 8 grass_block", f"clear {NAME}", f"effect clear {NAME}", f"gamemode survival {NAME}", f"attribute {NAME} luck base reset", f"attribute {NAME} block_break_speed base set 1024")
        self.stand(0.5, -60.0, -3.5)
        self.wait(2)

    def dropped(self, s):
        return braces(s.r.cmd("execute as @e[type=item] run data get entity @s Item"))

    def compare(self, name, look=None, wait=60, least=1):
        """Wait for the items of both and compare them."""
        look = look or self.dropped
        for _ in range(wait):
            if all(len(look(s)) >= least for s in self.s):
                break
            self.wait(1)
        self.wait(2)
        got = [tidy(look(s)) for s in self.s]
        self.scenes += 1
        papers = sum(g.startswith("paper") for g in got[0])
        if got[0] == got[1]:
            if os.environ.get("ALL"):
                print(*(f"    both: {item}" for item in got[0]), sep="\n")
            print(f"{name}: the same, {len(got[0])} items, {papers} papers" + ("" if papers else "  <- NOTHING ROLLED"))
            return
        self.bad += 1
        print(f"{name}: DIFFERENT")
        if os.environ.get("ALL"):
            for who, g in zip(("vanilla", "flint"), got):
                print(*(f"    {who}: {item}" for item in g), sep="\n")
            return
        for g, who, other in ((got[0], "vanilla", got[1]), (got[1], "flint", got[0])):
            rest = list(other)
            for item in g:
                if item in rest:
                    rest.remove(item)
                    continue
                near = min(other, key=lambda o: len(set(o.split("; ")) ^ set(item.split("; "))), default="")
                print(f"    {who} only: " + "; ".join([x for x in item.removeprefix("paper ").split("; ") if x not in near.removeprefix("paper ").split("; ")] or [item])[:900])

    def box(self, *places):
        """The items kept in some places."""
        def look(s):
            items = []
            for at in places:
                said = s.r.cmd("data get " + at).split(": ", 1)
                if len(said) == 2:
                    # (A list of items, one item, or the slots of an entity.)
                    items += braces(said[1] if re.match(r"\[|\{(count|id|components):", said[1]) else said[1][1:])
            return items
        return look

    def hold(self, item, hand="weapon.mainhand"):
        self.do(f"item replace entity {NAME} {hand} with {item}")
        self.wait(2)

    def dig(self, x, y, z):
        self.both(lambda b: b.send(41, vi(0) + pos(x, y, z) + bytes([1]) + vi(next_seq(b))))

    def use_on(self, x, y, z, face=1):
        self.both(lambda b: b.use_on(x, y, z, face))

    def entity(self, b, kind):
        """The newest entity of a kind that a client was told of."""
        return [e[1] for e in b.events if e[0] == "add_entity" and e[2] == kind][-1]

    def use(self, uuid):
        """Click on an entity (told by its number, asked by its UUID's last digit)."""
        for s in self.s:
            s.b.send(26, vi(s.ids[uuid]) + vi(0) + b"\0\0")


def next_seq(b):
    b.dig_seq += 1
    return b.dig_seq


def pos(x, y, z):
    from javabot import pos_long
    return pos_long(x, y, z)


SCENES = {}


def only(name):
    """Whether to play this one ($ONLY names a part of what it is called)."""
    return os.environ.get("ONLY", "") in name


def scene(f):
    SCENES[f.__name__] = f
    return f


@scene
def mined(p):
    """Blocks a player breaks."""
    for name, setup, at, tool in (
        ("stone", ["setblock 2 -60 0 stone"], (2, -60, 0), "diamond_pickaxe[enchantments={silk_touch:1}]"),
        ("stone without a tool", ["setblock 2 -60 0 stone"], (2, -60, 0), "stick"),
        ("chest", ["setblock 2 -60 0 chest{CustomName:'Box',Items:[{Slot:3b,id:egg,count:2}]}"], (2, -60, 0), "stick"),
        ("shulker box", ["setblock 2 -60 0 shulker_box{CustomName:'Box',Items:[{Slot:3b,id:egg,count:2}]}"], (2, -60, 0), "stick"),
        ("beehive", ["setblock 2 -60 0 beehive[honey_level=5]"], (2, -60, 0), "diamond_axe"),
        ("snow", ["setblock 2 -60 0 snow[layers=3]"], (2, -60, 0), "stick"),
        ("chorus flower", ["setblock 2 -61 0 end_stone", "setblock 2 -60 0 chorus_flower"], (2, -60, 0), "stick"),
        ("decorated pot", ["setblock 2 -60 0 decorated_pot{sherds:{back:'arms_up_pottery_sherd',left:'brick',right:'brick',front:'heart_pottery_sherd'}}"], (2, -60, 0), "diamond_pickaxe"),
        ("lower tall grass", ["setblock 2 -60 0 tall_grass", "setblock 2 -59 0 tall_grass[half=upper]"], (2, -60, 0), "shears"),
        ("upper tall grass", ["setblock 2 -60 0 tall_grass", "setblock 2 -59 0 tall_grass[half=upper]"], (2, -59, 0), "shears"),
        ("lower sunflower", ["setblock 2 -60 0 sunflower", "setblock 2 -59 0 sunflower[half=upper]"], (2, -60, 0), "stick"),
        ("upper sunflower", ["setblock 2 -60 0 sunflower", "setblock 2 -59 0 sunflower[half=upper]"], (2, -59, 0), "stick"),
        ("lower door", ["setblock 2 -60 0 oak_door", "setblock 2 -59 0 oak_door[half=upper]"], (2, -60, 0), "stick"),
        ("upper door", ["setblock 2 -60 0 oak_door", "setblock 2 -59 0 oak_door[half=upper]"], (2, -59, 0), "stick"),
        ("lower iron door by pickaxe", ["setblock 2 -60 0 iron_door", "setblock 2 -59 0 iron_door[half=upper]"], (2, -60, 0), "diamond_pickaxe"),
        ("foot of a bed", ["setblock 2 -60 0 white_bed[part=foot]", "setblock 2 -60 -1 white_bed[part=head]"], (2, -60, 0), "stick"),
        ("head of a bed", ["setblock 2 -60 0 white_bed[part=foot]", "setblock 2 -60 -1 white_bed[part=head]"], (2, -60, -1), "stick"),
        ("under a torch", ["setblock 2 -60 0 oak_planks", "setblock 2 -59 0 torch"], (2, -60, 0), "stick"),
        ("wheat", ["setblock 2 -61 0 farmland", "setblock 2 -60 0 wheat[age=7]"], (2, -60, 0), "stick"),
    ):
        if not only(name):
            continue
        p.clear()
        p.do(*setup, f"attribute {NAME} luck base set 3", f"scoreboard players set {NAME} points 5")
        p.hold("stick", "weapon.offhand")
        p.hold(tool)
        p.dig(*at)
        p.compare(f"mined {name}", wait=20)


@scene
def broken(p):
    """Blocks that break by themselves or by commands and pistons."""
    for name, setup, act in (
        ("setblock destroy", ["setblock 2 -60 0 chest{CustomName:'Box'}"], ["setblock 2 -60 0 air destroy"]),
        ("water", ["setblock 2 -60 0 torch"], ["setblock 3 -60 0 water"]),
        ("tall grass losing its ground", ["setblock 2 -60 0 tall_grass", "setblock 2 -59 0 tall_grass[half=upper]"], ["setblock 2 -61 0 stone"]),
        ("piston", ["setblock 3 -60 0 decorated_pot", "setblock 2 -60 0 piston[facing=east]"], ["setblock 2 -60 1 redstone_block"]),
        ("shulker box by piston", ["setblock 3 -60 0 shulker_box{Items:[{Slot:3b,id:egg,count:2}]}", "setblock 2 -60 0 piston[facing=east]"], ["setblock 2 -60 1 redstone_block"]),
        ("arrow on a chorus flower", ["setblock 2 -61 0 end_stone", "setblock 2 -60 0 chorus_flower"], ["summon arrow 2.5 -58 0.5 {Motion:[0d,-1.5d,0d],Tags:[it],pickup:0b}"]),
        ("arrow on a pot", ["setblock 2 -60 0 decorated_pot"], ["summon arrow 2.5 -58 0.5 {Motion:[0d,-1.5d,0d],Tags:[it],Fire:200s,pickup:0b}"]),
    ):
        if not only(name):
            continue
        p.clear()
        p.do(*setup)
        p.wait(2)
        p.do(*act)
        p.compare(f"broken by {name}")


@scene
def blown_up(p):
    """Explosions, by what explodes. (They go through the blocks in a random order, so none may
    touch another.)"""
    blocks = ["fill -8 -61 -8 8 -61 8 bedrock", "setblock 2 -60 0 stone", "setblock 0 -60 0 snow[layers=2]", "setblock 1 -60 2 beehive", "setblock 1 -60 -1 chest{CustomName:'Box'}", "setblock 3 -60 1 shulker_box{Items:[{Slot:3b,id:egg,count:2}]}"]
    for name, act in (
        ("TNT", "summon tnt 1.5 -60 0.5 {fuse:2,Tags:[it]}"),
        ("creeper", "summon creeper 1.5 -60 0.5 {ignited:1b,Fuse:4s,Tags:[it]}"),
        ("fireball", "summon fireball 1.5 -58 0.5 {Motion:[0d,-1d,0d],ExplosionPower:6,Tags:[it]}"),
        ("wither skull", "summon wither_skull 1.5 -58 0.5 {Motion:[0d,-1d,0d],Tags:[it]}"),
        ("TNT minecart", "summon tnt_minecart 1.5 -60 0.5 {fuse:2,Tags:[it]}"),
    ):
        if not only(name):
            continue
        for decay in ("true", "false"):
            p.clear()
            p.do(f"gamerule tnt_explosion_drop_decay {decay}", f"gamerule mob_explosion_drop_decay {decay}", f"gamemode creative {NAME}")
            p.stand(0.5, -50.0, -7.5)
            few = {"fireball": "setblock 1 -60 0 chest{CustomName:'Box'}", "wither skull": "setblock 0 -60 0 snow"}
            # (What a blast in the air breaks is up to chance: until it was the same on both.)
            for _ in range(20):
                p.do(*([blocks[0], few[name]] if name in few else blocks))
                p.wait(2)
                p.do(act)
                p.wait(8)
                if all(any("paper" in i for i in p.dropped(s)) for s in p.s):
                    break
                p.do("kill @e[type=item]", "kill @e[type=item]")
            # (Items may burn in a fireball's fire.)
            only_paper = (lambda s: [i for i in p.dropped(s) if "paper" in i]) if name == "fireball" else None
            p.compare(f"blown up by {name}, drops {'decay' if decay == 'true' else 'kept'}", only_paper, wait=30)
    p.do("gamerule tnt_explosion_drop_decay false", "gamerule mob_explosion_drop_decay true")


@scene
def killed(p):
    """Mobs that die."""
    pig = "summon pig 2.5 -60 0.5 {NoAI:1b,Tags:[it],equipment:{offhand:{id:stick,count:1}}}"
    zombie = "summon zombie 4.5 -60 0.5 {NoAI:1b,Tags:[other],equipment:{mainhand:{id:diamond_axe,count:1,components:{enchantments:{looting:2}}},offhand:{id:brush,count:1}}}"
    for name, setup, act in (
        ("nobody", [pig], "damage @e[tag=it,limit=1] 1000 generic"),
        ("kill", [pig], "kill @e[tag=it]"),
        ("fire", [pig, "data modify entity @e[tag=it,limit=1] Fire set value 100s"], "damage @e[tag=it,limit=1] 1000 in_fire"),
        ("zombie", [pig, zombie], "damage @e[tag=it,limit=1] 1000 mob_attack by @e[tag=other,limit=1]"),
        ("player", [pig, f"attribute {NAME} luck base set 2", f"scoreboard players set {NAME} points 5"], f"damage @e[tag=it,limit=1] 1000 player_attack by {NAME}"),
        ("arrow of a player", [pig, "summon arrow 5 -50 5 {NoGravity:1b,Tags:[shot]}", f"attribute {NAME} luck base set 2"], f"damage @e[tag=it,limit=1] 1000 arrow by @e[tag=shot,limit=1] from {NAME}"),
        ("fall after a player", [pig, f"attribute {NAME} luck base set 2", f"damage @e[tag=it,limit=1] 1 player_attack by {NAME}"], "damage @e[tag=it,limit=1] 1000 fall"),
        ("enderman with a block", ["summon enderman 2.5 -60 0.5 {NoAI:1b,Tags:[it],carriedBlockState:'minecraft:oak_planks'}"], "damage @e[tag=it,limit=1] 1000 generic"),
        ("its own table with a seed", ["summon cow 2.5 -60 0.5 {NoAI:1b,Tags:[it],DeathLootTable:'reward',DeathLootTableSeed:5L}"], "damage @e[tag=it,limit=1] 1000 generic"),
        ("charged creeper", [pig, "summon creeper 2.5 -60 1.5 {NoAI:1b,Tags:[other],powered:1b}"], "damage @e[tag=it,limit=1] 1000 mob_attack by @e[tag=other,limit=1]"),
    ):
        if not only(name):
            continue
        p.clear()
        p.hold("diamond_axe[enchantments={looting:3}]")
        p.hold("stick", "weapon.offhand")
        p.do(*setup)
        p.wait(12 if "damage" in setup[-1] else 3)
        p.do(act)
        p.compare(f"killed by {name}", wait=30)


@scene
def dispensers(p):
    """Shears and brushes out of dispensers."""
    p.do("gamerule mob_drops true")
    for name, item, setup in (
        ("sheep", "shears", ["summon sheep 2.5 -60 1.5 {NoAI:1b,Tags:[it],Color:3b}"]),
        ("bogged", "shears", ["summon bogged 2.5 -60 1.5 {NoAI:1b,Tags:[it]}"]),
        ("mooshroom", "shears", ["summon mooshroom 2.5 -60 1.5 {NoAI:1b,Tags:[it]}"]),
        ("snow golem", "shears", ["summon snow_golem 2.5 -60 1.5 {NoAI:1b,Tags:[it]}"]),
        ("armadillo", "brush", ["summon armadillo 2.5 -60 1.5 {NoAI:1b,Tags:[it]}"]),
        ("beehive", "shears", ["setblock 2 -60 1 beehive[honey_level=5]"]),
    ):
        if not only(name):
            continue
        p.clear()
        p.do("setblock 2 -60 0 dispenser[facing=south]", f"item replace block 2 -60 0 container.0 with {item}", *setup)
        p.wait(3)
        p.do("setblock 2 -59 0 redstone_block")
        p.compare(f"{item} from a dispenser on {name}", wait=30)


@scene
def clicked(p):
    """What players click on."""
    for name, item, setup, at in (
        ("pumpkin", "shears", ["setblock 2 -60 0 pumpkin"], (2, -60, 0)),
        ("beehive", "shears", ["setblock 2 -61 0 campfire", "setblock 2 -60 0 beehive[honey_level=5]"], (2, -60, 0)),
        ("sweet berries", "stick", ["setblock 2 -60 0 sweet_berry_bush[age=3]"], (2, -60, 0)),
        ("glow berries", "stick", ["setblock 2 -59 0 stone", "setblock 2 -60 0 cave_vines[berries=true]"], (2, -60, 0)),
    ):
        if not only(name):
            continue
        p.clear()
        p.do(*setup, f"scoreboard players set {NAME} points 5")
        p.hold("stick", "weapon.offhand")
        p.hold(item)
        p.use_on(*at, face=2)
        p.compare(f"clicked on {name}", wait=20)
    for name, item, kind in (("sheep", "shears", "sheep"), ("bogged", "shears", "bogged"), ("mooshroom", "shears", "mooshroom"), ("snow golem", "shears", "snow_golem"), ("armadillo", "brush", "armadillo")):
        p.clear()
        p.hold("stick", "weapon.offhand")
        p.hold(item)
        p.both(lambda b: b.events.clear())
        p.do(f"scoreboard players set {NAME} points 5", f"summon {kind} 1.5 -60 -1.5 {{NoAI:1b,Tags:[it]}}")
        p.wait(4)
        for s in p.s:
            who = [e for e in s.b.events if e[0] == "add_entity"][-1][1]
            s.b.send(26, vi(who) + vi(0) + b"\0\0")
        p.compare(f"clicked on {name}", wait=20)


@scene
def gifts(p):
    """What mobs give by themselves."""
    for name, act in (
        ("chicken", "summon chicken 2.5 -60 0.5 {Tags:[it],EggLayTime:3}"),
        ("armadillo", "summon armadillo 2.5 -60 0.5 {Tags:[it],scute_time:3}"),
        ("turtle", "summon turtle 2.5 -60 0.5 {Tags:[it],Age:-3}"),
        ("piglin", "summon piglin 2.5 -60 0.5 {Tags:[it],IsImmuneToZombification:1b,equipment:{offhand:{id:gold_ingot,count:1}},Brain:{memories:{'minecraft:admiring_item':{value:1b,ttl:5L}}}}"),
    ):
        if not only(name):
            continue
        p.clear()
        p.do(f"gamemode creative {NAME}", act)
        p.compare(f"gift of a {name}", wait=200)


@scene
def stores(p):
    """Containers that fill when they are opened or broken."""
    chest = "{CustomName:'Box',LootTable:'chests/simple_dungeon'}"
    for name, setup, act, look in (
        ("chest opened", [f"setblock 2 -60 0 chest{chest}"], (2, -60, 0), ("block 2 -60 0 Items",)),
        ("chest broken", [f"setblock 2 -60 0 chest{chest}"], "setblock 2 -60 0 air destroy", None),
        ("chest over a hopper", [f"setblock 2 -59 0 chest{chest}", "setblock 2 -60 0 hopper"], None, ("block 2 -59 0 Items", "block 2 -60 0 Items")),
        ("minecart broken", ["summon chest_minecart 2.5 -60 0.5 {LootTable:'chests/simple_dungeon',Tags:[it]}"], "damage @e[tag=it,limit=1] 1000 generic", None),
        ("suspicious sand", ["setblock 2 -60 0 suspicious_sand{LootTable:'archaeology/desert_well'}"], "brush", ("block 2 -60 0 item",)),
    ):
        if not only(name):
            continue
        p.clear()
        p.do(*setup, f"attribute {NAME} luck base set 2", f"scoreboard players set {NAME} points 5")
        p.hold("stick", "weapon.offhand")
        p.hold("brush" if act == "brush" else "shears")
        if act == "brush":
            p.stand(0.5, -60.0, 0.5, -90.0, 30.0)
            p.both(lambda b: (b.look(-90.0, 45.0), b.use_on(2, -60, 0, 4)))
        elif isinstance(act, tuple):
            p.use_on(*act)
        elif act:
            p.do(act)
        p.compare(f"stored: {name}", p.box(*look) if look else None, wait=30)
        p.both(lambda b: b.close())


@scene
def fished(p):
    p.clear()
    p.do("fill -3 -61 -1 3 -61 6 water", "fill -3 -62 -1 3 -62 6 water", "fill -3 -63 -1 3 -63 6 water", f"attribute {NAME} luck base set 2")
    p.hold("stick", "weapon.offhand")
    p.hold("fishing_rod[enchantments={lure:3,luck_of_the_sea:1}]")
    p.stand(0.3, -60.0, -3.5, 0.0, 20.0)
    p.both(lambda b: b.use_item(0.0, 20.0))
    # (Bites come at different times: each reels in when its own does.)
    p.wait(60)
    waiting = list(p.s)
    for _ in range(900):
        p.wait(1)
        for s in list(waiting):
            pulled = re.search(r"data: (-?[\d.E-]+)d", s.r.cmd("execute as @e[type=fishing_bobber] run data get entity @s Motion[1]"))
            if pulled and float(pulled[1]) < -0.15:
                s.b.use_item(0.0, 20.0)
                waiting.remove(s)
        if not waiting:
            break
    p.compare("fished", lambda s: braces(s.r.cmd("execute as @e[type=item] run data get entity @s Item")) + braces(s.r.cmd(f"data get entity {NAME} Inventory").split(": ", 1)[-1]), wait=30, least=3)


@scene
def equipped(p):
    """What a spawner's mobs wear."""
    p.clear()
    p.do(f"attribute {NAME} luck base set 2", "setblock 2 -60 2 spawner{Delay:2s,SpawnCount:1s,SpawnRange:1s,SpawnData:{entity:{id:zombie,NoAI:1b,Tags:[it],Pos:[2.5d,-60d,0.5d]},equipment:{loot_table:'equipment/trial_chamber_melee',slot_drop_chances:0f},custom_spawn_rules:{}}}")
    p.compare("a spawner's zombie", p.box("entity @e[tag=it,limit=1] equipment"), wait=60)


@scene
def vaults(p):
    p.clear()
    p.do(f"attribute {NAME} luck base set 2", f"scoreboard players set {NAME} points 5", "setblock 2 -60 -3 vault[vault_state=active]{config:{loot_table:'chests/simple_dungeon',key_item:{id:trial_key,count:1}}}")
    p.hold("stick", "weapon.offhand")
    p.hold("trial_key")
    p.wait(25)
    p.use_on(2, -60, -3, face=4)
    p.compare("a vault", p.box("block 2 -60 -3 server_data.items_to_eject"))


@scene
def rewarded(p):
    p.clear()
    p.do(f"advancement revoke {NAME} everything", f"advancement grant {NAME} only places:given")
    p.compare("an advancement's reward", p.box(f"entity {NAME} Inventory"), wait=20)


def main():
    if len(sys.argv) > 3 and sys.argv[1] == "pack":
        return pack(sys.argv[2:4])
    if len(sys.argv) < 7:
        sys.exit(__doc__)
    p = Places(sys.argv[1:7])
    for s in p.s:
        print(s.r.cmd("reload"), end="; ")
        print(s.r.cmd("datapack list enabled")[:200])
    p.do("gamerule spawn_mobs false", "gamerule random_tick_speed 0", "gamerule mob_griefing true", "gamerule advance_time false", "gamerule advance_weather false", "weather clear", "time set 14000", "difficulty normal", "gamerule block_drops true", "scoreboard objectives add points dummy")
    p.wait(10)
    for name in sys.argv[7:] or SCENES:
        t = time.time()
        SCENES[name](p)
        print(f"-- {name}: {time.time() - t:.0f} s", flush=True)
    print(f"{p.scenes} scenes, {p.bad} differ")


main()
