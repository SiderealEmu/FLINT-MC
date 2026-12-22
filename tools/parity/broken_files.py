#!/usr/bin/env python3
"""Broken advancement and recipe files: does Flint refuse the ones vanilla does, with the same words?

    broken_files.py <vanilla rcon> <vanilla world> <vanilla log> <flint rcon> <flint world> <flint log>

Puts a data pack with some 700 files into both worlds, says `/reload`, and compares what the logs say
of each file; afterwards every file is replaced by one that is right, so that the worlds can be used
on. Flint prints the keys of an object in alphabetical order, which does not count as a difference.
Rcon password `parity`. About a minute.
"""
import json
import os
import re
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from entity_run import Rcon  # noqa: E402

CRIT = {"a": {"trigger": "minecraft:impossible"}}
ADVANCEMENTS = {
    "list": [1],
    "text": "hi",
    "empty": {},
    "nocrit": {"criteria": {}},
    "critlist": {"criteria": []},
    "critnotobj": {"criteria": {"a": 5}},
    "notrigger": {"criteria": {"a": {}}},
    "badtrigger": {"criteria": {"a": {"trigger": "nope"}}},
    "trignum": {"criteria": {"a": {"trigger": 5}}},
    "trigid": {"criteria": {"a": {"trigger": "Bad Id"}}},
    "condlist": {"criteria": {"a": {"trigger": "tick", "conditions": []}}},
    "impcond": {"criteria": {"a": {"trigger": "impossible", "conditions": 5}}},
    "twobad": {"criteria": {"a": {"trigger": "nope"}, "b": {"trigger": "nope2"}}},
    "parent": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "parent": "Bad Id"},
    "parentnum": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "parent": 5},
    "rootback": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "display": {"icon": {"id": "stone"}, "title": "T", "description": "D"}},
    "childback": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "parent": "t:x", "display": {"icon": {"id": "stone"}, "title": "T", "description": "D", "background": "stone"}},
    "noicon": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "parent": "t:x", "display": {"title": "T", "description": "D"}},
    "badicon": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "parent": "t:x", "display": {"icon": {"id": "nothing"}, "title": "T", "description": "D"}},
    "iconstr": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "parent": "t:x", "display": {"icon": "nothing", "title": "T", "description": "D"}},
    "iconcount": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "parent": "t:x", "display": {"icon": {"id": "stone", "count": 0}, "title": "T", "description": "D"}},
    "notitle": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "parent": "t:x", "display": {"icon": "stone", "description": "D"}},
    "badtitle": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "parent": "t:x", "display": {"icon": {"id": "stone"}, "title": 5, "description": "D"}},
    "frame": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "parent": "t:x", "display": {"icon": {"id": "stone"}, "title": "T", "description": "D", "frame": "nope"}},
    "toast": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "parent": "t:x", "display": {"icon": {"id": "stone"}, "title": "T", "description": "D", "show_toast": 1}},
    "hidden": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "parent": "t:x", "display": {"icon": {"id": "stone"}, "title": "T", "description": "D", "hidden": "no"}},
    "back": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "display": {"icon": {"id": "stone"}, "title": "T", "description": "D", "background": "Bad Id"}},
    "disp5": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "display": 5},
    "xp": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "rewards": {"experience": "a"}},
    "xpf": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "rewards": {"experience": 1.5}},
    "loot": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "rewards": {"loot": ["t:none"]}},
    "loottag": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "rewards": {"loot": "#t:none"}},
    "lootinline": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "rewards": {"loot": [{"pools": 5}]}},
    "rec": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "rewards": {"recipes": ["Bad Id"]}},
    "recstr": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "rewards": {"recipes": "stick"}},
    "func": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "rewards": {"function": 5}},
    "rew": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "rewards": []},
    "req": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "requirements": [["b"]]},
    "reqempty": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "requirements": []},
    "reqstr": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "requirements": ["a"]},
    "reqone": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "requirements": [[]]},
    "req5": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "requirements": 5},
    "reqtwo": {"criteria": {"a": {"trigger": "minecraft:impossible"}, "b": {"trigger": "minecraft:impossible"}}, "requirements": [["a"]]},
    "tele": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "sends_telemetry_event": 1},
    "player5": {"criteria": {"a": {"trigger": "tick", "conditions": {"player": 5}}}},
    "playerid": {"criteria": {"a": {"trigger": "tick", "conditions": {"player": "t:none"}}}},
    "playercond": {"criteria": {"a": {"trigger": "tick", "conditions": {"player": {"type": "nope"}}}}},
    "playerold": {"criteria": {"a": {"trigger": "tick", "conditions": {"player": [{"condition": "entity_properties"}]}}}},
    "playerprops": {"criteria": {"a": {"trigger": "tick", "conditions": {"player": {"type": "entity_properties"}}}}},
    "entity": {"criteria": {"a": {"trigger": "player_killed_entity", "conditions": {"entity": {"type": "entity_properties", "entity": "this", "predicate": {"entity_type": "nope"}}}}}},
    "blow": {"criteria": {"a": {"trigger": "player_killed_entity", "conditions": {"killing_blow": {"tags": [{"id": "is_fire"}]}}}}},
    "block": {"criteria": {"a": {"trigger": "enter_block", "conditions": {"blocks": "nope"}}}},
    "blocktag": {"criteria": {"a": {"trigger": "enter_block", "conditions": {"blocks": "#nope"}}}},
    "state": {"criteria": {"a": {"trigger": "enter_block", "conditions": {"blocks": "stone", "state": {"a": 5}}}}},
    "statelist": {"criteria": {"a": {"trigger": "enter_block", "conditions": {"state": []}}}},
    "slots": {"criteria": {"a": {"trigger": "inventory_changed", "conditions": {"slots": {"full": "a"}}}}},
    "slotsb": {"criteria": {"a": {"trigger": "inventory_changed", "conditions": {"slots": {"full": {"min": 5, "max": 3}}}}}},
    "items": {"criteria": {"a": {"trigger": "inventory_changed", "conditions": {"items": {}}}}},
    "item": {"criteria": {"a": {"trigger": "inventory_changed", "conditions": {"items": [{"items": "nope"}]}}}},
    "itemc": {"criteria": {"a": {"trigger": "inventory_changed", "conditions": {"items": [{"count": "a"}]}}}},
    "norec": {"criteria": {"a": {"trigger": "recipe_unlocked", "conditions": {}}}},
    "badrec": {"criteria": {"a": {"trigger": "recipe_unlocked", "conditions": {"recipes": "t:none"}}}},
    "rectag": {"criteria": {"a": {"trigger": "recipe_unlocked", "conditions": {"recipes": "#t:none"}}}},
    "recinline": {"criteria": {"a": {"trigger": "recipe_unlocked", "conditions": {"recipes": [{"type": "nope"}]}}}},
    "ingr": {"criteria": {"a": {"trigger": "recipe_crafted", "conditions": {"recipes": "stick", "ingredients": {}}}}},
    "notable": {"criteria": {"a": {"trigger": "player_generates_container_loot", "conditions": {}}}},
    "badtable": {"criteria": {"a": {"trigger": "player_generates_container_loot", "conditions": {"loot_tables": "t:none"}}}},
    "badtables": {"criteria": {"a": {"trigger": "player_generates_container_loot", "conditions": {"loot_tables": ["t:none", "t:none2"]}}}},
    "level": {"criteria": {"a": {"trigger": "construct_beacon", "conditions": {"level": "a"}}}},
    "levels": {"criteria": {"a": {"trigger": "enchanted_item", "conditions": {"levels": {"min": "a"}}}}},
    "dist": {"criteria": {"a": {"trigger": "used_ender_eye", "conditions": {"distance": {"min": 3.5, "max": 1}}}}},
    "potion": {"criteria": {"a": {"trigger": "brewed_potion", "conditions": {"potion": {"potions": "nope"}}}}},
    "potion5": {"criteria": {"a": {"trigger": "brewed_potion", "conditions": {"potion": 5}}}},
    "dim": {"criteria": {"a": {"trigger": "changed_dimension", "conditions": {"to": "Bad Id"}}}},
    "dimnone": {"criteria": {"a": {"trigger": "changed_dimension", "conditions": {"to": "t:none"}}}},
    "effects": {"criteria": {"a": {"trigger": "effects_changed", "conditions": {"effects": {"nope": {}}}}}},
    "effect": {"criteria": {"a": {"trigger": "effects_changed", "conditions": {"effects": {"speed": {"amplifier": "a"}}}}}},
    "distance": {"criteria": {"a": {"trigger": "levitation", "conditions": {"distance": {"y": "a"}}}}},
    "start": {"criteria": {"a": {"trigger": "fall_from_height", "conditions": {"start_position": {"position": 5}}}}},
    "startb": {"criteria": {"a": {"trigger": "fall_from_height", "conditions": {"start_position": {"biomes": "nope"}}}}},
    "victims": {"criteria": {"a": {"trigger": "channeled_lightning", "conditions": {"victims": {}}}}},
    "count": {"criteria": {"a": {"trigger": "spear_mobs", "conditions": {"count": 0}}}},
    "countf": {"criteria": {"a": {"trigger": "spear_mobs", "conditions": {"count": "a"}}}},
    "damage": {"criteria": {"a": {"trigger": "entity_hurt_player", "conditions": {"damage": {"type": {"tags": [{"id": "#nope", "expected": True}]}}}}}},
    "damageb": {"criteria": {"a": {"trigger": "entity_hurt_player", "conditions": {"damage": {"blocked": 5}}}}},
    "many": {"parent": 5, "display": 5, "criteria": {"a": {"trigger": "tick", "conditions": {"player": 5}}}},
    "partial": {"criteria": {"a": {"trigger": "nope"}, "b": {"trigger": "minecraft:impossible"}}, "requirements": [["a"], ["b"]]},
}
GOOD_ADVANCEMENTS = {
    "okrecinline": {"criteria": {"a": {"trigger": "recipe_unlocked", "conditions": {"recipes": []}}}},
    "oklootstr": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "rewards": {"loot": "chests/simple_dungeon"}},
    "okunknown": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "whatever": 5},
    "okicon": {"criteria": {"a": {"trigger": "minecraft:impossible"}}, "parent": "t:nowhere", "display": {"icon": "stone", "title": "T", "description": "D"}},
    "oktype": {"criteria": {"a": {"trigger": "tick", "conditions": {"whatever": 5}}}},
}

# One recipe of each kind, with every field. (`crafting_special_repairitem` has none, and vanilla fails
# on a second one: "Adding duplicate value".)
CRAFT = {"show_notification": True, "category": "misc", "group": "g"}
COOK = {**CRAFT, "ingredient": "potato", "result": {"id": "baked_potato"}, "experience": 0.35, "cookingtime": 100}
KINDS = {
    "crafting_shaped": {**CRAFT, "key": {"#": "stick", "x": ["stone", "dirt"]}, "pattern": ["# #", "x##"], "result": {"id": "bowl", "count": 2, "components": {"max_stack_size": 5}}},
    "crafting_shapeless": {**CRAFT, "ingredients": ["#planks", ["stick", "stone"]], "result": "bowl"},
    "crafting_dye": {**CRAFT, "target": "stick", "dye": "#dyes", "result": "stick"},
    "crafting_imbue": {**CRAFT, "source": "potion", "material": "arrow", "result": "arrow"},
    "crafting_transmute": {**CRAFT, "input": "stick", "material": "stone", "material_count": {"min": 1, "max": 3}, "result": {"id": "bowl", "count": 2}, "add_material_count_to_result": True},
    "crafting_decorated_pot": {"back": "stick", "left": "stick", "right": "stick", "front": "stick", "result": "decorated_pot"},
    "crafting_special_bookcloning": {"source": "written_book", "material": "stick", "allowed_generations": 1, "result": "written_book"},
    "crafting_special_mapextending": {"map": "filled_map", "material": "stick", "result": {}},
    "crafting_special_firework_rocket": {"shell": "stick", "fuel": "stone", "star": "firework_star", "result": "firework_rocket"},
    "crafting_special_firework_star": {"shapes": {"burst": "stick"}, "trail": "stone", "twinkle": "dirt", "fuel": "sand", "dye": "#dyes", "result": "firework_star"},
    "crafting_special_firework_star_fade": {"target": "firework_star", "dye": "#dyes", "result": "firework_star"},
    "crafting_special_bannerduplicate": {"banner": "stick", "result": "stick"},
    "crafting_special_shielddecoration": {"banner": "stick", "target": "shield", "result": "shield"},
    "smelting": COOK, "blasting": COOK, "smoking": COOK, "campfire_cooking": COOK,
    "stonecutting": {"show_notification": True, "ingredient": "stick", "result": "bowl"},
    "smithing_transform": {"show_notification": True, "template": "stick", "base": "stone", "addition": "dirt", "result": "bowl"},
    "smithing_trim": {"show_notification": True, "template": "stick", "base": "stone", "addition": "dirt", "pattern": "bolt"},
    "brewing": {"input": {"item": "potion", "potion_contents": {"potions": "water"}}, "reagent": {"item": "stick", "potion_contents": {"potions": ["water", "awkward"]}}, "output": "potion"},
}


def recipes():
    out = {"list": [1], "text": "hi", "no_type": {}, "type5": {"type": 5}, "type_id": {"type": "Bad Id"}, "type_none": {"type": "nope"}, "type_other": {"type": "t:nope"}}
    for kind, fields in KINDS.items():
        r = {"type": kind, **fields}
        out[f"{kind}/right"] = r
        out[f"{kind}/unknown"] = {**r, "whatever": 5}
        for f in fields:
            out[f"{kind}/no_{f}"] = {k: v for k, v in r.items() if k != f}
            for name, v in (("5", 5), ("nope", "nope"), ("list", []), ("empty", {}), ("tag", "#nope"), ("air", "air"), ("true", True)):
                out[f"{kind}/{f}_{name}"] = {**r, f: v}
    shaped = lambda pattern, **key: {"type": "crafting_shaped", "pattern": pattern, "key": key, "result": "bowl"}  # noqa: E731
    out |= {
        "four_rows": shaped(["a"] * 4, a="stick"), "no_rows": shaped([], a="stick"), "wide": shaped(["aaaa"], a="stick"), "uneven": shaped(["aa", "a"], a="stick"),
        "uneven_wide": shaped(["aa", "a", "aaaa"], a="stick"), "blank": shaped(["  ", "  "]), "blank_key": shaped([" "], a="stick"), "not_defined": shaped(["ab"], a="stick"),
        "not_used": shaped(["a"], a="stick", b="stone", c="dirt"), "long_letter": shaped(["a"], ab="stick"), "space_letter": shaped(["a"], **{" ": "stick"}),
        "bad_letter": shaped(["a"], a="nope"), "both_bad": shaped(["a"], ab="nope"), "row_number": shaped([5], a="stick"), "empty_letter": shaped(["a"], a=[]),
        "margins": shaped(["   ", " a ", "   "], a="stick"), "letters_tag": shaped(["a"], a="#nope"),
        "ten": {"type": "crafting_shapeless", "ingredients": ["stick"] * 10, "result": "bowl"},
        "none": {"type": "crafting_shapeless", "ingredients": [], "result": "bowl"},
        "nested": {"type": "crafting_shapeless", "ingredients": [[["stick"]]], "result": "bowl"},
        "air_in_list": {"type": "crafting_shapeless", "ingredients": [["stick", "air"]], "result": "bowl"},
        "twice": {"type": "crafting_shapeless", "ingredients": [["stick", "stick"]], "result": "bowl"},
        "tag_in_list": {"type": "crafting_shapeless", "ingredients": [["#planks", "stick"]], "result": "bowl"},
        "count0": {"type": "stonecutting", "ingredient": "stick", "result": {"id": "bowl", "count": 0}},
        "count100": {"type": "stonecutting", "ingredient": "stick", "result": {"id": "bowl", "count": 100}},
        "no_id": {"type": "stonecutting", "ingredient": "stick", "result": {"count": 1}},
        "component": {"type": "stonecutting", "ingredient": "stick", "result": {"id": "bowl", "components": {"nope": 1}}},
        "component2": {"type": "stonecutting", "ingredient": "stick", "result": {"id": "bowl", "components": {"max_stack_size": 500}}},
        "too_many": {"type": "stonecutting", "ingredient": "stick", "result": {"id": "bowl", "count": 70}},
        "gen3": {**KINDS["crafting_special_bookcloning"], "type": "crafting_special_bookcloning", "allowed_generations": 3},
        "gen_open": {**KINDS["crafting_special_bookcloning"], "type": "crafting_special_bookcloning", "allowed_generations": {"min": 1}},
        "gen_any": {**KINDS["crafting_special_bookcloning"], "type": "crafting_special_bookcloning", "allowed_generations": {}},
        "gen_max": {**KINDS["crafting_special_bookcloning"], "type": "crafting_special_bookcloning", "allowed_generations": {"max": 2}},
        "material9": {**KINDS["crafting_transmute"], "type": "crafting_transmute", "material_count": {"min": 2, "max": 9}},
        "material_swapped": {**KINDS["crafting_transmute"], "type": "crafting_transmute", "material_count": {"min": 3, "max": 2}},
        "shape": {**KINDS["crafting_special_firework_star"], "type": "crafting_special_firework_star", "shapes": {"nope": "stick", "burst": "nope"}},
        "trim": {**KINDS["smithing_trim"], "type": "smithing_trim", "pattern": {"asset_id": "x:y", "description": "T", "decal": False}},
        "trim_bad": {**KINDS["smithing_trim"], "type": "smithing_trim", "pattern": {"asset_id": "x:y"}},
        "time0": {"type": "smelting", **COOK, "cookingtime": 0}, "time_minus": {"type": "smelting", **COOK, "cookingtime": -5}, "xp_minus": {"type": "smelting", **COOK, "experience": -1},
        "brew_effects": {"type": "brewing", "input": {"item": ["potion", "splash_potion"], "potion_contents": {"effects": {"contains": [{"speed": {}}]}}}, "reagent": {"item": "#planks"}, "output": "potion"},
        "brew_effects_bad": {"type": "brewing", "input": {"item": "potion", "potion_contents": {"effects": {"contains": [{"nope": {}}]}}}, "reagent": {"item": "stick"}, "output": "potion"},
        "brew_potion": {"type": "brewing", "input": {"item": "potion", "potion_contents": {"potions": "nope"}}, "reagent": {}, "output": "potion"},
    }
    return {re.sub("[^a-z0-9_/]", "_", k): v for k, v in out.items()}



def write(world, files):
    pack = os.path.join(world, "datapacks", "broken")
    for name, v in files.items():
        path = os.path.join(pack, "data", "b", name + ".json")
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            json.dump(v, f)
    with open(os.path.join(pack, "pack.mcmeta"), "w") as f:
        json.dump({"pack": {"min_format": 82, "max_format": 200, "description": "broken files"}}, f)


def told(log, start):
    with open(log, "rb") as f:
        f.seek(start)
        return f.read().decode(errors="replace")


def vanilla_says(text):
    """What was wrong with each file: the innermost cause."""
    out, registry, name = {}, None, None
    for line in text.splitlines():
        if m := re.match(r"> Errors in registry minecraft:(\S+):", line):
            registry = m[1]
        elif m := re.match(r">> Errors in element (\S+):", line):
            name = f"{registry} {m[1]}"
        elif line.startswith("["):
            name = None
        elif name and (m := re.match(r"(?:Caused by: )?java\.\S+?(?:Exception|Error): (.*)", line)):
            out[name] = m[1]
        elif name and re.match(r"Caused by: java\.\S+$", line):
            out[name] = "?"  # (The JVM leaves the words out when the same thing happens often.)
    return out


def flint_says(text):
    return {f"{r} {n}": e for r, n, e in re.findall(r"^minecraft:(\S+) (\S+?)(?: \(data pack [^)]*\))?: (.*)", text, re.M)}


def main():
    v_rcon, v_world, v_log, f_rcon, f_world, f_log = sys.argv[1:7]
    bad = {**{"advancement/" + k: v for k, v in {**ADVANCEMENTS, **GOOD_ADVANCEMENTS}.items()}, **{"recipe/" + k: v for k, v in recipes().items()}}
    sides = [(Rcon(int(v_rcon), "parity"), v_world, v_log), (Rcon(int(f_rcon), "parity"), f_world, f_log)]
    starts = []
    for rcon, world, log in sides:
        write(world, bad)
        starts.append(os.path.getsize(log))
        rcon.cmd("reload")
    time.sleep(6)
    vanilla, flint = vanilla_says(told(v_log, starts[0])), flint_says(told(f_log, starts[1]))
    # (Nothing is deleted: a right file takes the place of each.)
    for rcon, world, _ in sides:
        write(world, {k: {"type": "stonecutting", **KINDS["stonecutting"]} if k.startswith("recipe/") else {"criteria": CRIT} for k in bad})
        rcon.cmd("reload")
    parts = lambda s: sorted(re.findall(r"[\w:.#-]+|\W", s))  # noqa: E731
    same = differ = 0
    for name in sorted(set(vanilla) | set(flint)):
        v, f = vanilla.get(name), flint.get(name)
        if v and f and (v in ("?", f) or parts(v) == parts(f)):
            same += 1
        else:
            differ += 1
            print(f"{name}\n    vanilla: {v}\n    flint:   {f}")
    print(f"{len(bad)} files, {len(vanilla)} complaints of vanilla, {same} the same, {differ} differ")
    sys.exit(differ > 0)


if __name__ == "__main__":
    main()
