#!/usr/bin/env python3
"""The triggers of data packs' advancements, on vanilla and on Flint.

    triggers.py pack <vanilla world> <flint world>
    triggers.py <vanilla port> <vanilla rcon> <vanilla world> <flint port> <flint rcon> <flint world> [scene...]

`pack` puts a data pack into both worlds with an advancement for every trigger, whose criteria are that
trigger with one condition each: about the player, and about everything else the trigger may ask for
(entities, items, damage, places...). A scene makes something happen to the player on both servers, and
then the criteria that were met are compared (from the files the servers save).

Both servers: flat, offline mode, rcon password `parity`. $ONLY picks scenes by a part of their name.
"""
import json
import os
import struct
import sys
import time
import uuid
import hashlib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from loot_places import Places, only, pos  # noqa: E402
from player_conditions import NAME  # noqa: E402
from javabot import vi  # noqa: E402

WHO = str(uuid.UUID(bytes=hashlib.md5(b"OfflinePlayer:" + NAME.encode()).digest(), version=3))
TYPES = """player pig cow zombie zombie_villager villager creeper skeleton chicken wolf horse tnt end_crystal fireball small_fireball arrow trident snowball egg fishing_bobber item allay piglin iron_golem
snow_golem lightning_bolt boat oak_boat minecart strider wind_charge breeze_wind_charge potion splash_potion area_effect_cloud ender_dragon wither vex pillager enderman armor_stand""".split()
TYPES = [t for t in TYPES if t not in ("boat", "potion")]
ITEMS = """stick stone apple bread potion splash_potion bucket water_bucket milk_bucket shears brush diamond_sword diamond_axe diamond_hoe bow crossbow arrow trident wooden_spear diamond_spear fishing_rod totem_of_undying shield
carrot wheat bone golden_apple emerald saddle leather_boots diamond_helmet glass_bottle bone_meal flint_and_steel crafting_table oak_planks cooked_cod enchanted_book book ender_pearl egg name_tag lead wolf_armor honey_bottle""".split()
BLOCKS = """air stone grass_block farmland dirt chest crafting_table lever oak_door cobweb water lava honey_block slime_block powder_snow beehive bee_nest target campfire white_bed beacon torch carrots barrel oak_sapling note_block hay_block
decorated_pot sculk_catalyst sculk_sensor respawn_anchor bedrock""".split()
EFFECTS = ["slowness", "speed", "levitation", "poison", "regeneration", "absorption", "bad_omen", "hero_of_the_village", "instant_health"]
TAGS = ["is_explosion", "is_fire", "is_projectile", "is_fall", "is_player_attack", "bypasses_armor", "bypasses_shield", "is_drowning", "is_lightning", "mace_smash"]
INTS = [-1, 0, 1, 2, 3, 4, 5, 7, 8, 10, 12, 14, 15, 16, 20, 30, 40, 41, 59, 60, 64, 100, 249, 250, 1561]
FLOATS = [0.0, 0.01, 0.5, 0.99, 1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 10.0, 15.0, 20.0, 30.0, 50.0, 100.0]


def places():
    for axis, at in {"x": [-8, -3, -1, 0, 0.5, 0.51, 1, 1.5, 2, 2.5, 2.51, 3, 4, 8], "y": [-64, -61, -60.5, -60, -59.95, -59.5, -59, -58.5, -58, -56, -50, -40, 0, 60], "z": [-8, -3.5, -3, -2, -1, 0, 0.5, 0.51, 1, 2, 3, 6]}.items():
        for v in at:
            yield f"{axis} {v}", {"position": {axis: {"min": v}}}
    for b in BLOCKS:
        yield f"at {b}", {"block": {"blocks": b}}
    for d in ("overworld", "the_nether", "the_end"):
        yield d, {"dimension": d}
    yield "in plains", {"biomes": "plains"}
    yield "bright", {"light": {"light": {"min": 8}}}
    yield "sees the sky", {"can_see_sky": True}


def distances():
    for axis in ("x", "y", "z", "horizontal", "absolute"):
        for v in (0.01, 0.5, 1, 1.5, 2, 3, 4, 5, 7, 10, 20, 50, 1000):
            yield f"{axis} {v}", {axis: {"min": v}}


def about():
    """What may be asked about an entity."""
    yield "there", {}
    for t in TYPES:
        yield t, {"entity_type": t}
    for f in ("is_on_fire", "is_baby", "is_sneaking", "is_sprinting", "is_on_ground", "is_swimming", "is_flying", "is_in_water"):
        yield f, {"flags": {f: True}}
    for name, d in distances():
        yield "distance " + name, {"distance": d}
    for t in ("it", "other"):
        yield f"tagged {t}", {"entity_tags": {"any_of": [t]}}
    for slot in ("mainhand", "offhand", "head", "chest", "legs", "feet", "body", "saddle"):
        yield f"{slot} worn", {"equipment": {slot: {"count": {"min": 1}}}}
    for i in ("stick", "shield", "saddle", "wolf_armor", "totem_of_undying", "bucket", "water_bucket", "potion", "glass_bottle", "arrow", "crossbow", "bow", "diamond_sword"):
        yield f"holds {i}", {"equipment": {"mainhand": {"items": i}}}
        yield f"offhand {i}", {"equipment": {"offhand": {"items": i}}}
    for e in EFFECTS:
        yield f"has {e}", {"effects": {e: {}}}
        yield f"has {e} 2", {"effects": {e: {"amplifier": {"min": 1}}}}
    for v in ("vehicle", "passenger", "targeted_entity"):
        yield v, {v: {}}
        for t in ("pig", "player", "zombie", "strider", "minecart", "horse", "skeleton"):
            yield f"{v} {t}", {v: {"entity_type": t}}
    for h in (0.5, 1, 4, 6, 10, 14, 19, 20):
        yield f"health {h}", {"nbt": "{Health:%sf}" % h}
    yield "no AI", {"nbt": "{NoAI:1b}"}
    yield "grown", {"nbt": "{Age:0}"}
    yield "young", {"nbt": "{Age:-24000}"}
    for m in ("survival", "creative"):
        yield m, {"type_specific/player": {"gamemode": [m]}}
    for v in (1, 5, 30):
        yield f"level {v}", {"type_specific/player": {"level": {"min": v}}}
    yield "open water", {"type_specific/fishing_hook": {"in_open_water": True}}
    yield "burnt blocks", {"type_specific/lightning": {"blocks_set_on_fire": {"min": 1}}}
    yield "no burnt blocks", {"type_specific/lightning": {"blocks_set_on_fire": 0}}
    yield "struck", {"type_specific/lightning": {"entity_struck": {}}}
    yield "struck a pig", {"type_specific/lightning": {"entity_struck": {"entity_type": "pig"}}}
    for v in (0.01, 0.5, 1, 2, 3, 4, 5, 10):
        yield f"fell {v}", {"movement": {"fall_distance": {"min": v}}}


def context():
    """Conditions with nothing but an entity and a place."""
    for name, p in about():
        yield name, {"type": "entity_properties", "entity": "this", "predicate": p}
    for name, p in places():
        yield name, {"type": "location_check", "predicate": p}
    yield "below", {"type": "location_check", "offsetY": -1, "predicate": {"block": {"blocks": "stone"}}}
    yield "scores", {"type": "entity_scores", "entity": "this", "scores": {"points": {"min": 3}}}
    yield "day", {"type": "time_check", "clock": "overworld", "value": {"max": 12000}}
    yield "rain", {"type": "weather_check", "raining": True}


def spot():
    """Conditions about a block that something was done to."""
    yield from context()
    for b in BLOCKS:
        yield f"block {b}", {"type": "match_block", "blocks": b}
    yield "block named", {"type": "match_block", "nbt": "{CustomName:'Box'}"}
    yield "block open", {"type": "match_block", "state": {"open": "true"}}
    yield "block powered", {"type": "match_block", "state": {"powered": "true"}}
    yield "block level 0", {"type": "match_block", "state": {"honey_level": "0"}}
    yield "block level 5", {"type": "match_block", "state": {"honey_level": "5"}}
    yield "tool any", {"type": "match_tool", "predicate": {}}
    for i in ITEMS:
        yield f"tool {i}", {"type": "match_tool", "predicate": {"items": i}}


def items():
    yield "any", {}
    for i in ITEMS:
        yield i, {"items": i}
    for n in (0, 1, 2, 3, 5, 15, 16, 31, 63, 64):
        yield f"{n} or more", {"count": {"min": n}}
    for n in (0, 1, 2, 10, 100, 249, 250, 1560, 1561):
        yield f"wear {n}", {"predicates": {"damage": {"damage": {"min": n}}}}
        yield f"lasts {n}", {"predicates": {"damage": {"durability": {"min": n}}}}
    yield "enchanted", {"predicates": {"enchantments": [{"levels": {"min": 1}}]}}
    yield "holds enchantments", {"predicates": {"stored_enchantments": [{"levels": {"min": 1}}]}}
    yield "named", {"components": {"custom_name": "Thing"}}
    yield "potion of poison", {"predicates": {"potion_contents": {"potions": "poison"}}}
    yield "water bottle", {"predicates": {"potion_contents": {"potions": "water"}}}


def sources():
    yield "any", {}
    for t in TAGS:
        yield f"is {t}", {"tags": [{"id": "#" + t, "expected": True}]}
    for t in TYPES:
        yield f"by {t}", {"source_entity": {"entity_type": t}}
        yield f"through {t}", {"direct_entity": {"entity_type": t}}
    yield "straight", {"is_direct": True}
    yield "not straight", {"is_direct": False}


def damages():
    yield "any", {}
    for v in FLOATS:
        yield f"dealt {v}", {"dealt": {"min": v}}
        yield f"taken {v}", {"taken": {"min": v}}
    yield "blocked", {"blocked": True}
    yield "not blocked", {"blocked": False}
    for t in TYPES:
        yield f"source {t}", {"source_entity": {"entity_type": t}}
    for name, s in sources():
        yield f"type {name}", {"type": s}


def bounds():
    for v in INTS:
        yield f"{v} or more", {"min": v}


def numbers():
    for v in INTS[2:]:
        yield f"{v}", v


def effects():
    yield "none", {}
    for e in EFFECTS:
        yield e, {e: {}}
        yield f"{e} 2", {e: {"amplifier": {"min": 1}}}
        yield f"{e} long", {e: {"duration": {"min": 150}}}
        yield f"{e} hidden", {e: {"visible": False}}
        yield f"{e} ambient", {e: {"ambient": True}}


def potions():
    yield "any", {}
    for i in ("poison", "water", "awkward"):
        yield i, {"potions": i}


def one_of(*ids):
    return lambda: ((i, i) for i in ids)


def blocks():
    return ((b, b) for b in BLOCKS)


def states():
    yield "lower", {"half": "lower"}
    yield "level 0", {"level": "0"}
    yield "level 8", {"level": "8"}
    yield "honey 5", {"honey_level": "5"}
    yield "facing north", {"facing": "north"}


def slots():
    for k in ("occupied", "full", "empty"):
        for v in (0, 1, 2, 3, 38, 39, 40, 41):
            yield f"{k} {v}", {k: {"min": v}}


def listed(f):
    """Lists of one, and one of two."""
    def out():
        yield "[]", []
        for name, v in f():
            yield name, [v]
        yield "two of any", [next(iter(f()))[1]] * 2
    return out


RECIPES = one_of("stick", "oak_planks", "crafting_table", "bread", "torch", "suspicious_stew_from_poppy", "repair_item")
FIELDS = {
    "player_killed_entity": {"entity": context, "killing_blow": sources},
    "entity_killed_player": {"entity": context, "killing_blow": sources},
    "kill_mob_near_sculk_catalyst": {"entity": context, "killing_blow": sources},
    "enter_block": {"blocks": blocks, "state": states}, "slide_down_block": {"blocks": blocks, "state": states},
    "inventory_changed": {"slots": slots, "items": listed(items)},
    "recipe_unlocked": {"recipes": RECIPES}, "recipe_crafted": {"recipes": RECIPES}, "crafter_recipe_crafted": {"recipes": RECIPES},
    "player_hurt_entity": {"damage": damages, "entity": context}, "entity_hurt_player": {"damage": damages},
    "enchanted_item": {"item": items, "levels": bounds},
    "filled_bucket": {"item": items}, "consume_item": {"item": items}, "used_totem": {"item": items}, "using_item": {"item": items}, "shot_crossbow": {"item": items},
    "brewed_potion": {"potion": potions}, "construct_beacon": {"level": bounds}, "used_ender_eye": {"distance": bounds},
    "summoned_entity": {"entity": context}, "tame_animal": {"entity": context},
    "bred_animals": {"parent": context, "partner": context, "child": context}, "cured_zombie_villager": {"zombie": context, "villager": context},
    "villager_trade": {"villager": context, "item": items}, "item_durability_changed": {"item": items, "durability": bounds, "delta": bounds},
    "levitation": {"distance": distances, "duration": bounds},
    "changed_dimension": {"from": one_of("overworld", "the_nether", "the_end"), "to": one_of("overworld", "the_nether", "the_end")},
    "placed_block": {"location": spot}, "item_used_on_block": {"location": spot}, "allay_drop_item_on_block": {"location": spot}, "default_block_use": {"location": spot}, "any_block_use": {"location": spot},
    "effects_changed": {"effects": effects, "source": context},
    "nether_travel": {"start_position": places, "distance": distances}, "fall_from_height": {"start_position": places, "distance": distances}, "ride_entity_in_lava": {"start_position": places, "distance": distances},
    "fall_after_explosion": {"start_position": places, "distance": distances, "cause": context},
    "fishing_rod_hooked": {"rod": items, "entity": context, "item": items}, "channeled_lightning": {"victims": listed(context)}, "spear_mobs": {"count": numbers},
    "killed_by_arrow": {"victims": listed(context), "unique_entity_types": bounds, "fired_from_weapon": items},
    "bee_nest_destroyed": {"blocks": blocks, "state": states, "item": items, "num_bees_inside": bounds},
    "target_hit": {"signal_strength": bounds, "projectile": context},
    "player_generates_container_loot": {"loot_tables": one_of("chests/simple_dungeon", "chests/igloo_chest", "archaeology/desert_well")},
    "thrown_item_picked_up_by_entity": {"item": items, "entity": context}, "thrown_item_picked_up_by_player": {"item": items, "entity": context},
    "player_interacted_with_entity": {"item": items, "entity": context}, "player_sheared_equipment": {"item": items, "entity": context},
    "lightning_strike": {"lightning": context, "bystander": context},
}
PLAIN = "avoid_vibration hero_of_the_village location slept_in_bed started_riding tick voluntary_exile".split()
NEEDED = {"recipes", "loot_tables"}
LONG = int(os.environ.get("LONG", 14))


def criteria(trigger):
    fields = FIELDS.get(trigger, {})
    must = {k: next(iter(f()))[1] for k, f in fields.items() if k in NEEDED}
    if not must:
        yield "always", {}
    for name, c in context():
        yield f"player: {name}", {**must, "player": c}
    for k, f in fields.items():
        for name, v in f():
            yield f"{k}: {name}", {k: v}


def pack(worlds):
    for world in worlds:
        root = os.path.join(world, "datapacks", "triggers")
        os.makedirs(os.path.join(root, "data/t/advancement"), exist_ok=True)
        json.dump({"pack": {"description": "triggers", "min_format": 129, "max_format": 129}}, open(os.path.join(root, "pack.mcmeta"), "w"))
        for t in list(FIELDS) + PLAIN:
            known = {name: {"trigger": t, "conditions": c} for name, c in criteria(t)}
            # (Never whole, so it listens on.)
            known["never"] = {"trigger": "impossible"}
            json.dump({"criteria": known}, open(os.path.join(root, f"data/t/advancement/{t}.json"), "w"))


class Triggers(Places):
    def __init__(self, a):
        super().__init__(a)
        self.worlds = (a[2], a[5])
        self.fired = {}

    def begin(self, *cmds, stand=(0.5, -60.0, -3.5)):
        # (Vanilla goes on using a stack that /clear emptied.)
        self.release()
        self.wait(2)
        self.clear()
        self.do("tp @e[type=!player] 0 -500 0", f"effect give {NAME} instant_health 1 5")
        self.wait(3)
        self.do(f"effect clear {NAME}", "time set 14000", f"scoreboard players set {NAME} points 5", f"experience set {NAME} 0 levels", f"attribute {NAME} block_break_speed base set 1024")
        self.stand(*stand)
        self.do(*cmds)
        # (A blow protects for half a second.)
        self.wait(11)
        self.both(lambda b: b.events.clear())
        self.do(f"advancement revoke {NAME} everything")

    def met(self):
        out = []
        for s, world in zip(self.s, self.worlds):
            s.r.cmd("save-all flush")
            try:
                saved = json.load(open(os.path.join(world, "players", "advancements", f"{WHO}.json")))
            except FileNotFoundError:
                saved = {}
            out.append({k.removeprefix("t:"): set(v["criteria"]) for k, v in saved.items() if k.startswith("t:")})
        return out

    def end(self, name, *triggers, wait=6, skip=(), light=True, but=()):
        """Compare the criteria met since `begin`. `triggers`: the ones this is about. `light`: whether
        light has a say (vanilla works it out some time after a block has changed). `but`: beginnings of
        criteria that do not count."""
        self.wait(wait)
        got = self.met()
        self.scenes += 1
        wrong = []
        for t in sorted(set(got[0]) | set(got[1])):
            if t in ("tick", "location", *skip) and t not in triggers:
                continue
            v, f = ({c for c in g.get(t, ()) if (light or not c.endswith((": bright", ": sees the sky"))) and not c.startswith(tuple(but))} for g in got)
            self.fired[t] = max(self.fired.get(t, 0), len(v))
            if v != f:
                wrong.append(f"    {t}: vanilla only {sorted(v - f)[:LONG]}, flint only {sorted(f - v)[:LONG]}" if v and f else f"    {t}: only on {'vanilla' if v else 'flint'} {sorted(v or f)[:LONG * 4]}")
        missing = [t for t in triggers if t not in got[0]]
        self.bad += bool(wrong)
        counts = ", ".join(f"{t} {len(got[0].get(t, ()))}" for t in triggers)
        print(f"{name}: {'DIFFERENT' if wrong else 'the same'} ({counts})" + (f"  <- NOT FIRED: {missing}" if missing else ""), flush=True)
        print(*wrong, sep="\n", end="\n" if wrong else "")

    def newest(self, s):
        """The entity a client was told of last."""
        return [e[1] for e in s.b.events if e[0] == "add_entity"][-1]

    def use_entity(self, offhand=False):
        for s in self.s:
            s.b.send(26, vi(self.newest(s)) + vi(int(offhand)) + b"\0\0")

    def attack(self):
        for s in self.s:
            s.b.send(1, vi(self.newest(s)))
            s.b.send(46, b"")

    def release(self):
        """Let go of the item in use."""
        self.both(lambda b: b.send(41, vi(6) + pos(0, 0, 0) + bytes([0]) + vi(0)))

    def use(self, yaw=0.0, pitch=0.0):
        self.both(lambda b: b.use_item(yaw, pitch))


SCENES = {}


def scene(*triggers):
    def add(f):
        SCENES[f.__name__] = (f, triggers)
        return f
    return add


@scene("default_block_use", "any_block_use")
def blocks_used(p):
    p.begin("setblock 1 -60 -2 chest{CustomName:'Box'}")
    p.hold("stick")
    p.use_on(1, -60, -2)
    p.end("a chest opened", "default_block_use", "any_block_use", "inventory_changed")
    p.both(lambda b: b.close())
    p.begin("setblock 1 -60 -2 lever[face=floor]")
    p.use_on(1, -60, -2)
    p.end("a lever pulled", "default_block_use", "any_block_use")
    p.begin("setblock 1 -60 -2 oak_door", "setblock 1 -59 -2 oak_door[half=upper]")
    p.hold("stick")
    p.use_on(1, -60, -2)
    p.end("a door opened", "default_block_use", "any_block_use")
    p.begin("setblock 1 -60 -2 beehive[honey_level=5]")
    p.hold("glass_bottle")
    p.use_on(1, -60, -2)
    p.end("honey taken", "any_block_use", "item_used_on_block")


@scene("placed_block", "item_used_on_block")
def items_on_blocks(p):
    for name, item, setup, at, triggers in (
        ("a stone placed", "stone 5", [], (1, -61, -2), ["placed_block"]),
        ("carrots planted", "carrot 3", ["setblock 1 -61 -2 farmland"], (1, -61, -2), ["placed_block"]),
        ("ground hoed", "diamond_hoe", [], (1, -61, -2), ["item_used_on_block", "item_durability_changed"]),
        ("bone meal", "bone_meal 4", ["setblock 1 -61 -2 farmland", "setblock 1 -60 -2 carrots"], (1, -60, -2), ["item_used_on_block"]),
        ("a fire lit", "flint_and_steel", ["setblock 1 -60 -2 campfire[lit=false]"], (1, -60, -2), ["item_used_on_block"]),
        ("a sapling placed", "oak_sapling", [], (1, -61, -2), ["placed_block"]),
        ("a wooden stick on stone", "stick", ["setblock 1 -61 -2 stone"], (1, -61, -2), []),
        ("a door placed", "oak_door", [], (1, -61, -2), ["placed_block"]),
        ("a boat placed", "oak_boat", [], (1, -61, -2), []),
        ("a fire set", "flint_and_steel", [], (1, -61, -2), ["placed_block", "item_used_on_block", "item_durability_changed"]),
        ("a fire set with a charge", "fire_charge 2", [], (1, -61, -2), ["item_used_on_block"]),
        ("no room for a fire", "flint_and_steel", ["setblock 1 -60 -2 cobweb"], (1, -61, -2), []),
        ("a candle put out", "air", ["setblock 1 -60 -2 candle[lit=true]"], (1, -60, -2), ["item_used_on_block"]),
        ("a potato on a campfire", "potato 3", ["setblock 1 -60 -2 campfire"], (1, -60, -2), ["item_used_on_block"]),
        ("a campfire doused", "diamond_shovel", ["setblock 1 -60 -2 campfire"], (1, -60, -2), ["item_used_on_block"]),
        ("a log stripped", "diamond_axe", ["setblock 1 -60 -2 oak_log"], (1, -60, -2), ["item_used_on_block"]),
        ("copper waxed", "honeycomb 2", ["setblock 1 -60 -2 copper_block"], (1, -60, -2), ["item_used_on_block"]),
        ("a pumpkin carved", "shears", ["setblock 1 -60 -2 pumpkin"], (1, -60, -2), ["item_used_on_block"]),
        ("a cauldron filled", "water_bucket", ["setblock 1 -60 -2 cauldron"], (1, -60, -2), ["item_used_on_block"]),
        ("cake eaten", "stick", ["setblock 1 -60 -2 cake", f"effect give {NAME} hunger 1 255"], (1, -60, -2), ["default_block_use"]),
        ("powder snow put down", "powder_snow_bucket", [], (1, -61, -2), ["placed_block"]),
    ):
        if only(name):
            p.begin(*setup)
            p.hold(item)
            p.use_on(*at)
            p.end(name, *triggers, light=False)
    for name, item, setup in (("water poured out", "water_bucket", []), ("lava poured out", "lava_bucket", []), ("water into a slab", "water_bucket", ["setblock 0 -60 -2 oak_slab"]), ("a cod let go", "cod_bucket", [])):
        if only(name):
            p.begin(*setup)
            p.hold(item)
            p.stand(0.5, -60.0, -3.5, 0.0, 50.0)
            p.do(f"advancement revoke {NAME} everything")
            p.use(0.0, 50.0)
            p.end(name, "placed_block", light=False, skip=["enter_block"])
            p.do("fill -3 -60 -6 4 -60 1 air")


@scene("consume_item", "using_item", "inventory_changed", "effects_changed")
def eaten(p):
    for name, item, more in (("an apple eaten", "golden_apple 2", ["effects_changed"]), ("a potion drunk", "potion[potion_contents=poison]", ["effects_changed"]), ("milk drunk", "milk_bucket", ["effects_changed"]), ("honey drunk", "honey_bottle", []), ("a shield raised", "shield", [])):
        if not only(name):
            continue
        p.begin(f"effect give {NAME} slowness 100 1" if "milk" in item else f"effect clear {NAME}")
        p.hold(item)
        p.use()
        p.end(name, "using_item", *([] if item == "shield" else ["consume_item"]), *more, wait=60)


@scene("inventory_changed", "recipe_unlocked")
def things_given(p):
    for name, cmd in (("sticks given", f"give {NAME} stick 20"), ("a full stack given", f"give {NAME} stone 64"), ("a worn sword given", f"give {NAME} diamond_sword[damage=100,custom_name='Thing',enchantments={{sharpness:2}}]"),
                      ("a potion given", f"give {NAME} potion[potion_contents=poison]"), ("a book given", f"give {NAME} enchanted_book[stored_enchantments={{sharpness:2}}]"), ("a helmet put on", f"item replace entity {NAME} armor.head with diamond_helmet"),
                      ("two kinds given", f"give {NAME} apple 16")):
        if only(name):
            p.begin(f"give {NAME} emerald 2" if "two" in name else "say")
            p.do(cmd)
            p.end(name, "inventory_changed")
    p.begin(f"recipe take {NAME} *")
    p.do(f"recipe give {NAME} stick", f"recipe give {NAME} bread")
    p.end("recipes given", "recipe_unlocked")
    p.begin()
    p.do(f"item replace entity {NAME} container.3 with stick 7", "wait")
    p.wait(3)
    p.do(f"clear {NAME}")
    p.end("things cleared", "inventory_changed")


@scene("effects_changed")
def effects_given(p):
    for name, cmds in (("an effect given", [f"effect give {NAME} speed 10 0"]), ("a strong hidden effect given", [f"effect give {NAME} regeneration 5 1 true"]), ("an effect cleared", [f"effect give {NAME} speed 10 0", f"effect clear {NAME}"]),
                       ("two effects", [f"effect give {NAME} speed 10 0", f"effect give {NAME} slowness 100 1"])):
        if only(name):
            p.begin()
            p.do(*cmds)
            p.end(name, "effects_changed")
    p.begin()
    p.do("summon splash_potion 0.5 -57 -3.5 {Item:{id:splash_potion,count:1,components:{potion_contents:poison}},Tags:[it]}")
    p.end("a potion thrown by nobody", "effects_changed", wait=15)
    p.begin("summon zombie 3.5 -60 0.5 {NoAI:1b,Tags:[it]}")
    p.do("execute as @e[tag=it] run data modify storage t uuid set from entity @s UUID", "summon splash_potion 0.5 -57 -3.5 {Item:{id:splash_potion,count:1,components:{potion_contents:poison}},Tags:[thrown],Owner:[I;0,0,0,0]}", "data modify entity @e[tag=thrown,limit=1] Owner set from storage t uuid")
    p.end("a potion thrown by a zombie", "effects_changed", wait=15)
    p.begin("summon pig 3.5 -60 0.5 {NoAI:1b,Tags:[it]}")
    p.do(f"execute as @e[tag=it] run effect give {NAME} speed 10")
    p.end("an effect given by a pig", "effects_changed")
    p.begin("setblock 0 -61 -4 beacon")
    p.do("summon area_effect_cloud 0.5 -60 -3.5 {Radius:3f,Duration:60,WaitTime:0,potion_contents:{potion:poison},Tags:[it]}")
    p.end("a cloud", "effects_changed", wait=25)


@scene("levitation")
def floating(p):
    p.begin()
    p.do(f"effect give {NAME} levitation 5 1")
    p.wait(5)
    for i in range(8):
        p.both(lambda b: b.move(0.5, -60 + i * 0.4, -3.5 + i * 0.1, False))
        p.wait(2)
    p.end("floating up", "levitation", "effects_changed", skip=("fall_from_height",))


@scene("entity_hurt_player", "entity_killed_player")
def players_hurt(p):
    zombie = "summon zombie 2.5 -60 -1.5 {NoAI:1b,Tags:[it],equipment:{mainhand:{id:stick,count:1}}}"
    for name, setup, act, triggers in (
        ("hurt by nobody", [], f"damage {NAME} 5 generic", []),
        ("hurt by a zombie", [zombie], f"damage {NAME} 5 mob_attack by @e[tag=it,limit=1]", []),
        ("hurt by an arrow of a zombie", [zombie, "summon arrow 5 -40 5 {NoGravity:1b,Tags:[shot]}"], f"damage {NAME} 5 arrow by @e[tag=shot,limit=1] from @e[tag=it,limit=1]", []),
        ("hurt in armor", [f"item replace entity {NAME} armor.chest with diamond_chestplate"], f"damage {NAME} 5 mob_attack", ["item_durability_changed"]),
        ("hurt with absorption", [f"effect give {NAME} absorption 100 1"], f"damage {NAME} 5 generic", []),
        ("hurt by a blast", ["summon creeper 1.5 -60 -3.5 {ignited:1b,Fuse:4s,Tags:[it],ExplosionRadius:1b}"], "say", []),
        ("saved by a totem", [f"item replace entity {NAME} weapon.offhand with totem_of_undying"], f"damage {NAME} 100 generic", ["used_totem", "effects_changed"]),
    ):
        if only(name):
            p.begin(*setup)
            p.do(act)
            p.end(name, "entity_hurt_player", *triggers, wait=10)
    p.begin(zombie)
    p.hold("shield", "weapon.offhand")
    p.stand(0.5, -60.0, -3.5, -45.0, 0.0)
    for s in p.s:
        s.b.dig_seq += 1
        s.b.send(67, vi(1) + vi(s.b.dig_seq) + struct.pack(">ff", -45.0, 0.0))
    p.wait(10)
    p.do(f"damage {NAME} 5 mob_attack by @e[tag=it,limit=1]")
    p.end("blocked with a shield", "entity_hurt_player", "using_item", "item_durability_changed")
    for name, setup, act in (("killed by nobody", [], f"damage {NAME} 500 generic"), ("killed by a zombie", [zombie], f"damage {NAME} 500 mob_attack by @e[tag=it,limit=1]"),
                             ("killed by an arrow", [zombie, "summon arrow 5 -40 5 {NoGravity:1b,Tags:[shot]}"], f"damage {NAME} 500 arrow by @e[tag=shot,limit=1] from @e[tag=it,limit=1]"),
                             ("falling after a blow", [zombie, f"damage {NAME} 1 mob_attack by @e[tag=it,limit=1]"], f"damage {NAME} 500 fall")):
        if only(name):
            p.begin(*setup)
            p.wait(12)
            p.do(act)
            # (Vanilla goes on using a stack that is no longer there.)
            p.end(name, "entity_hurt_player", *([] if "nobody" in name else ["entity_killed_player"]), skip=("using_item",))
            p.both(lambda b: b.send(12, vi(0)))
            p.wait(10)


@scene("player_hurt_entity", "player_killed_entity")
def mobs_hurt(p):
    pig = "summon pig 1.5 -60 -2.5 {NoAI:1b,Tags:[it]}"
    for name, setup, item, triggers in (
        ("a pig hit", [pig], "diamond_sword[damage=5]", ["player_hurt_entity", "item_durability_changed"]),
        ("a pig hit with the hand", [pig], "air", ["player_hurt_entity"]),
        ("a pig killed", ["summon pig 1.5 -60 -2.5 {NoAI:1b,Tags:[it],Health:1f}"], "diamond_axe", ["player_hurt_entity", "player_killed_entity"]),
        ("a zombie on a chicken hit", ["summon chicken 1.5 -60 -2.5 {NoAI:1b,Passengers:[{id:zombie,NoAI:1b,Tags:[it]}]}"], "stick", ["player_hurt_entity"]),
        ("an armor stand hit", ["summon armor_stand 1.5 -60 -2.5"], "stick", []),
    ):
        if only(name):
            p.begin()
            p.hold(item)
            p.do(*setup)
            p.wait(15)
            p.do(f"advancement revoke {NAME} everything")
            p.attack()
            p.end(name, *triggers)
    p.begin(pig, "setblock 2 -60 -3 sculk_catalyst")
    p.do(f"damage @e[tag=it,limit=1] 50 player_attack by {NAME}")
    p.end("killed near a catalyst", "player_killed_entity", "kill_mob_near_sculk_catalyst", "player_hurt_entity", skip=["enter_block"])
    p.begin(pig, "summon tnt 5 -40 5 {NoGravity:1b,fuse:2000,Tags:[shot]}")
    p.do(f"damage @e[tag=it,limit=1] 50 player_explosion by @e[tag=shot,limit=1] from {NAME}")
    p.end("killed with TNT", "player_killed_entity", "player_hurt_entity")


@scene("shot_crossbow", "killed_by_arrow", "target_hit")
def shots(p):
    for name, item, setup, triggers in (
        ("a crossbow shot", "crossbow[charged_projectiles=[{id:arrow}],enchantments={piercing:4}]", ["summon pig 0.5 -60 1.5 {NoAI:1b,Tags:[it],Health:1f}", "summon cow 0.5 -60 3.5 {NoAI:1b,Tags:[other],Health:1f}"], ["shot_crossbow", "killed_by_arrow"]),
        ("a trident at a pig", "trident", [], []),
    ):
        if only(name):
            p.begin(*setup)
            p.hold(item)
            p.stand(0.5, -60.0, -3.5, 0.0, 12.0 if "crossbow shot" in name else 0.0)
            p.do(f"advancement revoke {NAME} everything")
            p.use(0.0, 12.0 if "crossbow shot" in name else 0.0)
            # (How hard an arrow hits is chance.)
            p.end(name, *triggers, wait=25, skip=["player_hurt_entity"])
    for kind in ("arrow", "snowball", "trident"):
        if only(f"a target hit by {kind}"):
            p.begin("setblock 0 -59 1 target")
            p.do(f"summon {kind} 0.3 -58.4 -1.5 {{NoGravity:1b,Tags:[it]}}", f"data modify entity @e[tag=it,limit=1] Owner set from entity {NAME} UUID", "data modify entity @e[tag=it,limit=1] Motion set value [0d,0d,0.8d]")
            p.end(f"a target hit by {kind}", "target_hit", wait=10)


@scene("lightning_strike", "channeled_lightning")
def lightning(p):
    p.begin("summon pig 3.5 -60 0.5 {NoAI:1b,Tags:[other]}")
    p.do("summon lightning_bolt 2.5 -60 0.5 {Tags:[it]}")
    p.end("lightning", "lightning_strike", wait=20)
    p.begin("summon pig 0.5 -60 1.5 {NoAI:1b,Tags:[it]}", "weather thunder")
    p.wait(120)
    p.hold("trident[enchantments={channeling:1}]")
    p.stand(0.5, -60.0, -3.5, 0.0, 14.0)
    p.do(f"advancement revoke {NAME} everything")
    p.use(0.0, 14.0)
    p.wait(15)
    p.release()
    p.end("a channelling trident", "channeled_lightning", "lightning_strike", wait=30)
    p.do("weather clear")


@scene("summoned_entity", "bred_animals", "tame_animal", "cured_zombie_villager")
def animals(p):
    p.begin("setblock 1 -60 -1 snow_block", "setblock 1 -59 -1 snow_block")
    p.hold("carved_pumpkin")
    p.use_on(1, -59, -1)
    p.end("a snow golem built", "summoned_entity", light=False)
    p.begin("setblock 1 -60 -1 iron_block", "setblock 1 -59 -1 iron_block", "setblock 0 -59 -1 iron_block", "setblock 2 -59 -1 iron_block")
    p.hold("carved_pumpkin")
    p.use_on(1, -59, -1)
    p.end("an iron golem built", "summoned_entity", light=False)
    p.begin()
    p.hold("wheat 9")
    p.do("summon cow 1.5 -60 -1.5 {Tags:[it],InLove:600}")
    p.wait(4)
    first = [p.newest(s) for s in p.s]
    p.do("summon cow 1.5 -60 -1.5 {Tags:[other]}")
    p.wait(4)
    p.use_entity()
    for s, e in zip(p.s, first):
        s.b.send(26, vi(e) + vi(0) + b"\0\0")
    p.end("cows bred", "bred_animals", "player_interacted_with_entity", wait=120)
    p.begin()
    p.hold("bone 64")
    p.do("summon wolf 1.5 -60 -1.5 {NoAI:1b,Tags:[it]}")
    p.wait(4)
    for _ in range(40):
        p.use_entity()
        p.wait(1)
    p.end("a wolf tamed", "tame_animal", "player_interacted_with_entity")
    p.begin("summon zombie_villager 1.5 -60 -1.5 {NoAI:1b,Tags:[it],ConversionTime:40,VillagerData:{profession:none,type:plains,level:1}}")
    p.do(f"data modify entity @e[tag=it,limit=1] ConversionPlayer set from entity {NAME} UUID")
    p.end("a villager cured", "cured_zombie_villager", wait=80)


@scene("player_interacted_with_entity", "player_sheared_equipment", "villager_trade")
def entities_used(p):
    for name, item, what, triggers in (
        ("a cow milked", "bucket", "cow 1.5 -60 -1.5 {NoAI:1b,Tags:[it]}", ["player_interacted_with_entity", "inventory_changed"]),
        ("a pig named", "name_tag[custom_name='Thing']", "pig 1.5 -60 -1.5 {NoAI:1b,Tags:[it]}", ["player_interacted_with_entity"]),
        ("a pig saddled", "saddle", "pig 1.5 -60 -1.5 {NoAI:1b,Tags:[it]}", ["player_interacted_with_entity"]),
        ("a saddle sheared off", "shears", "pig 1.5 -60 -1.5 {NoAI:1b,Tags:[it],equipment:{saddle:{id:saddle,count:1}}}", ["player_sheared_equipment", "player_interacted_with_entity"]),
        ("a sheep sheared", "shears", "sheep 1.5 -60 -1.5 {NoAI:1b,Tags:[it]}", ["player_interacted_with_entity"]),
        ("a pig ridden", "stick", "pig 1.5 -60 -1.5 {NoAI:1b,Tags:[it],equipment:{saddle:{id:saddle,count:1}}}", ["started_riding"]),
        ("an armor stand dressed", "leather_boots", "armor_stand 1.5 -60 -1.5 {Tags:[it]}", []),
        ("a frame filled", "apple", "item_frame 1 -60 -2 {Facing:1b,Tags:[it]}", []),
    ):
        if only(name):
            p.begin()
            p.hold(item)
            p.do("summon " + what)
            p.wait(4)
            p.do(f"advancement revoke {NAME} everything")
            p.use_entity()
            p.end(name, *triggers, wait=20 if "sheared off" in name else 6)
            p.do(f"ride {NAME} dismount")
    for name, item, what in (("a wolf told to sit", "stick", "wolf 1.5 -60 -1.5 {NoAI:1b,Tags:[it]}"), ("a lead taken off", "stick", "pig 1.5 -60 -1.5 {NoAI:1b,Tags:[it]}")):
        if only(name):
            p.begin()
            p.hold(item)
            p.do("summon " + what, f"data modify entity @e[tag=it,limit=1] {'Owner' if 'wolf' in name else 'leash.UUID'} set from entity {NAME} UUID")
            p.wait(6)
            p.do(f"advancement revoke {NAME} everything")
            p.use_entity()
            # (A lead that drops is picked up when chance throws it near.)
            p.end(name, "player_interacted_with_entity", skip=["inventory_changed"])
    p.begin(f"give {NAME} emerald 5")
    p.do("summon villager 1.5 -60 -1.5 {NoAI:1b,Tags:[it],VillagerData:{profession:farmer,type:plains,level:1},Offers:{Recipes:[{buy:{id:emerald,count:1},sell:{id:bread,count:6},maxUses:9}]}}")
    p.wait(4)
    p.use_entity()
    p.wait(6)
    p.both(lambda b: b.click(30))
    p.wait(2)
    p.both(lambda b: b.click(0))
    p.wait(3)
    p.both(lambda b: b.click(2))
    p.end("a trade", "villager_trade", "inventory_changed")
    p.both(lambda b: b.close())


@scene("started_riding", "ride_entity_in_lava")
def rides(p):
    p.begin("summon minecart 2.5 -60 0.5 {Tags:[it]}")
    p.do(f"ride {NAME} mount @e[tag=it,limit=1]")
    p.end("a ride", "started_riding")
    p.do(f"ride {NAME} dismount")
    p.begin("fill -3 -61 -3 3 -61 6 lava", "summon strider 2.5 -60 0.5 {NoAI:1b,Tags:[it]}")
    p.do(f"ride {NAME} mount @e[tag=it,limit=1]")
    p.wait(10)
    # (Into the lava a bit: a strider without a mind of its own does not float.)
    p.do("tp @e[tag=it,limit=1] 1.5 -60.6 2.5")
    p.wait(4)
    p.do("tp @e[tag=it,limit=1] 1.5 -60.6 4.5")
    p.end("a ride over lava", "started_riding", "ride_entity_in_lava", wait=10)
    p.do(f"ride {NAME} dismount")


@scene("changed_dimension", "nether_travel")
def travels(p):
    p.begin()
    p.do(f"execute in the_nether run tp {NAME} 3.5 100 0.5")
    p.wait(20)
    p.do(f"execute in overworld run tp {NAME} 0.5 -60 -3.5")
    p.end("to the Nether and back", "changed_dimension", "nether_travel", wait=20)
    p.begin()
    p.do(f"execute in the_end run tp {NAME} 3.5 100 0.5")
    p.wait(20)
    p.do(f"execute in overworld run tp {NAME} 0.5 -60 -3.5")
    # (How far its chunks are when the player gets there is a matter of time.)
    p.end("to the End and back", "changed_dimension", wait=20, light=False)


@scene("fall_from_height", "fall_after_explosion")
def falls(p):
    def fall(steps, dy=0.5):
        for i in range(steps):
            p.both(lambda b: b.move(0.5, b.pos[1] - dy, -3.5, i == steps - 1))
            p.wait(1)
    p.begin()
    p.stand(0.5, -55.0, -3.5, ground=False)
    fall(10)
    p.end("a fall", "fall_from_height", "entity_hurt_player")
    p.begin(f"gamemode creative {NAME}")
    p.do("summon wind_charge 1.3 -59 -3.5 {Motion:[0d,-1d,0d],Tags:[it]}")
    p.wait(6)
    fall(4, -0.5)
    fall(4)
    # (Flint looks at what blew up at once, vanilla from where the fall begins.)
    p.end("a fall after a wind charge", "fall_after_explosion", "fall_from_height", but=("cause: distance", "cause: y"))


@scene("enter_block", "location", "tick", "slide_down_block")
def places_entered(p):
    for name, setup, at in (("a cobweb", ["setblock 0 -60 -4 cobweb"], (0.5, -60.0, -3.5)), ("water", ["setblock 0 -60 -4 water"], (0.5, -60.0, -3.5)), ("flowing water", ["setblock 0 -60 -4 water[level=8]", "setblock 0 -59 -4 water[level=8]"], (0.5, -60.0, -3.5)),
                            ("a door", ["setblock 0 -60 -4 oak_door[open=true]", "setblock 0 -59 -4 oak_door[half=upper,open=true]"], (0.5, -60.0, -3.5)), ("powder snow", ["setblock 0 -60 -4 powder_snow"], (0.5, -60.0, -3.5))):
        if only(name):
            p.begin(*setup, stand=(0.5, -60.0, 2.5))
            p.stand(*at)
            p.end("inside " + name, "enter_block", "tick", "location", wait=24)


@scene("slept_in_bed")
def sleeping(p):
    p.begin("setblock 1 -60 -2 white_bed[part=foot,facing=south]", "setblock 1 -60 -1 white_bed[part=head,facing=south]")
    p.use_on(1, -60, -2)
    p.end("asleep", "slept_in_bed", "default_block_use")
    p.both(lambda b: b.send(42, vi(b.id) + vi(0) + vi(0)))
    p.wait(5)


@scene("filled_bucket", "brewed_potion", "enchanted_item", "construct_beacon", "recipe_crafted")
def workshops(p):
    p.begin("setblock 0 -61 -2 water")
    p.hold("bucket")
    p.stand(0.5, -60.0, -3.5, 0.0, 41.0)
    p.use(0.0, 41.0)
    p.end("a bucket filled", "filled_bucket", "inventory_changed")
    p.begin("setblock 1 -60 -2 brewing_stand{Items:[{Slot:0b,id:potion,count:1,components:{potion_contents:poison}}]}")
    p.use_on(1, -60, -2)
    p.wait(5)
    p.both(lambda b: b.click(0))
    p.end("a potion taken", "brewed_potion")
    p.both(lambda b: b.close())
    p.begin("setblock 1 -60 -2 enchanting_table", f"experience set {NAME} 40 levels", f"item replace entity {NAME} container.9 with diamond_sword", f"item replace entity {NAME} container.10 with lapis_lazuli 10")
    p.use_on(1, -60, -2)
    p.wait(5)
    p.both(lambda b: b.click(2))
    p.wait(2)
    p.both(lambda b: b.click(0))
    p.wait(2)
    p.both(lambda b: b.click(3))
    p.wait(2)
    p.both(lambda b: b.click(1))
    p.wait(4)
    p.both(lambda b: b.send(17, vi(b.window) + vi(0)))
    p.end("a sword enchanted", "enchanted_item", skip=("inventory_changed",))
    p.both(lambda b: b.close())
    p.begin("fill 2 -60 -4 4 -60 -2 iron_block", "setblock 3 -59 -3 beacon")
    p.end("a beacon", "construct_beacon", wait=100)
    p.begin("setblock 1 -60 -2 crafting_table", f"item replace entity {NAME} container.9 with oak_planks 8")
    p.use_on(1, -60, -2)
    p.wait(5)
    p.both(lambda b: b.click(10))
    p.wait(2)
    p.both(lambda b: b.click(1, 1))
    p.wait(2)
    p.both(lambda b: b.click(4, 1))
    p.wait(2)
    p.both(lambda b: b.click(10))
    p.wait(3)
    p.both(lambda b: b.click(0))
    p.end("sticks crafted", "recipe_crafted", "inventory_changed")
    p.both(lambda b: b.close())
    p.begin("setblock 1 -60 -2 crafter[orientation=west_up]{Items:[{Slot:0b,id:oak_planks,count:2},{Slot:3b,id:oak_planks,count:2}]}")
    p.do("setblock 1 -59 -2 redstone_block")
    p.end("sticks from a crafter", "crafter_recipe_crafted", wait=15)


@scene("thrown_item_picked_up_by_player", "thrown_item_picked_up_by_entity", "allay_drop_item_on_block")
def thrown(p):
    p.begin("summon piglin 0.5 -60 -0.5 {Tags:[it],IsImmuneToZombification:1b,CanPickUpLoot:1b}")
    p.hold("gold_ingot 3")
    p.stand(0.5, -60.0, -3.5, 0.0, 20.0)
    p.do(f"advancement revoke {NAME} everything")
    p.both(lambda b: b.drop_one())
    p.end("gold for a piglin", "thrown_item_picked_up_by_entity", wait=60, skip=("entity_hurt_player", "inventory_changed"), but=("player: health",))
    p.begin("summon allay 0.5 -60 -0.5 {Tags:[it],equipment:{mainhand:{id:stick,count:1}}}")
    p.hold("stick 3")
    p.stand(0.5, -60.0, -3.5, 0.0, 20.0)
    p.do(f"advancement revoke {NAME} everything")
    p.both(lambda b: b.drop_one())
    # (Where it flies meanwhile is chance.)
    p.end("a stick for an allay", "thrown_item_picked_up_by_entity", wait=60, skip=("inventory_changed",), but=("entity: distance", "entity: fell", "entity: is_on_ground", "entity: x", "entity: y", "entity: z"))


@scene("player_generates_container_loot")
def chests(p):
    p.begin("setblock 1 -60 -2 chest{LootTable:'chests/simple_dungeon'}")
    p.use_on(1, -60, -2)
    p.end("a loot chest", "player_generates_container_loot", "default_block_use")
    p.both(lambda b: b.close())
    p.begin("summon chest_minecart 1.5 -60 -1.5 {LootTable:'chests/igloo_chest'}")
    p.wait(3)
    p.do(f"advancement revoke {NAME} everything")
    p.do("summon chest_minecart 1.5 -60 -1.5 {LootTable:'chests/igloo_chest'}")
    p.wait(3)
    p.use_entity()
    p.end("a loot cart", "player_generates_container_loot")
    p.both(lambda b: b.close())


@scene("bee_nest_destroyed", "avoid_vibration", "fishing_rod_hooked", "voluntary_exile", "item_durability_changed")
def odds(p):
    p.begin("setblock 2 -60 -2 beehive[honey_level=5]{bees:[{entity_data:{id:bee},ticks_in_hive:0,min_ticks_in_hive:6000}]}")
    p.hold("diamond_axe[enchantments={silk_touch:1}]")
    p.dig(2, -60, -2)
    p.end("a hive broken", "bee_nest_destroyed", "item_durability_changed", skip=("inventory_changed",))
    p.begin("setblock 2 -60 -2 sculk_sensor")
    p.both(lambda b: b.send(43, b"\x20"))
    p.wait(3)
    # (Sneaking feet make no steps, but they do land.)
    for y in (-59.6, -59.3, -59.5, -59.8, -60.0):
        p.both(lambda b: b.move(0.5, y, -3.5, y == -60.0))
        p.wait(2)
    p.end("sneaking by a sensor", "avoid_vibration")
    p.both(lambda b: b.send(43, b"\0"))
    p.begin("summon pig 0.5 -60 0.5 {NoAI:1b,Tags:[it]}")
    p.hold("fishing_rod")
    p.stand(0.5, -60.0, -3.5, 0.0, 16.0)
    p.do(f"advancement revoke {NAME} everything")
    p.use(0.0, 16.0)
    p.wait(20)
    p.use(0.0, 16.0)
    p.end("a pig on the hook", "fishing_rod_hooked", "item_durability_changed")
    p.begin("summon pillager 1.5 -60 -1.5 {NoAI:1b,Tags:[it],PatrolLeader:1b,equipment:{head:{id:white_banner,count:1,components:{banner_patterns:[]}}}}")
    p.do(f"damage @e[tag=it,limit=1] 100 player_attack by {NAME}")
    p.end("a captain killed", "player_killed_entity")
    p.begin()
    p.hold("diamond_pickaxe[damage=100]")
    p.do("setblock 2 -60 -2 stone")
    p.dig(2, -60, -2)
    p.end("a tool worn", "item_durability_changed")


@scene("spear_mobs")
def spears(p):
    # (Two steps in a tick's time: one without a step has no speed. What the spear touches slowly is
    # safe from it for a while, so they are out of its reach at first.)
    p.begin(*(f"summon pig 0.5 -60 {z} {{NoAI:1b,Tags:[it]}}" for z in (1.5, 2.1, 2.7)), stand=(0.5, -60.0, -7.5))
    p.hold("diamond_spear")
    p.wait(3)
    p.use(0.0, 15.0)
    p.wait(12)
    for i in range(26):
        p.both(lambda b: b.move(0.5, -60.0, -7.5 + (i + 1) * 0.28))
        time.sleep(0.025)
    where = ("distance", "x", "y", "z", "health")
    p.end("a charge with a spear", "spear_mobs", "player_hurt_entity", but=("damage: ", *(f"{w}: {c}" for w in ("entity", "player") for c in where)))


@scene("slide_down_block")
def slides(p):
    p.begin(*(f"setblock 0 {y} -2 honey_block" for y in range(-60, -50)))
    p.stand(0.5, -51.5, -2.2376, ground=False)
    p.do(f"advancement revoke {NAME} everything")
    for i in range(110):
        p.both(lambda b: b.move(0.5, -51.5 - 0.05 * (i + 1), -2.2376, False))
        p.wait(1)
    # (Told once a second, wherever the player is by then.)
    p.end("down a wall of honey", "slide_down_block", but=("player: y", "player: distance", "player: fell"))


@scene("used_ender_eye")
def eyes(p):
    p.begin()
    p.hold("ender_eye 3")
    p.use()
    p.end("an eye of ender", "used_ender_eye", wait=20)


@scene("thrown_item_picked_up_by_player", "allay_drop_item_on_block")
def returned(p):
    p.begin("summon pig 0.5 -60 2.5 {NoAI:1b,Tags:[it],UUID:[I;11,22,33,44]}")
    p.do("summon item 0.5 -60 -3.5 {Item:{id:stick,count:2},Thrower:[I;11,22,33,44]}", "summon item 0.5 -60 -3.5 {Item:{id:stone,count:2},Thrower:[I;11,22,33,45]}")
    p.end("sticks a pig threw", "thrown_item_picked_up_by_player", "inventory_changed", wait=30)
    p.begin("setblock 2 -60 -1 note_block")
    p.hold("stick")
    p.do("summon allay 0.5 -60 -1.5 {Tags:[it]}")
    p.wait(3)
    p.use_entity()
    p.wait(5)
    p.use_on(2, -60, -1)
    p.do("summon item 0.5 -60 0.5 {Item:{id:stick,count:2}}")
    p.end("a stick for a note block", "allay_drop_item_on_block", "player_interacted_with_entity", wait=200, skip=("inventory_changed",), but=("player: targeted",))


@scene("voluntary_exile", "hero_of_the_village")
def raids(p):
    # (Whose arrow hits, and what the thankful villagers throw, is chance. Four and a half minutes.)
    beds = [c for x in (4, 6, 8) for c in (f"setblock {x} -60 4 white_bed[facing=south,part=foot]", f"setblock {x} -60 5 white_bed[facing=south,part=head]", f"setblock {x} -60 7 lectern", f"summon villager {x}.5 -60 6.5 {{Invulnerable:1b}}")]
    p.begin("difficulty easy", "time set 1000", *beds)
    p.wait(200)
    p.do(f"effect give {NAME} resistance 1000 4 true", f"effect give {NAME} bad_omen 1000 0")
    p.wait(700)
    p.end("a raid begins", "voluntary_exile", "effects_changed", but=("player: health",), skip=("entity_hurt_player",))
    for i in range(80):
        p.do(f"execute as @e[type=#minecraft:raiders] run damage @s 1000 player_attack by {NAME}")
        p.wait(20)
    p.end("a raid is won", "hero_of_the_village", skip=("player_killed_entity", "player_hurt_entity", "entity_hurt_player", "thrown_item_picked_up_by_player", "inventory_changed", "killed_by_arrow", "effects_changed"), but=("player: health",))
    p.do("difficulty normal", f"effect clear {NAME}")


@scene("channeled_lightning")
def seldom(p):
    p.do("weather thunder")
    for name, more in (("lightning called", []), ("lightning called on two", ["summon cow 1.7 -60 3.5 {NoAI:1b,Tags:[other]}"])):
        if only(name):
            p.begin("summon pig 0.5 -60 3.5 {NoAI:1b,Tags:[it],Health:100f,attributes:[{id:max_health,base:100}]}", *more)
            p.hold("trident[enchantments={channeling:1}]")
            p.stand(0.5, -60.0, -3.5, 0.0, 8.0)
            p.do(f"advancement revoke {NAME} everything")
            p.use(0.0, 8.0)
            p.wait(14)
            p.release()
            p.end(name, "channeled_lightning", "lightning_strike", "player_hurt_entity", wait=50, light=False, skip=("inventory_changed", "using_item"), but=("damage: ", "entity: fell"))
    p.do("weather clear", "fill -4 -60 -1 6 -58 8 air")
    p.begin()
    p.hold("stick 3")
    p.stand(0.5, -60.0, -3.5, 0.0, 90.0)
    p.do(f"advancement revoke {NAME} everything")
    p.both(lambda b: b.drop_one())
    p.end("own thing picked up", "thrown_item_picked_up_by_player", wait=60)
    p.begin("summon pig 3.5 -60 0.5 {NoAI:1b,Tags:[it],UUID:[I;1,2,3,4]}")
    p.do("summon item 0.5 -60 -3.5 {Item:{id:apple,count:3},Thrower:[I;1,2,3,4]}")
    p.end("a pig's thing picked up", "thrown_item_picked_up_by_player", "inventory_changed", wait=15)
    who = [struct.unpack(">i", uuid.UUID(WHO).bytes[i:i + 4])[0] for i in range(0, 16, 4)]
    liked = f"liked_player:{{value:[I;{','.join(map(str, who))}]}}"
    for name, block, more in (("an allay at a note block", "note_block", ",liked_noteblock:{value:{dimension:overworld,pos:[I;2,-60,0]}},liked_noteblock_cooldown_ticks:{value:600}"), ("an allay with a stick", "stone", "")):
        if only(name):
            p.begin(f"setblock 2 -60 0 {block}")
            p.do(f"summon allay 1.5 -59 -1.5 {{Tags:[it],Inventory:[{{id:stick,count:1}}],Brain:{{memories:{{{liked}{more}}}}}}}")
            # (Where it flies meanwhile is chance.)
            p.end(name, "allay_drop_item_on_block", wait=80, skip=("inventory_changed",), light=False)
    p.do("setblock 2 -60 0 air")


def main():
    if len(sys.argv) > 3 and sys.argv[1] == "pack":
        return pack(sys.argv[2:4])
    if len(sys.argv) < 7:
        sys.exit(__doc__)
    p = Triggers(sys.argv[1:7])
    p.do("gamerule spawn_mobs false", "gamerule mob_drops false", "gamerule immediate_respawn true", "gamerule keep_inventory true", "gamerule random_tick_speed 0", "gamerule mob_griefing true", "gamerule advance_time false", "gamerule advance_weather false", "weather clear", "difficulty normal", "scoreboard objectives add points dummy", "gamerule natural_health_regeneration false")
    p.wait(10)
    for name in sys.argv[7:] or SCENES:
        t = time.time()
        SCENES[name][0](p)
        print(f"-- {name}: {time.time() - t:.0f} s", flush=True)
    print(f"{p.scenes} scenes, {p.bad} differ")
    if len(sys.argv) == 7 and "ONLY" not in os.environ:
        print("never fired:", *(t for t in list(FIELDS) + PLAIN if t not in p.fired))


if __name__ == "__main__":
    main()
