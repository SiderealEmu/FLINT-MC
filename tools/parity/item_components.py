#!/usr/bin/env python3
"""What a vanilla server and Flint make of item components typed in commands: the same thousands
of values, right and wrong, are given to an item in a barrel on both, and what is answered and
what is then stored is compared.

  python3 item_components.py VANILLA_RCON FLINT_RCON PASSWORD [--only NAME,NAME] [--most N]
                             [--show N] [--filters | --texts | --snbt]

Every value starts from a good one (GOOD below, and Flint's table of the components items have
by themselves) and has one thing in it changed: left out, of another kind, too big, too small.
One run at a time: a vanilla server mixes up the answers of two RCON connections.
--filters asks `/execute if items` about a set of items instead, --texts types text components
into names, and --snbt stores data with single characters gone, added or changed.
"""
import argparse
import json
import pathlib
import random
import sys
import zlib

from vanilla_run import Rcon

HERE = pathlib.Path(__file__).resolve().parent
SPOT = "3 -50 3"


class Raw(str):
    """A piece of SNBT written as it stands."""


def snbt(v):
    if isinstance(v, Raw):
        return str(v)
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (int, float)):
        return repr(v)
    if isinstance(v, str):
        return json.dumps(v)
    if isinstance(v, list):
        return "[" + ",".join(map(snbt, v)) + "]"
    return "{" + ",".join(f"{k if k.replace('_', '').isalnum() else json.dumps(k)}:{snbt(x)}" for k, x in v.items()) + "}"


STONE = {"id": "minecraft:stone", "count": 3, "components": {"minecraft:damage": 3, "!minecraft:lore": {}}}
EFFECT = {"id": "speed", "amplifier": 2, "duration": 100, "ambient": True, "show_particles": False, "show_icon": True}
SOUND = {"sound_id": "minecraft:abc", "range": 4.5}
BLOCKS = {"blocks": ["stone", "dirt"], "state": {"lit": "true", "level": {"min": "1", "max": "4"}}, "nbt": {"a": 1}, "components": {"damage": 3}, "predicates": {"damage": {"damage": 3}}}
MODIFIER = {"type": "attack_damage", "id": "a:b", "amount": 1.5, "operation": "add_value", "slot": "feet", "display": {"type": "override", "value": {"text": "a", "color": "red"}}}
CONSUME = [
    {"type": "apply_effects", "effects": [EFFECT], "probability": 0.5},
    {"type": "remove_effects", "effects": ["speed", "minecraft:slowness"]},
    {"type": "clear_all_effects"},
    {"type": "teleport_randomly", "diameter": 3.5, "directional_particles": False},
    {"type": "play_sound", "sound": "entity.pig.ambient"},
]
STAR = {"shape": "burst", "colors": [1, 2], "fade_colors": Raw("[I;5,6]"), "has_trail": True, "has_twinkle": False}
TEXT = {"text": "a", "color": "#ff0000", "bold": True, "extra": ["b", {"translate": "c", "with": [1, "d"]}], "click_event": {"action": "run_command", "command": "say a"}, "hover_event": {"action": "show_text", "value": "e"}}
SIGN = {"messages": ["a", {"text": "b"}, "", ["c", "d"]], "filtered_messages": ["", "", "", ""], "color": "red", "has_glowing_text": True}
CONDITION = {"max_duration_ticks": 3, "min_speed": 1.5, "min_relative_speed": 2}
PROFILE = {"name": "Steve", "id": Raw("[I;1,2,3,4]"), "properties": [{"name": "textures", "value": "abc", "signature": "s"}], "texture": "a:b", "model": "slim"}

GOOD = {
    "attack_animation": [{"type": "stab", "duration": 3}],
    "attack_range": [{"min_reach": 1, "max_reach": 4.5, "min_creative_reach": 0.5, "max_creative_reach": 6, "hitbox_margin": 0.1, "mob_factor": 1.5}],
    "attribute_modifiers": [[MODIFIER, {**MODIFIER, "display": {"type": "hidden"}}]],
    "axolotl/variant": ["lucy", "blue"],
    "banner_patterns": [[{"pattern": "creeper", "color": "red"}, {"pattern": {"asset_id": "a:b", "translation_key": "c"}, "color": "blue"}]],
    "base_color": ["red"],
    "bees": [[{"entity_data": {"id": "bee", "Health": Raw("3f")}, "ticks_in_hive": 3, "min_ticks_in_hive": 4}]],
    "block_entity_data": [{"id": "minecraft:chest", "Lock": "a"}, '{id:"furnace"}'],
    "block_state": [{"facing": "north", "a": "b"}],
    "block_transformer": [],
    "blocks_attacks": [{"block_delay_seconds": 1.5, "disable_cooldown_scale": 0.5, "damage_reductions": [{"horizontal_blocking_angle": 45, "type": "#is_fire", "base": 1, "factor": 0.5}], "item_damage": {"threshold": 1, "base": 2, "factor": 3}, "bypassed_by": "lava", "block_sound": "item.shield.block", "disabled_sound": SOUND}],
    "break_sound": ["item.shield.break", SOUND],
    "brewing_fuel": [{"uses": 20, "speed_multiplier": 1.5}],
    "bucket_entity_data": [{"a": 1, "b": Raw("[B;1b]")}, "{a:1}"],
    "bundle_contents": [[STONE, "minecraft:dirt"]],
    "can_break": [BLOCKS, [BLOCKS, {"blocks": "#logs"}]],
    "can_place_on": [{"blocks": "stone"}, []],
    "cat/collar": ["red"],
    "cat/sound_variant": ["classic"],
    "cat/variant": ["tabby"],
    "charged_projectiles": [["arrow", {"id": "firework_rocket", "count": 2}]],
    "chicken/sound_variant": ["classic"],
    "chicken/variant": ["cold"],
    "compostable": [{"layers": 1}],
    "consumable": [{"consume_seconds": 0.5, "animation": "drink", "sound": "entity.pig.ambient", "has_consume_particles": False, "on_consume_effects": CONSUME}],
    "container": [[{"slot": 3, "item": STONE}, {"slot": 0, "item": "dirt"}, {"slot": 3, "item": {"id": "apple"}}]],
    "container_loot": [{"loot_table": "a:b", "seed": 5}],
    "cooking_fuel": [{"burn_time": 100, "speed_multiplier": 2.5}],
    "cow/sound_variant": ["classic"],
    "cow/variant": ["warm"],
    "creative_slot_lock": [{}],
    "additional_trade_cost": [3],
    "map_post_processing": [0],
    "cushion/color": ["red"],
    "custom_data": [{"a": 1, "b": {"c": [1, 2]}}, "{a:1b}"],
    "custom_model_data": [{"floats": [1, 2.5], "flags": [True, False], "strings": ["a", "b"], "colors": [255, [0.5, 0.25, 1]]}],
    "custom_name": [TEXT, "a"],
    "damage": [3],
    "damage_resistant": [{"types": "#is_fire"}, {"types": ["lava", "fall"]}],
    "damage_type": ["lava"],
    "death_protection": [{"death_effects": CONSUME}],
    "debug_stick_state": [{"stone_stairs": "facing", "minecraft:oak_log": "axis"}, {"stone": "facing"}],
    "dispense_behavior": [
        [
            {"type": "shoot_projectile", "offset": [0, 1, 2], "scale": 1.5, "uncertainty": 6, "power": 1.1, "sound": {"sound": "entity.pig.ambient", "volume": 1, "pitch": 2.5}},
            {"type": "shoot_projectile", "offset": [0, 1, 2], "scale": 1.5, "uncertainty": 6, "power": 1.1, "sound": {"sound": "entity.pig.ambient", "volume": {"type": "uniform", "min_inclusive": 1, "max_exclusive": 2}, "pitch": {"type": "constant", "value": 2}}},
            {"type": "shoot_projectile", "offset": [0, 1, 2], "scale": 1.5, "uncertainty": 6, "power": 1.1, "sound": {"sound": "entity.pig.ambient", "volume": {"type": "clamped_normal", "mean": 1, "deviation": 2, "min": 0, "max": 5}, "pitch": {"type": "trapezoid", "min": 1, "max": 3, "plateau": 1}}},
            {"type": "drop_item"},
            {"type": "transform_block", "transformer": "minecraft:axe"},
        ]
    ],
    "dye": ["red"],
    "dyed_color": [255, [0.5, 0.25, 1]],
    "enchantable": [{"value": 5}],
    "enchantment_glint_override": [True],
    "enchantments": [{"sharpness": 3, "minecraft:unbreaking": 255}],
    "entity_data": [{"id": "pig", "Health": Raw("3f")}],
    "equippable": [{"slot": "chest", "equip_sound": "item.armor.equip_iron", "asset_id": "iron", "camera_overlay": "a:b", "allowed_entities": ["pig", "cow"], "dispensable": False, "swappable": False, "damage_on_hurt": False, "equip_on_interact": True, "can_be_sheared": True, "shearing_sound": "entity.pig.ambient"}],
    "firework_explosion": [STAR],
    "fireworks": [{"flight_duration": 3, "explosions": [STAR]}],
    "food": [{"nutrition": 3, "saturation": 1.5, "can_always_eat": True}],
    "fox/variant": ["snow"],
    "frog/variant": ["cold"],
    "glider": [{}],
    "horse/variant": ["creamy"],
    "instrument": ["ponder_goat_horn", {"sound_event": SOUND, "use_duration": 3, "range": 5.5, "durability_damage": 1, "description": "a"}],
    "intangible_projectile": [{}],
    "interact_animation": [{"type": "whack", "duration": 4}],
    "item_model": ["a:b"],
    "item_name": [TEXT],
    "jukebox_playable": ["pigstep"],
    "kinetic_weapon": [{"contact_cooldown_ticks": 3, "delay_ticks": 4, "dismount_conditions": CONDITION, "knockback_conditions": CONDITION, "damage_conditions": CONDITION, "forward_movement": 0.5, "damage_multiplier": 2, "sound": SOUND, "hit_sound": "entity.pig.ambient"}],
    "llama/variant": ["creamy"],
    "lock": [{"items": ["stone", "dirt"], "count": {"min": 1, "max": 5}, "components": {"damage": 3}, "predicates": {"damage": {"durability": 4, "damage": {"min": 2}}}}],
    "lodestone_tracker": [{"target": {"dimension": "overworld", "pos": Raw("[I;1,2,3]")}, "tracked": False}],
    "lore": [["a", TEXT]],
    "map_decorations": [{"a": {"type": "player", "x": 1, "z": 2.5, "rotation": 90}}],
    "map_id": [5],
    "max_damage": [5],
    "max_stack_size": [16],
    "minimum_attack_charge": [0.5],
    "mob_visibility": [{"targeting_entity_types": "zombie", "visibility": 0.5}],
    "mooshroom/variant": ["brown"],
    "note_block_sound": ["a:b"],
    "ominous_bottle_amplifier": [3],
    "painting/variant": ["kebab"],
    "parrot/variant": ["red_blue"],
    "piercing_weapon": [{"deals_knockback": False, "dismounts": True, "sound": "entity.pig.ambient", "hit_sound": SOUND}],
    "pig/sound_variant": ["classic"],
    "pig/variant": ["cold"],
    "pot_decorations": [{"back": "brick", "left": STONE, "right": "brick", "front": "angler_pottery_sherd"}],
    "potion_contents": [{"potion": "swiftness", "custom_color": 255, "custom_effects": [EFFECT], "custom_name": "a"}, "healing"],
    "potion_duration_scale": [0.5],
    "profile": [PROFILE, "Steve", {"properties": {"textures": ["a", "b"]}}],
    "provides_banner_patterns": ["#pattern_item/creeper", ["creeper"]],
    "provides_pottery_pattern": ["angler"],
    "provides_trim_material": ["iron", {"palette_id": "a:b", "description": "c"}],
    "rabbit/variant": ["evil"],
    "rarity": ["epic"],
    "recipes": [["a:b", "c"]],
    "repair_cost": [3],
    "repairable": [{"items": "#planks"}, {"items": ["stone", "dirt"]}],
    "salmon/size": ["small"],
    "sheep/color": ["red"],
    "shulker/color": ["red"],
    "sign_text_back": [SIGN],
    "sign_text_front": [{"messages": ["a", "b", "c", "d"]}],
    "stored_enchantments": [{"sharpness": 3}],
    "sulfur_cube_content": [STONE, "stone"],
    "suspicious_stew_effects": [[{"id": "speed", "duration": 5}, {"id": "slowness"}]],
    "tool": [{"rules": [{"blocks": "#logs", "speed": 3, "correct_for_drops": True}, {"blocks": ["stone"]}], "default_mining_speed": 1.5, "damage_per_block": 2, "can_destroy_blocks_in_creative": False}],
    "tooltip_display": [{"hide_tooltip": True, "hidden_components": ["lore", "damage", "minecraft:lore"], "split_lines": False}],
    "tooltip_style": ["a:b"],
    "trim": [{"material": "iron", "pattern": "coast"}, {"material": {"palette_id": "a:b", "description": "c"}, "pattern": {"asset_id": "d:e", "description": "f", "decal": True}}],
    "tropical_fish/base_color": ["red"],
    "tropical_fish/pattern": ["kob"],
    "tropical_fish/pattern_color": ["red"],
    "unbreakable": [{}],
    "use_cooldown": [{"seconds": 1.5, "cooldown_group": "a:b"}],
    "use_effects": [{"can_sprint": True, "interact_vibrations": False, "speed_multiplier": 0.5}],
    "use_remainder": [STONE, "stone"],
    "villager/variant": ["plains"],
    "villager_food": [{"nutrition": 3}],
    "waxed": [{}],
    "weapon": [{"item_damage_per_attack": 3, "disable_blocking_for_seconds": 1.5}],
    "wolf/collar": ["red"],
    "wolf/sound_variant": ["classic"],
    "wolf/variant": ["pale"],
    "writable_book_content": [{"pages": ["a", {"raw": "b", "filtered": "c"}]}],
    "written_book_content": [{"title": {"raw": "a", "filtered": "b"}, "author": "c", "generation": 2, "pages": [TEXT, {"raw": "d", "filtered": {"text": "e"}}], "resolved": True}],
    "zombie_nautilus/variant": ["warm"],
}

TEXTS = [
    TEXT, "a", ["a", {"text": "b", "italic": True}], {"translate": "a.b", "fallback": "c", "with": ["d", 1, 2.5, True, {"text": "e"}]},
    {"keybind": "key.jump"}, {"score": {"name": "a", "objective": "b"}}, {"selector": "@e[type=pig]", "separator": ", "},
    {"nbt": "a.b[0]", "block": "~ ~ ~", "interpret": True, "separator": "x"}, {"nbt": "a", "entity": "@s", "plain": True}, {"nbt": "a", "storage": "b:c"},
    {"type": "object", "object": "atlas", "atlas": "a:b", "sprite": "c:d"}, {"object": "player", "player": PROFILE, "hat": False},
    {"text": "a", "shadow_color": 5, "font": "a:b", "insertion": "c", "underlined": False, "strikethrough": True, "obfuscated": True},
    {"text": "a", "shadow_color": [0.5, 0.25, 1, 1], "font": {"player": PROFILE}},
    *[
        {"text": "a", "click_event": e}
        for e in [
            {"action": "open_url", "url": "https://example.com/a"}, {"action": "open_url", "url": "file:///a"}, {"action": "suggest_command", "command": "a"},
            {"action": "change_page", "page": 3}, {"action": "copy_to_clipboard", "value": "a"}, {"action": "show_dialog", "dialog": "server_links"},
            {"action": "custom", "id": "a:b", "payload": {"c": 1}}, {"action": "open_file", "path": "a"},
        ]
    ],
    *[
        {"text": "a", "hover_event": e}
        for e in [
            {"action": "show_text", "value": {"text": "b"}}, {"action": "show_item", "id": "stone", "count": 3, "components": {"damage": 4}},
            {"action": "show_entity", "id": "pig", "uuid": "00000000-0000-0001-0000-000000000002", "name": "c"}, {"action": "show_entity", "id": "pig", "uuid": Raw("[I;1,2,3,4]")},
        ]
    ],
]  # fmt: skip

# What item filters are asked about.
ITEMS = [
    "stone", "stone[damage=3]", "stone[custom_name=a,lore=[b,c]] 5", "diamond_sword[damage=10,enchantments={sharpness:3,unbreaking:1}]", "diamond_sword",
    "enchanted_book[stored_enchantments={mending:1}]", "potion[potion_contents={potion:swiftness,custom_effects:[{id:speed,duration:100,amplifier:2,ambient:1b}]}]",
    "shulker_box[container=[{slot:3,item:{id:stone,count:4}},{slot:5,item:dirt}]]", "bundle[bundle_contents=[{id:stone,count:4},apple]]", "stone[custom_data={a:1,b:{c:[1,2]}}] 7",
    "firework_star[firework_explosion={shape:star,has_trail:1b}]", "firework_rocket[fireworks={flight_duration:3,explosions:[{shape:burst},{shape:star,has_twinkle:1b}]}]",
    "music_disc_cat", "iron_chestplate[trim={material:gold,pattern:coast}]", "writable_book[writable_book_content={pages:[a,b]}]",
    'written_book[written_book_content={title:"t",author:"w",generation:1,pages:["a"]}]', "villager_spawn_egg[villager/variant=snow]", "netherite_sword[!damage,unbreakable={}]",
    "iron_sword[attribute_modifiers=[{type:attack_damage,id:\"a:b\",amount:2,operation:add_value,slot:mainhand}]]", "apple 64",
]  # fmt: skip
TESTS = {
    "damage": [{"damage": 10}, {"damage": {"min": 1}}, {"durability": {"max": 1551}}, {}],
    "enchantments": [[{"enchantments": "sharpness"}], [{"enchantments": "#exclusive_set/damage", "levels": {"min": 3}}], [{"levels": 1}], [{"enchantments": ["sharpness", "unbreaking"], "levels": 1}], [{}], []],
    "stored_enchantments": [[{"enchantments": "mending", "levels": 1}], [{"enchantments": "sharpness"}], []],
    "potion_contents": [{"potions": "swiftness"}, {"potions": ["healing", "swiftness"]}, {"effects": {"contains": [{"speed": {"amplifier": 2}}]}}, {"effects": {"size": 2, "count": [{"test": {"speed": {"duration": {"min": 50}, "ambient": True}}, "count": 1}]}}],
    "custom_data": [{"a": 1}, {"b": {"c": [2]}}, {}, "{a:1}", {"a": 2}],
    "container": [{"items": {"contains": [{"items": "stone"}]}}, {"items": {"size": 2}}, {"items": {"count": [{"test": {"count": 1}, "count": {"min": 1}}]}}, {}],
    "bundle_contents": [{"items": {"contains": [{"items": "apple"}, {"items": "stone", "count": 4}]}}, {"items": {"size": {"max": 1}}}],
    "firework_explosion": [{"shape": "star"}, {"has_trail": True, "has_twinkle": False}, {"shape": "burst"}],
    "fireworks": [{"flight_duration": 3}, {"explosions": {"contains": [{"shape": "burst"}], "size": 2}}, {"flight_duration": {"min": 4}}],
    "writable_book_content": [{"pages": {"contains": ["a"]}}, {"pages": {"size": 3}}],
    "written_book_content": [{"author": "w", "title": "t"}, {"generation": 1, "resolved": False}, {"pages": {"contains": ["a"]}}, {"resolved": True}],
    "attribute_modifiers": [{"modifiers": {"contains": [{"attribute": "attack_damage", "amount": 2, "slot": "mainhand", "operation": "add_value", "id": "a:b"}]}}, {"modifiers": {"size": 1}}, {"modifiers": {"size": 2}}],
    "trim": [{"material": "gold"}, {"pattern": ["coast", "dune"]}, {"material": "iron"}],
    "jukebox_playable": [{"song": "cat"}, {}, {"song": ["pigstep"]}],
    "villager/variant": ["snow", ["plains", "snow"], "plains"],
    "count": [5, {"min": 6}, {"max": 4}, {"min": 5, "max": 7}],
    "food": [{}], "lore": [{}], "enchantable": [{}], "nope": [{}], "additional_trade_cost": [{}],
}  # fmt: skip


def variants(v):
    """The value itself, then each of its parts left out or changed."""
    yield v
    odd = ["nope", 5, -1, 1000000, 0.25, True, {}, [], [1, "a"], Raw("[I;1,2]"), Raw("3b"), "a b"]

    def inside(v):
        for o in odd:
            yield o
        if isinstance(v, dict):
            for k in v:
                rest = {a: b for a, b in v.items() if a != k}
                yield rest
                for x in inside(v[k]):
                    yield {a: (x if a == k else b) for a, b in v.items()}
            yield {**v, "nope": 1}
        elif isinstance(v, list):
            for i in range(len(v)):
                yield v[:i] + v[i + 1 :]
                for x in inside(v[i]):
                    yield v[:i] + [x] + v[i + 1 :]
            yield v + v
        elif isinstance(v, str) and not isinstance(v, Raw):
            yield from ["minecraft:" + v, "#" + v, v + "x", "a:B", "", [v], [v, v], [v, "nope"], {"id": v}]
        elif isinstance(v, (int, float)) and not isinstance(v, bool):
            yield from [0, v + 1, v * 100, -v, Raw(f"{v}f"), Raw(f"{int(v)}L"), Raw("1e30"), str(v), [v]]

    yield from inside(v)


def typed(opts):
    """Commands that put an item with one component in the barrel, with the question what came
    of it, by component."""
    out = {}
    table = zlib.decompress((HERE.parent.parent / "src/assets/item_components.z").read_bytes()).decode()
    usual = [line.split("\t") for line in table.splitlines()]
    for name, good in GOOD.items():
        values = [snbt(x) for v in good for x in variants(v)]
        seen = dict.fromkeys(values)
        lines = [f"stone[{name}={v}]" for v in seen]
        out[name] = random.Random(name).sample(lines, min(len(lines), opts.most))
    for name, value, items in usual:
        item = "diamond_sword" if items == "*" else items.split(",")[0]
        out.setdefault(name, []).extend([f"stone[{name}={value}]", f"{item}[{name}={value}]", f"{item}[!{name}]"])
    out["syntax"] = [
        "stone[]", "stone[", "stone[a", "stone[nope=1]", "stone[damage]", "stone[damage=]", "stone[damage=1,]", "stone[damage=1,", "stone[damage=1 ,damage=2]", "stone[!damage,damage=2]", "stone[damage=2,!damage]",
        "stone[! damage]", "stone[!damage=1]", "stone[!nope]", "stone[ damage = 1 , lore = [] ]", "stone[minecraft:damage=1]", "stone[a:damage=1]", "stone[damage=1", "stone[damage=1}", "stone [damage=1]", "stone{a:1}", "stone[Damage=1]",
        "stone[max_damage=5]", "stone[max_damage=5,max_stack_size=1]", "stone[max_damage=5,max_stack_size=1,damage=5]", "stone[max_damage=5,max_stack_size=1,damage=5,unbreakable={}]", "diamond_sword[max_stack_size=5]", "diamond_sword[damage=2000]",
        "diamond_sword[!max_damage,max_stack_size=5]", "stone[max_stack_size=5] 6", "stone[max_stack_size=5] 5", "stone 65", "stone 0", "stone -1", "stone[container=[{slot:0,item:{id:diamond_sword,count:2}}]]", "bundle[bundle_contents=[{id:diamond_sword,count:2}]]",
        "stone[!damage]", "stone[!lore]", "diamond_sword[!lore]", "diamond_sword[lore=[]]", "nope[damage=1]", "air[damage=1]", "stone[,]", "stone[,damage=1]", "stone[!]", "stone[!,]",
        # (Vanilla takes effects for the same whose hidden effects differ, and keeps the first it met.)
        "potion[potion_contents={custom_effects:[{id:luck,hidden_effect:{duration:5}}]}]",
    ]  # fmt: skip
    return {k: [(f"item replace block {SPOT} container.0 with {i}", f"data get block {SPOT} Items[0]") for i in v] for k, v in out.items()}


def filters(opts):
    out = {"first": [(f"item replace block {SPOT} container.0 with {ITEMS[0]}",)]}
    tests = []
    for name, good in TESTS.items():
        tests += [f"{name}~{snbt(v)}" for v in good]
        bad = dict.fromkeys(snbt(x) for v in good for x in variants(v))
        out["~" + name] = [(f"execute if items block {SPOT} container.0 *[{name}~{v}]",) for v in random.Random(name).sample(list(bad), min(len(bad), opts.most))]
    for name, good in GOOD.items():
        bad = dict.fromkeys(snbt(x) for v in good for x in variants(v))
        out["=" + name] = [(f"execute if items block {SPOT} container.0 *[{name}={v}]",) for v in random.Random(name).sample(list(bad), min(len(bad), opts.most // 8 + 1))]
    tests += list(GOOD) + ["count", "damage=0", "damage=3", "damage=10", "max_damage=1561", "max_stack_size=64", "max_stack_size=64L", "count=5", "count=1", "count={min:2}", "rarity=common", "custom_name=a", 'custom_name={text:"a"}', "lore=[b,c]", "enchantments={}", "enchantments={sharpness:3,unbreaking:1}", "enchantments={unbreaking:1b,sharpness:3}", "custom_data={a:1,b:{c:[1,2]}}", "custom_data={a:1}", "container=[{slot:5,item:dirt},{slot:3,item:{id:stone,count:4}}]", "repair_cost=0", "unbreakable={}", "trim={pattern:coast,material:gold}"]
    tests += ["!" + t for t in tests[::3]]
    tests += ["damage|custom_name", "damage=3|count=5", "damage=0,count=5|count=1", "!damage=0|custom_name=a", "", "|", "damage|", ",", "damage,", "count=nope", "count~{min:nope}", "Damage", "a:b", "a:b~{}", "damage~", "damage=", "!!damage", "! damage", "damage ~ {damage:0}", "damage = 0", "damage~{damage:0}]"]
    kinds = ["nope", "#nope", "#stone", "", "# swords", "*[", "*]", "stone[damage", "stone [damage]", "stone[]", "stone[ ]", "stone{a:1}", "a:b[damage]", "Stone", "minecraft:stone", "*[damage={]", "*[damage=[1,2]", "*[custom_data~{a:}]", "*[damage~{damage:1},nope]", "#nope[nope]"]
    out["kinds"] = [(f"execute if items block {SPOT} container.0 {k}",) for k in kinds]
    for i in ITEMS:
        out[i] = [(f"item replace block {SPOT} container.0 with {i}",)] + [(f"execute if items block {SPOT} container.0 {k}[{t}]",) for t in tests for k in (["*"] if len(t) % 5 else ["*", "#swords", i.split("[")[0].split()[0]])]
    return out


def texts(opts):
    out = {}
    for n, t in enumerate(TEXTS):
        values = list(dict.fromkeys(snbt(x) for x in variants(t)))
        values = random.Random(n).sample(values, min(len(values), opts.most))
        out[f"text {n}: {snbt(t)[:60]}"] = [(f"bossbar add a:b {v}", "bossbar get a:b max", "bossbar remove a:b") if i % 2 else (f"item replace block {SPOT} container.0 with stone[custom_name={v}]", f"data get block {SPOT} Items[0]") for i, v in enumerate(values)]
    return out


SNBT = [
    '{a:1b,b:"x\\n\'y",c:[1,2.5f,"a"],d:[I;1,2b],e:true}', "[B;1,2b,-3sb]", "[L;1,0x10l,3I]", "{a:{b:{c:[[],{}]}}}", "'a\\x41\\u00e9\\U0001F600\\N{SNOWMAN}b\"c'", "bool(1)", "uuid('dd12be42-52a9-4a91-a8a1-11c01849e498')", "uuid(1-1-1-1-1)",
    "0", "-0", "007", "0x1F", "0XffuB", "0b101", "0b2", "0b", "0x", "-0x1", "1_000", "_1", "1_", "1__0", "0x_1", "+5", "- 5", "5 b", "1.5", ".5", "5.", "1e3", "1E+3", "1e-3f", "1e", "1e400", "1e40f", "1.5e", "1.5b", "1.5fd", "1f", "1d", "1ub", "1us", "255ub", "256ub", "-1ub", "127b", "128b", "-128b", "-129b", "32767s", "32768s",
    "65535us", "65536us", "2147483647", "2147483648", "-2147483648", "-2147483649", "4294967295ui", "4294967296ui", "9223372036854775807L", "9223372036854775808L", "18446744073709551615uL", "18446744073709551616uL", "99999999999999999999999b", "99999999999999999999999ub", "99999999999999999999999ui", "0xFF", "0xFFsb", "0xFFFFFFFF", "0x1FFFFFFFF",
    "0xFFFFFFFFFFFFFFFFl", "0b11111111b", "0b111111111b", "0b11111111sb", "0x99999999999999999999", "0xb", "0xs", "0x1b", "0x1ub", "0x1s", "0.1f", "0.3f", "16777217f", "3.4028236e38f", "1.17549435e-38", "true", "TRUE", "False", "truex", "+a", "-a", ".a", ".", "+", "-", "1a", "a1", "a.b", "a+b", "a b", "a(", "a()", "a(1", "a(1,", "a(1,)",
    "bool()", "bool(a)", "bool(true)", "bool(0.5)", "bool(1,2)", "Bool(1)", "bool (1)", "bool( 1 )", "uuid(1)", "uuid(a)", "uuid('1-2')", "", " ", "''", '""', "'", '"', "'a", "'a\\", "'\\q'", "'\\ n'", "'\\x4'", "'\\xZZ'", "'\\u12'", "'\\U00110000'", "'\\UFFFFFFFF'", "'\\ud83d\\ude00'", "'\\N'", "'\\N{}'", "'\\N{nope}'",
    "'\\N{snowman}'", "'\\N{LATIN SMALL LETTER A}'", "'\\N{CJK UNIFIED IDEOGRAPHS 4E00}'", "'\\N{HANGUL SYLLABLES AC00}'", "'\\N{BASIC LATIN 7}'", "'\\N{NULL}'", "'\\N{BEL}'", "'\\N{BELL}'", "'\\N{private use two}'", "'\\N{LATIN 1 SUPPLEMENT 84}'", "'\\N{LINE FEED}'", "'\\N{SPACE'", "[", "]", "{", "}", "[,]", "[1,]", "[1,,]", "[1 2]", "[1;2]", "{,}", "{a}", "{a:}", "{a:1,}", "{a:1,,}", "{a:1;b:2}", "{'':1}", '{"":1,a:}', "{1:2}", "{-a:2}", "{a b:1}", "{'a b':1}", "{a:1}}", "[[[]",
    "[B;]", "[B;1.5]", "[B;1i]", "[B;300]", "[B;a]", "[I;1L]", "[I;0xFFFFFFFF]", "[L;1.0]", "[X;1]", "[ B ; 1 ]", "[B]", "[B,1]", "[B;1", "[I;1,]", "[1,a,{b:2},[3]]", "[{a:1},{}]", "[{},1]", "[1b,2s]", "@", "#a", "\u00e9", "'\u00e9\t'", "a\u00e9", "{a:1,a:2}", "{b:1,a:2,B:3}",
]  # fmt: skip


def spelled(opts):
    out = {"numbers and words": SNBT}
    for n, s in enumerate(SNBT[:8]):
        rng, bad = random.Random(n), {}
        for i in range(len(s) + 1):
            bad[s[:i]] = bad[s[:i] + s[i + 1 :]] = None
            for c in rng.sample("{}[]():;,'\"\\ 0Bab.-", 5):
                bad[s[:i] + c + s[i:]] = bad[s[:i] + c + s[i + 1 :]] = None
        out[s] = list(bad)
    return {k: [(f"data modify storage a:b q set value {x}", "data get storage a:b q") for x in v] for k, v in out.items()}


def main():
    p = argparse.ArgumentParser()
    p.add_argument("vanilla", type=int)
    p.add_argument("flint", type=int)
    p.add_argument("password")
    p.add_argument("--only")
    p.add_argument("--most", type=int, default=150)
    p.add_argument("--show", type=int, default=3)
    p.add_argument("--filters", action="store_true")
    p.add_argument("--texts", action="store_true")
    p.add_argument("--snbt", action="store_true")
    opts = p.parse_args()
    a, b = Rcon(opts.vanilla, opts.password), Rcon(opts.flint, opts.password)
    for c in (a, b):
        c.cmd(f"forceload add {' '.join(SPOT.split()[::2])}")
        c.cmd(f"setblock {SPOT} barrel")
    groups = (filters if opts.filters else texts if opts.texts else spelled if opts.snbt else typed)(opts)
    names = [n for n in groups if not opts.only or n in opts.only.split(",")]
    same = total = 0
    for name in names:
        wrong = []
        for commands in groups[name]:
            if len(commands[0].encode()) > 1400:
                continue
            total += 1
            answers = []
            for c in (a, b):
                said = c.cmd(commands[0])
                if len(commands) > 1 and "<--[HERE]" not in said:
                    said += "\n" + "\n".join(c.cmd(x) for x in commands[1:])
                answers.append(said)
            if answers[0] == answers[1]:
                same += 1
            else:
                wrong.append((commands[0], *answers))
        if wrong:
            print(f"== {name}: {len(wrong)} of {len(groups[name])} differ")
            for w in wrong[: opts.show]:
                print("  " + w[0].replace(f"item replace block {SPOT} container.0 with ", "").replace("data modify storage a:b q set value ", "").replace(f"execute if items block {SPOT} container.0 ", "?")[:300])
                print("    vanilla: " + w[1].replace("\n", " // ")[:420])
                print("    flint:   " + w[2].replace("\n", " // ")[:420])
    print(f"{same} of {total} the same")
    sys.exit(same != total)


if __name__ == "__main__":
    main()
