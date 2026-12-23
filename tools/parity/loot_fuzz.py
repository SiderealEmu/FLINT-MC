#!/usr/bin/env python3
"""Random loot tables: do Flint and vanilla roll the same from them?

    loot_fuzz.py <vanilla rcon port> <vanilla world folder> <flint rcon port> <flint world folder>
                 [-n TABLES] [-s SEED] [-r ROLLS] [-m HOW MANY TO PRINT] [-k chest,fish,mine,kill] [-v]

Both servers run flat worlds of the same seed with RCON (password "parity"). A data pack with
random tables goes into both worlds: pools of random entries (nested tables, tags, groups,
sequences, alternatives), with conditions, numbers and item modifiers that are full of chance.
Every table has a random sequence of its own, so the same draws in the same order give the same
items: one draw too many or too few, or another formula, shows at once. Each is rolled as a
chest, with a tool as fishing does, for a block that is mined, and for a mob that is killed.
(Vanilla asks for the levels of `set_enchantments` in an order that differs from run to run, so
only one of them is left to chance.)
"""

import argparse
import json
import pathlib
import random
import re
import shutil
import sys
import time

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from vanilla_run import Rcon  # noqa: E402

ITEMS = """stone dirt stick diamond_sword iron_pickaxe bow crossbow trident mace fishing_rod shears book enchanted_book leather_helmet diamond_chestplate
elytra shield potion splash_potion tipped_arrow arrow iron_ingot raw_iron cobblestone sand beef potato apple golden_apple ender_pearl egg bundle white_shulker_box chest
goat_horn suspicious_stew firework_rocket firework_star ominous_bottle written_book writable_book red_banner player_head filled_map compass clock music_disc_cat
netherite_axe wooden_hoe carrot_on_a_stick wolf_armor leather_boots turtle_helmet decorated_pot wheat_seeds spider_eye oak_log""".split()
TAGS = "planks coals swords arrows wool small_flowers chest_armor stone_tool_materials banners".split()
SMELTS = "raw_iron sand beef potato oak_log cobblestone wet_sponge stick".split()
ENCHANTS = "sharpness smite unbreaking mending fortune silk_touch looting efficiency protection thorns power infinity channeling loyalty riptide binding_curse density wind_burst piercing multishot respiration lure".split()
ENCHANT_TAGS = "on_random_loot in_enchanting_table curse treasure on_mob_spawn_equipment non_treasure tradeable".split()
# Blocks that are mined, some with something in them. Each stands for one random table.
FULL = """chest[facing=west]{CustomName:"box",Items:[{id:apple,count:3,Slot:2b},{id:diamond_sword,Slot:5b,components:{damage:7}},{id:dirt,count:64,Slot:20b}]}
barrel[facing=up]{Items:[{id:bundle,Slot:0b,components:{bundle_contents:[{id:stick,count:4}]}},{id:apple,count:1,Slot:9b}]}
white_shulker_box[facing=down]{CustomName:{text:"s",color:"blue"},Items:[{id:egg,count:16,Slot:0b},{id:book,count:2,Slot:26b}]}
decorated_pot[facing=east]{sherds:{back:{id:angler_pottery_sherd},left:{id:brick},front:{id:heart_pottery_sherd}},item:{id:emerald,count:9}}
red_banner[rotation=5]{patterns:[{pattern:creeper,color:lime}],CustomName:"flag"}
furnace[lit=true]{Items:[{id:coal,count:8,Slot:1b}],lit_time_remaining:100s,CustomName:"hot"}
dispenser[facing=south,triggered=true]{Items:[{id:arrow,count:5,Slot:4b}]}
lectern[has_book=true,facing=north]{Book:{id:written_book,components:{written_book_content:{title:"t",author:"a",pages:["1","2"]}}},Page:1}
brewing_stand[has_bottle_1=true]{Items:[{id:potion,Slot:1b,components:{potion_contents:{potion:swiftness}}}]}
player_head[rotation=3]{profile:"Steve",custom_name:"me"}
hopper[facing=down]{Items:[{id:hopper,count:2,Slot:0b}],TransferCooldown:1000}
oak_stairs[facing=east,half=top,shape=inner_left] wheat[age=3] redstone_ore[lit=true] snow[layers=4] candle[candles=3,lit=true] oak_log[axis=x] cake[bites=2]
potatoes[age=7] oak_leaves[persistent=true] stone_slab[type=double] repeater[delay=3] pink_petals[flower_amount=2] sea_pickle[pickles=3,waterlogged=false]""".split()
EMPTY = "barrel chest shulker_box decorated_pot white_banner beehive smoker oak_sign[rotation=3] chiseled_bookshelf campfire oak_shelf skeleton_skull beacon enchanting_table spawner jukebox crafter bee_nest{bees:[{entity_data:{id:bee},min_ticks_in_hive:600,ticks_in_hive:1}]} spruce_hanging_sign{is_waxed:1b,front_text:{messages:[a,b,"",""]}} oak_wall_sign[facing=west]{back_text:{color:red,messages:["","","",""]}}".split()
COLOURS = "white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black".split()
MINED = FULL + EMPTY + "gold_block iron_block lapis_block bricks obsidian bookshelf sponge melon".split() + [c + k for k in ("_wool", "_concrete", "_terracotta", "_stained_glass") for c in COLOURS]
STATES = {"age": ["3", "7", {"min": "2"}], "facing": ["east", "west", "down"], "lit": ["true", "false"], "half": ["top"], "layers": ["4", {"max": "3"}]}
TOOLS = ["air", "stick", "iron_pickaxe", "diamond_pickaxe[enchantments={fortune:3}]", "shears", "fishing_rod[enchantments={luck_of_the_sea:2,lure:1}]", "diamond_axe[enchantments={silk_touch:1},damage=100]"]


class Tables:
    def __init__(self, rng, kind):
        self.r, self.kind = rng, kind
        self.block = rng.choice(MINED) if kind == "mine" else None

    def pick(self, *options):
        return self.r.choice(options)

    def some(self, options, least, most):
        return self.r.sample(options, min(self.r.randint(least, most), len(options)))

    # ---- numbers ----

    def whole(self, low, high, deep=2):
        """A number in about these limits."""
        r = self.r
        a, b = sorted((r.randint(low, high), r.randint(low, high)))
        way = r.random()
        if way < 0.3 or deep == 0:
            return a
        if way < 0.65:
            return {"type": "uniform", "min": a, "max": b}
        if way < 0.75:
            return {"type": "binomial", "n": max(0, b), "p": round(r.random(), 2)}
        part = lambda: self.whole(low, high, deep - 1)  # noqa: E731
        return self.pick(
            lambda: {"type": "add", "inputs": [part(), part()]},
            lambda: {"type": "max", "inputs": [part(), part()]},
            lambda: {"type": "min", "inputs": [part(), part(), part()]},
            lambda: {"type": "sub", "left": part(), "right": part()},
            lambda: {"type": "mul", "inputs": [part(), self.pick(1, 2)]},
            lambda: {"type": self.pick("floor_mod", "mod", "div", "floor_div"), "left": part(), "right": self.pick(r.randint(2, 7), r.randint(-4, 4))},
            lambda: {"type": "pow", "base": part(), "exponent": r.randint(-1, 3)},
            lambda: {"type": "avg", "inputs": [part() for _ in range(r.randint(1, 3))]},
            lambda: {"type": "negate", "input": {"type": "negate", "input": part()}},
            lambda: {"type": "constant", "value": a},
            lambda: self.stored(part),
            lambda: {"type": "score", "target": self.pick("this", {"type": "context", "target": "this"}, {"type": "fixed", "name": self.pick("#x", "#y")}), "score": "lf", **({"fallback": part()} if r.random() < 0.6 else {})},
            lambda: {"type": "from_float", "input": self.broken(low, high, deep - 1)},
            lambda: {"type": "abs", "input": part()},
            lambda: {"type": "weighted_list", "distribution": [{"data": part(), "weight": r.randint(1, 5)} for _ in range(r.randint(1, 4))]},
            lambda: {"type": "conditional", "condition": self.condition(1), "on_true": part(), "on_false": part()},
            lambda: {"type": "number_dispatcher", "cases": [{"condition": self.condition(0), "value": part()} for _ in range(r.randint(1, 3))], "default": part()},
        )()

    def broken(self, low, high, deep=2):
        r = self.r
        a, b = sorted((round(r.uniform(low, high), 2), round(r.uniform(low, high), 2)))
        way = r.random()
        if way < 0.3 or deep == 0:
            return a
        if way < 0.7:
            return {"type": "uniform", "min": a, "max": b}
        part = lambda: self.broken(low, high, deep - 1)  # noqa: E731
        return self.pick(
            lambda: {"type": "add", "inputs": [part(), part()]},
            lambda: {"type": "avg", "inputs": [part(), part(), part()]},
            lambda: {"type": "from_int", "input": self.whole(int(low), max(int(low), int(high)), deep - 1)},
            lambda: {"type": "sqrt", "input": {"type": "abs", "input": part()}},
            lambda: {"type": self.pick("floor", "ceil", "round", "truncate", "sin", "cos", "abs", "negate", "sqrt"), "input": part()},
            lambda: {"type": self.pick("div", "mod"), "left": part(), "right": self.pick(part(), 0, 0.3)},
            lambda: {"type": "pow", "base": part(), "exponent": part()},
            lambda: {"type": self.pick("length", "min", "max"), "inputs": [part() for _ in range(r.randint(1, 3))]},
            lambda: self.stored(part),
            lambda: {"type": "mul", "inputs": [part(), part()]},
            lambda: {"type": "weighted_list", "distribution": [{"data": part(), "weight": r.randint(1, 5)} for _ in range(r.randint(1, 3))]},
            lambda: {"type": "conditional", "condition": self.condition(0), "on_true": part(), "on_false": part()},
        )()

    def stored(self, part):
        """A number out of a storage, which may not be there."""
        return {"type": "storage", "storage": "lootfuzz:s", "path": self.pick("n", "f", "l[1]", "o.n", "none", "text"), **({"fallback": part()} if self.r.random() < 0.6 else {})}

    # ---- conditions ----

    def condition(self, deep=2):
        r = self.r
        plain = [
            lambda: {"type": "random_chance", "chance": self.broken(0, 1, 1)},
            lambda: {"type": "random_chance", "chance": round(r.random(), 2)},
            lambda: {"type": "int_value_check", "value": self.whole(0, 5, 1), "test": {"min": r.randint(0, 3), "max": self.whole(3, 6, 1)}},
            lambda: {"type": "float_value_check", "value": self.broken(0, 1, 1), "test": {"max": round(r.random(), 2)}},
            lambda: {"type": "location_check", "predicate": {"dimension": self.pick("overworld", "the_nether")}},
            lambda: {"type": "entity_properties", "entity": "this", "predicate": {"minecraft:entity_type": self.pick("pig", "cow")}},
            lambda: {"type": "entity_properties", "entity": "this", "predicate": self.pick({"nbt": {"NoAI": True}}, {"nbt": {"Health": 10}}, {"nbt": "{Health:10f}"}, {"equipment": {"mainhand": {"items": "minecraft:iron_sword"}}})},
            lambda: {"type": "entity_scores", "entity": "this", "scores": {self.pick("lf", "lf", "none"): self.pick(4, {"min": self.whole(0, 6, 1)}, {"max": self.whole(0, 6, 1)})}},
            lambda: {"type": "weather_check", **self.pick({"raining": False}, {"thundering": True}, {})},
            lambda: {"type": "time_check", "clock": "overworld", "period": 24000, "value": {"min": 0, "max": self.whole(24000, 24010, 1)}},
            lambda: {"type": "environment_attribute_check", "attribute": "gameplay/water_evaporates", "value": self.pick(True, False)},
        ]
        if self.kind in ("fish", "mine"):
            plain += [
                lambda: {"type": "table_bonus", "enchantment": self.pick("fortune", "luck_of_the_sea"), "chances": [round(r.random(), 2) for _ in range(r.randint(1, 5))]},
                lambda: {"type": "match_tool", "predicate": self.pick({"items": "minecraft:shears"}, {"items": "#minecraft:pickaxes"}, {"predicates": {"enchantments": [{"enchantments": "silk_touch", "levels": {"min": 1}}]}})},
            ]
        if self.kind == "mine":
            name, kept = self.block_id(), [k for k in STATES if k + "=" in self.block]
            plain += [
                lambda: {"type": "survives_explosion"},
                lambda: {"type": "match_block", "blocks": self.pick(name, name, "stone", [name, "dirt"]), **({"state": {k: self.pick(*STATES[k]) for k in kept}} if kept and r.random() < 0.7 else {})},
                lambda: {"type": "match_block", "nbt": self.pick("{Items:[{id:'minecraft:apple'}]}", {"Page": 1}, {"CustomName": "box"})},
            ]
        if self.kind == "kill":
            plain += [
                lambda: {"type": "killed_by_player"},
                lambda: {"type": "damage_source_properties", "predicate": self.pick({}, {"tags": [{"id": "#minecraft:bypasses_invulnerability", "expected": True}]}, {"is_direct": False})},
                lambda: {"type": "random_chance_with_enchanted_bonus", "unenchanted_chance": round(r.random(), 2), "enchanted_chance": {"type": "linear", "base": 0.5, "per_level_above_first": 0.1}, "enchantment": "looting"},
            ]
        if deep and r.random() < 0.35:
            return self.pick(
                lambda: {"type": "any_of", "terms": [self.condition(deep - 1) for _ in range(r.randint(0, 3))]},
                lambda: {"type": "all_of", "terms": [self.condition(deep - 1) for _ in range(r.randint(0, 3))]},
                lambda: {"type": "inverted", "term": self.condition(deep - 1)},
            )()
        return r.choice(plain)()

    def block_id(self):
        return "minecraft:" + re.split(r"[\[{]", self.block)[0]

    # ---- what happens to an item ----

    def enchantments(self):
        return self.pick(lambda: "#minecraft:" + self.pick(*ENCHANT_TAGS), lambda: self.some(ENCHANTS, 1, 6))()

    def modifier(self, deep=2):
        r = self.r
        options = [
            ("set_count", lambda: {"count": self.whole(-1, 20), **({"add": True} if r.random() < 0.3 else {})}),
            ("set_count", lambda: {"count": self.whole(1, 100)}),
            ("limit_count", lambda: {"limit": self.pick({"max": self.whole(1, 10, 1)}, {"min": self.whole(1, 5, 1), "max": 20})}),
            ("enchant_with_levels", lambda: {"levels": self.whole(1, 40), "options": self.enchantments(), **({"include_additional_cost_component": True} if r.random() < 0.2 else {})}),
            ("enchant_randomly", lambda: {"options": self.enchantments(), **({"only_compatible": False} if r.random() < 0.4 else {}), **({"include_additional_cost_component": True} if r.random() < 0.2 else {})}),
            ("set_enchantments", lambda: {"enchantments": {e: r.randint(0, 5) if n else self.whole(0, 5, 1) for n, e in enumerate(self.some(ENCHANTS, 1, 3))}, **({"add": True} if r.random() < 0.4 else {})}),
            ("set_damage", lambda: {"damage": self.broken(-0.2, 1.2), **({"add": True} if r.random() < 0.3 else {})}),
            ("set_attributes", lambda: {"modifiers": [{"id": self.pick("a:b", "c"), "attribute": self.pick("luck", "armor", "max_health"), "operation": self.pick("add_value", "add_multiplied_base"), "amount": self.broken(-2, 5), "slot": self.pick("mainhand", ["head", "feet"], ["any", "mainhand", "body"])} for _ in range(r.randint(1, 3))], **({"replace": False} if r.random() < 0.5 else {})}),
            ("set_stew_effect", lambda: {"effects": [{"type": e, "duration": self.whole(1, 12)} for e in self.some("speed night_vision blindness saturation jump_boost poison instant_health".split(), 0, 5)]}),
            ("set_instrument", lambda: {"options": self.pick("#minecraft:regular_goat_horns", "#minecraft:screaming_goat_horns", "#minecraft:goat_horns", "ponder_goat_horn")}),
            ("set_ominous_bottle_amplifier", lambda: {"amplifier": self.whole(0, 5)}),
            ("set_potion", lambda: {"id": self.pick("swiftness", "long_poison", "awkward")}),
            ("set_random_potion", lambda: self.pick({}, {"options": "#minecraft:tradeable"}, {"options": ["healing", "strong_healing", "leaping", "water"]})),
            ("set_random_dyes", lambda: {"number_of_dyes": self.whole(0, 5)}),
            ("furnace_smelt", lambda: {}),
            ("set_name", lambda: {"name": self.pick("n", {"text": "m", "color": "red"}), **({"target": "item_name"} if r.random() < 0.3 else {})}),
            ("set_lore", lambda: {"lore": ["a", {"text": "b"}][: r.randint(1, 2)], "mode": self.pick("append", "replace_all")}),
            ("set_custom_model_data", lambda: {"floats": {"values": [self.broken(0, 9) for _ in range(r.randint(1, 3))], "mode": "append"}, "colors": {"values": [self.pick(255, [1.0, 0.5, 0.0])], "mode": "replace_all"}}),
            ("set_components", lambda: {"components": self.pick({"max_stack_size": r.randint(1, 99)}, {"rarity": "epic"}, {"!damage": {}, "!max_damage": {}}, {"dyed_color": 255})}),
            ("set_custom_data", lambda: {"tag": self.pick({"a": 1}, {"b": {"c": [1, 2]}})}),
            ("set_item", lambda: {"item": self.pick(*ITEMS)}),
            ("set_fireworks", lambda: {"flight_duration": r.randint(0, 3), "explosions": {"values": [{"shape": "star", "colors": [255]}], "mode": "append"}}),
            ("set_banner_pattern", lambda: {"patterns": [{"pattern": "creeper", "color": "red"}], "append": r.random() < 0.5}),
            ("set_loot_table", lambda: {"loot_table_id": "chests/igloo_chest", **({"seed": 5} if r.random() < 0.5 else {})}),
            ("toggle_tooltips", lambda: {"toggles": {"enchantments": False}}),
            ("discard", lambda: {}),
            ("copy_name", lambda: {"source": self.pick("this", *self.of_block())}),
            ("copy_custom_data", lambda: {"source": self.pick("this", {"type": "storage", "source": "lootfuzz:s"}, {"type": "context", "target": "this"}, *self.of_block()), "ops": [{"source": self.pick("n", "l", "l[]", "o", "Tags", "Items", "none", "{}"), "target": self.pick("a", "b.c", "b.l", "{}", "x[0]"), "op": self.pick("replace", "append", "merge")} for _ in range(r.randint(1, 4))]}),
            ("set_book_cover", lambda: self.pick({"title": "T"}, {"author": "Me", "generation": 2}, {"title": {"raw": "T", "filtered": "F"}, "generation": 0})),
            ("set_written_book_pages", lambda: {"pages": ["p1", {"text": "p2", "color": "red"}][: r.randint(1, 2)], **self.onto(3)}),
            ("set_writable_book_pages", lambda: {"pages": ["w1", "w2", "w3"][: r.randint(1, 3)], **self.onto(3)}),
            ("set_firework_explosion", lambda: self.pick({"shape": "burst"}, {"colors": [1, 2], "trail": True}, {"fade_colors": [5], "twinkle": True}, {})),
            ("set_lore", lambda: {"lore": ["c", "d"], **self.onto(2)}),
            ("set_custom_data", lambda: {"tag": self.pick({"a": 1000, "b": 70000, "c": 5000000000, "d": 0.1, "e": 1.5, "f": True, "g": [1, 300], "h": [], "i": -129}, "{a:1,b:[I;1,2],c:1.0}")}),
        ]
        if self.kind in ("fish", "mine"):
            options += [("apply_bonus", lambda: {"enchantment": "fortune", **self.pick({"formula": "ore_drops"}, {"formula": "uniform_bonus_count", "parameters": {"bonusMultiplier": r.randint(1, 3)}}, {"formula": "binomial_with_bonus_count", "parameters": {"extra": r.randint(0, 3), "probability": round(r.random(), 2)}})})] * 3
        if self.kind in ("fish", "mine"):
            options.append(("copy_components", lambda: self.copied("tool")))
        if self.kind == "mine":
            options += [
                ("explosion_decay", lambda: {}),
                *[("copy_components", lambda: self.copied("block_entity"))] * (4 if self.block in FULL + EMPTY else 1),
                ("copy_state", lambda: {"block": self.block_id(), "properties": self.held() or ["waterlogged"][:0]}),
            ]
        if self.kind == "kill":
            options += [("enchanted_count_increase", lambda: {"enchantment": "looting", "count": self.broken(0, 2), **({"limit": r.randint(1, 5)} if r.random() < 0.5 else {})})] * 2
        if deep:
            options += [
                ("sequence", lambda: {"functions": [self.modifier(deep - 1) for _ in range(r.randint(0, 3))]}),
                ("filtered", lambda: {"item_filter": self.pick({"items": "#minecraft:swords"}, {"count": {"min": r.randint(1, 5)}}), "on_pass": self.modifier(deep - 1), "on_fail": self.modifier(deep - 1)}),
                ("set_contents", lambda: {"component": self.pick("container", "bundle_contents", "charged_projectiles"), "entries": [self.entry(deep - 1) for _ in range(r.randint(1, 3))]}),
                ("modify_contents", lambda: {"component": self.pick("container", "bundle_contents"), "modifier": self.modifier(deep - 1)}),
            ]
        name, more = r.choice(options)
        out = {"type": name, **more()}
        if r.random() < 0.25:
            out["condition"] = self.condition()
        return out

    def of_block(self):
        return ["block_entity"] if self.kind == "mine" else []

    def held(self):
        """The properties of the block that is mined."""
        found = re.findall(r"([a-z_0-9]+)=", self.block.split("{")[0])
        return self.some(found, 1, 3) if found else []

    def copied(self, source):
        some = lambda: self.some("custom_name damage enchantments container max_damage profile banner_patterns pot_decorations repair_cost rarity bees sign_text_front sign_text_back waxed lock container_loot note_block_sound".split(), 1, 4)  # noqa: E731
        return {"source": source, **self.pick({}, {"include": some()}, {"exclude": some()}, {"include": some(), "exclude": some()})}

    def onto(self, most):
        r = self.r
        return self.pick(
            lambda: {"mode": "append"},
            lambda: {"mode": "replace_all"},
            lambda: {"mode": "insert", **({"offset": r.randint(0, most)} if r.random() < 0.7 else {})},
            lambda: {"mode": "replace_section", **({"offset": r.randint(0, most)} if r.random() < 0.7 else {}), **({"size": r.randint(0, most)} if r.random() < 0.5 else {})},
        )()

    def slots(self, deep=2):
        r = self.r
        if deep and r.random() < 0.5:
            inner = self.slots(deep - 1)
            return self.pick(
                {"type": "filtered", "slot_source": inner, "item_filter": self.pick({"items": "apple"}, {"count": {"min": 2}})},
                {"type": "limit_slots", "slot_source": inner, "limit": r.randint(1, 3)},
                {"type": "contents", "slot_source": inner, "component": self.pick("bundle_contents", "container")},
                {"type": "group", "terms": [inner, self.slots(0)]},
            )
        return {"type": "slot_range", "source": self.pick("this", *self.of_block() * 3), "slots": self.pick("weapon.mainhand", "armor.*", "container.*", "container.*", "container.2")}

    # ---- what there is to choose from ----

    def entry(self, deep=2):
        r = self.r
        way = r.random()
        if way < 0.62 or deep == 0:
            out = {"type": "item", "name": "minecraft:" + r.choice(ITEMS + SMELTS)}
        elif way < 0.66:
            out = {"type": "empty"}
        elif way < 0.69:
            out = {"type": "slots", "slot_source": self.slots()}
        elif way < 0.71 and self.kind == "mine":
            out = {"type": "dynamic", "name": self.pick("sherds", "contents")}
        elif way < 0.78:
            out = {"type": "tag", "items": "#minecraft:" + r.choice(TAGS), **({"expand": True} if r.random() < 0.6 else {})}
        elif way < 0.86:
            out = {"type": "loot_table", "value": self.table(deep - 1) if r.random() < 0.6 else r.choice(["minecraft:chests/igloo_chest", "minecraft:chests/simple_dungeon", "minecraft:gameplay/cat_morning_gift", "minecraft:archaeology/desert_well"])}
        else:
            out = {"type": self.pick("alternatives", "group", "sequence"), "children": [self.entry(deep - 1) for _ in range(r.randint(1, 4))]}
            if r.random() < 0.3:
                out["condition"] = self.condition()
            return out
        if r.random() < 0.5:
            out["weight"] = r.randint(0, 8)
        if r.random() < 0.2:
            out["quality"] = r.randint(-2, 3)
        if r.random() < 0.6:
            out["modifier"] = self.modifier(deep) if r.random() < 0.5 else [self.modifier(deep) for _ in range(r.randint(1, 4))]
        if r.random() < 0.3:
            out["condition"] = self.condition()
        return out

    def table(self, deep=2):
        r = self.r
        pools = []
        for _ in range(r.choice([1, 1, 1, 2, 3])):
            p = {"rolls": self.whole(1, 4), "entries": [self.entry(deep) for _ in range(r.choice([1, 2, 3, 5]))]}
            if r.random() < 0.2:
                p["bonus_rolls"] = self.broken(0, 2, 1)
            if r.random() < 0.3:
                p["condition"] = self.condition()
            if r.random() < 0.25:
                p["modifier"] = self.modifier(deep)
            pools.append(p)
        out = {"pools": pools}
        if r.random() < 0.2:
            out["modifier"] = self.modifier(deep)
        return out


def in_order(said):
    """The same with the entries of every object sorted: vanilla writes enchantments in the
    order of a hash map."""
    at = 0

    def value():
        nonlocal at
        c = said[at]
        if c in "{[":
            at, parts, end = at + 1, [], "]" if c == "[" else "}"
            while said[at] != end:
                parts.append(value())
                while said[at] in ", ":
                    at += 1
            at += 1
            return c + ", ".join(sorted(parts) if c == "{" else parts) + end
        start = at
        while said[at] not in ",]}":
            if said[at] in "\"'":
                quote, at = said[at], at + 1
                while said[at] != quote:
                    at += 2 if said[at] == "\\" else 1
            elif said[at] in "{[":
                return said[start:at] + value()
            at += 1
        return said[start:at]

    return value() if said[:1] in ("{", "[") else said


def stacks(said):
    """The stacks in what `/data get` said of a list, one by one."""
    out, deep, start = [], 0, 0
    if not said.startswith("["):
        return [said]
    for i, c in enumerate(said):
        if c in "{[":
            deep += 1
            if deep == 2:
                start = i
        elif c in "}]":
            deep -= 1
            if deep == 1:
                out.append(said[start:i + 1])
    return out


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("vanilla", type=int)
    p.add_argument("vanilla_world")
    p.add_argument("flint", type=int)
    p.add_argument("flint_world")
    p.add_argument("-n", type=int, default=400)
    p.add_argument("-s", type=int, default=1)
    p.add_argument("-r", type=int, default=3)
    p.add_argument("-m", type=int, default=8)
    p.add_argument("-k", default="chest,fish,mine,kill")
    p.add_argument("-o", type=int, default=-1, help="only this table")
    p.add_argument("-v", action="store_true")
    a = p.parse_args()
    kinds = a.k.split(",")
    tables, free = [], random.Random(a.s).sample(MINED, len(MINED))
    for i in range(a.n):
        kind = kinds[i % len(kinds)]
        maker = Tables(random.Random(f"{a.s} {i}"), kind)
        if kind == "mine":
            maker.block = free.pop() if free else "stone"
        tables.append((maker.block, kind, {**maker.table(), "random_sequence": f"lootfuzz:t{i}"}))
    pack = {"pack": {"description": "loot_fuzz.py", "min_format": 100, "max_format": 9999}}
    for world in (a.vanilla_world, a.flint_world):
        d = pathlib.Path(world) / "datapacks" / "lootfuzz"
        if d.exists():
            shutil.rmtree(d)
        f = d / "data" / "lootfuzz" / "loot_table"
        f.mkdir(parents=True)
        (d / "pack.mcmeta").write_text(json.dumps(pack))
        blocks = d / "data" / "minecraft" / "loot_table" / "blocks"
        blocks.mkdir(parents=True)
        for i, (block, _, t) in enumerate(tables):
            (f / f"t{i}.json").write_text(json.dumps(t))
            if block:
                name = re.split(r"[\[{]", block)[0]
                (blocks / f"{name}.json").write_text(json.dumps(t))
    servers = [Rcon(a.vanilla, "parity"), Rcon(a.flint, "parity")]
    for s in servers:
        s.cmd("kill @e[tag=who]")
        s.cmd("reload")
    time.sleep(3)
    for s in servers:
        s.cmd('datapack enable "file/lootfuzz"')
        for c in ("forceload add 0 0", "setblock 0 -50 0 air", "setblock 0 -50 0 chest", "random reset *",
                  "summon pig 3 -50 3 {Tags:[who],UUID:[I;1,2,3,4],NoAI:1b,NoGravity:1b,PersistenceRequired:1b,CustomName:'who',equipment:{mainhand:{id:iron_sword,count:1,components:{damage:9}}},drop_chances:{mainhand:0f}}",
                  "scoreboard objectives add lf dummy", "scoreboard players set #x lf 3", "scoreboard players set @e[tag=who] lf 4", "gamerule random_tick_speed 0",
                  "data merge storage lootfuzz:s {n:5,f:2.5f,l:[1,2,3],o:{n:7b,m:1},text:'t'}"):
            s.cmd(c)
    time.sleep(1)
    differ = something = 0
    for i, (block, kind, t) in enumerate(tables):
        if a.o not in (-1, i):
            continue
        rng = random.Random(i)
        tool = rng.choice(TOOLS)
        way = f"loot lootfuzz:t{i}"
        before = []
        if kind == "fish":
            way = f"fish lootfuzz:t{i} 3 -50 3 {tool}"
        elif kind == "kill":
            before = [f"data merge entity @e[tag=who,limit=1] {{DeathLootTable:'lootfuzz:t{i}'}}"]
            way = "kill @e[tag=who,limit=1]"
        elif kind == "mine":
            before = ["setblock 6 -50 6 air", f"setblock 6 -50 6 {block}"]
            way = f"mine 6 -50 6 {tool}"
        said = []
        for s in servers:
            for c in before:
                s.cmd(c)
            got = []
            for _ in range(a.r):
                s.cmd("data modify block 0 -50 0 Items set value []")
                got.append(s.cmd(f"execute as @e[tag=who] at @s run loot replace block 0 -50 0 container.0 27 {way}"))
                got.append(in_order(re.sub("^.*block data: ", "", s.cmd("data get block 0 -50 0 Items"))))
            said.append(got)
        something += any("Dropped" in g for g in said[0])
        if a.v:
            print(i, kind, said[0])
        if said[0] != said[1]:
            differ += 1
            if differ <= a.m:
                print(f"--- t{i} ({kind}, {block or tool}{', ' + tool if block else ''}) {json.dumps(t)}")
                for v, f in zip(*said):
                    if v != f:
                        v, f = stacks(v), stacks(f)
                        n = next((n for n, (x, y) in enumerate(zip(v, f)) if x != y), min(len(v), len(f)))
                        print(f"  stack {n} of {len(v)} and {len(f)}\n  vanilla: {' '.join(v[n:n + 1])}\n  flint:   {' '.join(f[n:n + 1])}")
                        break
    print(f"{len(tables)} tables ({something} of them gave something), {differ} with another result")
    sys.exit(differ > 0)


if __name__ == "__main__":
    main()
