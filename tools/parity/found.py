#!/usr/bin/env python3
"""What functions find at the moment they are run by what somebody does, on vanilla and on Flint.

    found.py pack SERVER_JAR FOLDER [TRIGGER...]
    found.py play <vanilla game>:<rcon> <flint game>:<rcon> REPORTS [-d "DEED;..."]
    found.py play <flint game>:<rcon> <another flint's game>:<rcon>:<bedrock port> REPORTS    (there Ann plays on Bedrock)
                                                                    (a "-" for a server: only the other one)
                                                                    (-m [baby]: every living thing is clicked instead, -b: every block, -i: every item used, -k: every living thing hit and killed,
                                                                    -x: every block mined at a blow, by hand, with a pickaxe and with shears;
                                                                    -o with one of these: items and clicks of the other hand)
    found.py compare <vanilla world> <flint world> [second vanilla world]    (after `save-all flush` on all)

Data packs run functions in the middle of things: an advancement's reward as its trigger is told, an
enchantment's `run_function` as a blow falls. Whether the item is spent by then, the harm done, the entity
gone, is what such packs live on. `pack` writes a data pack (for both worlds, before their servers start) with
an advancement for every trigger, and vanilla's enchantments with functions added to what they do; all of them
write down what they find of whom they run for, of the nearest one beside them and of the blocks in front. `play` then has a player do
all of DEEDS on both servers (flat worlds, offline mode, no anticheat, RCON password "parity"); any other tool may play as
well (herd_fuzz.py, brew_fuzz.py... with PACKS=FOLDER), as with deeds.py, which looks at which conditions are met.
`compare` puts what was found next to each other, one deed after another of each player. With a second vanilla
world what the two vanillas differ in counts as chance. FIELDS="Health near.Health" shows these alone, SHOW=5 so many examples of each.
"""
import collections
import glob
import gzip
import io
import json
import os
import re
import sys
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
from triggers import FIELDS as TRIGGERS, PLAIN, criteria  # noqa: E402

# (These say something all the time, or what depends on the moment.)
SILENT = {"location", "avoid_vibration", "tick"}
# (These come in every tick while something lasts, and are not taken away again.)
ONCE = {"enter_block", "using_item", "levitation", "slide_down_block", "ride_entity_in_lava"}
OF_ALL = """Health AbsorptionAmount HurtTime DeathTime Fire TicksFrozen Air OnGround fall_distance equipment active_effects PortalCooldown
SelectedItem Inventory foodLevel foodSaturationLevel XpLevel XpP Score SelectedItemSlot""".split()
OF_NEAR = OF_ALL[:11] + "SelectedItem Item inGround life pickup InLove Age Tame AngerTime Sheared Bred Saddle Passengers ExplosionRadius Fuse".split()
SCORES = {
    "health": "health", "food": "food", "armor": "armor", "xp": "xp", "level": "level", "deaths": "deathCount", "kills": "totalKillCount", "slain": "playerKillCount",
    **{k: f"minecraft.custom:minecraft.{k}" for k in "damage_dealt damage_dealt_absorbed damage_dealt_resisted damage_taken damage_absorbed damage_blocked_by_shield damage_resisted mob_kills "
       "player_kills animals_bred fish_caught target_hit eat_cake_slice fill_cauldron use_cauldron clean_armor talked_to_villager traded_with_villager enchant_item bell_ring drop jump "
       "interact_with_anvil interact_with_campfire interact_with_crafting_table interact_with_lectern open_chest play_noteblock tune_noteblock play_record pot_flower sleep_in_bed".split()},
}
# What is counted of the things a deed is about: what lies in the hand, the block that is dug, whoever is there.
COUNTED = {"used": "held", "broken": "held", "dropped": "held", "picked_up": "held", "mined": "block", "killed": "mob"}
WHO = ("attacker", "victim", "damaging_entity")
# The blocks in front of Ann are looked at too: each time they are copied into a row of chunks which are there but do not
# tick (two away from what is kept loaded), PER copies to a chunk, LONG chunks, where `compare` finds them in the saved world.
FRONT, SHELF, PER = ((-1, 1), (-61, -58), (1, 4)), (1600, -64, 32), (5, 94, 4)
LONG = 28
# What a player does, step by step: commands, what pack_play.py's client sends, and how many ticks go by. `$` is
# what lies in the hand; each of them is done with one of it, with three, and by a player in creative mode.
HAND = "item replace entity Ann weapon.mainhand with "
MOB = "summon {} 0.5 -60 2.5 {{NoAI:1b,Silent:1b,PersistenceRequired:1b{}}}"
CLICK, UP, FACE = ("click", (0, -61, 2), 1), ("click", (0, -60, 2), 1), ("click", (0, -60, 2), 2)


def deeds():
    """(name, what is done)"""
    for i in """apple golden_apple enchanted_golden_apple honey_bottle milk_bucket ominous_bottle mushroom_stew rotten_flesh potion[potion_contents=healing] potion[potion_contents=swiftness]
            potion[potion_contents=water] suspicious_stew[suspicious_stew_effects=[{id:speed,duration:99}]] dried_kelp""".split():
        yield f"eat {i}", ["effect give Ann hunger 1 255", 3, HAND + i + " $", ("use",), ("rest", 0.5), 1]
    for i in """stone torch oak_door red_bed chest oak_sign candle white_shulker_box water_bucket lava_bucket powder_snow_bucket armor_stand oak_boat minecart pig_spawn_egg wheat_seeds
            scaffolding tnt player_head bone_meal flint_and_steel fire_charge iron_hoe iron_shovel lily_pad snow oak_slab lodestone lead string ender_eye end_crystal item_frame painting""".split():
        yield f"put down {i}", [HAND + i + " $", CLICK, 2]
        yield f"put down {i} twice", [HAND + i + " $", CLICK, 1, ("rest", 0.1), UP, 2]
    for i in "snowball egg ender_pearl splash_potion[potion_contents=harming] lingering_potion[potion_contents=harming] experience_bottle wind_charge firework_rocket ender_eye".split():
        yield f"throw {i}", [HAND + i + " $", ("use",), 1, 25]
        yield f"throw {i} at a zombie", [MOB.format("zombie", ",Health:3f"), 1, HAND + i + " $", ("walk", 0.5, -60, 0.6), ("use",), 1, 10]
    for i in """writable_book written_book[written_book_content={title:x,author:x,pages:[y]}] knowledge_book[recipes=[stick]] spyglass goat_horn[instrument=ponder_goat_horn] bundle[bundle_contents=[{id:stone}]]
            glass_bottle map iron_helmet elytra leather_horse_armor carrot_on_a_stick debug_stick compass clock shield trident firework_rocket filled_map""".split():
        yield f"use {i}", [HAND + i + " $", ("use",), 3, ("rest", 0.1), ("release",), 2, ("close",)]
        yield f"use {i} twice", [HAND + i + " $", ("use",), 1, ("rest", 0.1), ("release",), 1, ("use",), 1, ("close",), 1]
    on = {
        "grass_block": "bone_meal iron_shovel iron_hoe", "oak_log": "iron_axe", "waxed_copper_block": "iron_axe", "copper_block": "honeycomb", "exposed_copper": "iron_axe", "tnt": "flint_and_steel fire_charge",
        "candle": "flint_and_steel air", "campfire[lit=false]": "flint_and_steel", "campfire": "beef iron_shovel water_bucket", "cake": "air candle", "composter": "wheat_seeds pumpkin_pie", "composter[level=8]": "air",
        "water_cauldron[level=3]": "bucket glass_bottle leather_boots[dyed_color=255] white_banner[banner_patterns=[{pattern:stripe_top,color:red}]] red_shulker_box", "water_cauldron": "potion[potion_contents=water]", "cauldron": "water_bucket lava_bucket potion[potion_contents=water]", "lava_cauldron": "bucket",
        "beehive[honey_level=5]": "shears glass_bottle", "pumpkin": "shears", "jukebox": "music_disc_cat", "lectern": "written_book writable_book", "flower_pot": "poppy", "potted_poppy": "air",
        "respawn_anchor": "glowstone", "respawn_anchor[charges=1]": "air", "chiseled_bookshelf": "book", "decorated_pot": "stick", "lodestone": "compass", "end_portal_frame": "ender_eye", "obsidian": "end_crystal",
        "note_block": "air", "lever": "air stone", "oak_door": "air", "chest": "air stone", "crafting_table": "air", "enchanting_table": "air", "anvil": "air", "bell": "air", "dragon_egg": "air", "sweet_berry_bush[age=3]": "air bone_meal",
        "cave_vines[berries=true]": "air", "target": "air", "oak_sign": "red_dye honeycomb air", "red_bed[part=head]": "air", "suspicious_sand": "brush", "sculk_shrieker": "air", "oak_shelf": "stone air", "water": "bucket glass_bottle lily_pad",
        "lava": "bucket", "powder_snow": "bucket", "vault": "trial_key", "spawner": "pig_spawn_egg",
    }
    for block, items in on.items():
        for i in items.split():
            yield f"{i} on {block}", [f"setblock 0 -60 2 {block}", 1, HAND + i + " $", UP, 1, ("rest", 0.1), 2, ("close",)]
            yield f"{i} on the front of {block}", [f"setblock 0 -60 2 {block}", 1, HAND + i + " $", FACE, 1, ("rest", 0.1), FACE, 2, ("close",)]
            if block in ("water", "lava", "powder_snow"):
                yield f"{i} into {block}", [f"fill 0 -61 1 0 -61 3 {block}", HAND + i + " $", "tp Ann 0.5 -60 0.5 0 50", 1, ("rest", 0.1), ("use",), 2]
    touch = {
        "cow": "bucket wheat lead name_tag[custom_name=x] air", "goat": "bucket wheat", "mooshroom": "bowl shears", "sheep": "shears red_dye", "pig": "carrot saddle", "horse": "saddle golden_apple wheat iron_horse_armor air",
        "donkey": "chest air", "wolf": "bone beef", "cat": "cod", "parrot": "wheat_seeds", "ocelot": "cod", "fox": "sweet_berries", "axolotl": "water_bucket tropical_fish_bucket", "cod": "water_bucket", "tadpole": "water_bucket slime_ball",
        "sulfur_cube": "bucket stone slime_ball", "turtle": "seagrass", "allay": "stick air", "armadillo": "brush spider_eye", "iron_golem": "iron_ingot", "snow_golem": "shears", "creeper": "flint_and_steel fire_charge",
        "zombie_villager": "golden_apple", "villager": "air emerald", "wandering_trader": "air", "piglin": "gold_ingot", "bee": "poppy", "chicken": "wheat_seeds", "strider": "warped_fungus saddle", "camel": "cactus air",
        "copper_golem": "honeycomb iron_axe shears air", "dolphin": "cod", "panda": "bamboo", "llama": "hay_block", "bogged": "shears", "happy_ghast": "snowball white_harness", "nautilus": "pufferfish",
        "armor_stand": "iron_helmet air", "item_frame": "stone air", "glow_item_frame": "clock", "oak_boat": "air", "oak_chest_boat": "air", "minecart": "air", "chest_minecart": "air", "furnace_minecart": "coal", "tnt_minecart": "flint_and_steel",
        "interaction": "air", "mannequin": "air", "leash_knot": "air",
    }
    for kind, items in touch.items():
        more = {"axolotl": ",Air:300s", "zombie_villager": ",active_effects:[{id:weakness,duration:900}]", "item_frame": ",Facing:1b", "glow_item_frame": ",Facing:1b", "iron_golem": ",Health:20f",
                "horse": ",Tame:1b", "donkey": ",Tame:1b", "camel": ",Tame:1b", "strider": "", "bogged": ""}.get(kind, "")
        for i in items.split():
            yield f"{i} for {kind}", [MOB.format(kind, more), 1, HAND + i + " $", ("touch", kind), 2, ("close",)]
            if i != "air":
                yield f"{i} for {kind} twice", [MOB.format(kind, more), 1, HAND + i + " $", ("touch", kind), 1, ("rest", 0.1), ("touch", kind), 2, ("close",)]
    for kind in "cow sheep chicken pig".split():
        food = {"chicken": "wheat_seeds", "pig": "carrot"}.get(kind, "wheat")
        yield f"two of {kind} in love", [MOB.format(kind, "").replace(",NoAI:1b", "").replace("NoAI:1b,", ""), MOB.format(kind, ",Tags:[b]").replace("NoAI:1b,", ""), 1, "execute as @e[type=!player] run data merge entity @s {InLove:600}", 90]
    keen = "sharpness:3 smite:2 knockback:2 fire_aspect:1 looting:3 unbreaking:3 sweeping_edge:3 bane_of_arthropods:3 vanishing_curse:1".split()
    for i in ["iron_sword", "iron_axe", "trident", "mace", "stick", "iron_spear", "air"] + [f"iron_sword[enchantments={{{e}}}]" for e in keen] + ["mace[enchantments={density:3}]", "mace[enchantments={wind_burst:2}]", "trident[enchantments={channeling:1}]"]:
        for kind, more in (("zombie", ""), ("zombie", ",Health:1f"), ("cow", ",equipment:{chest:{id:iron_chestplate,components:{enchantments:{thorns:3,protection:2}}}}"), ("creeper", ",Health:1f")):
            name = f"{i} hits {kind}{' to death' if 'Health' in more else ''}"
            yield name, [MOB.format(kind, more), MOB.format("sheep", "").replace("0.5 -60", "1.3 -60"), 1, HAND + i, ("rest", 0.4), ("hit", kind), 2]
        yield f"{i} hits Bob", ["tp Bob 0.5 -60 2.5", 1, HAND + i, ("rest", 0.4), ("hit", "player"), 2]
        yield f"{i} kills Bob", ["tp Bob 0.5 -60 2.5", "damage Bob 19 generic_kill", ("rest", 0.2), 1, HAND + i, ("rest", 0.4), ("hit", "player"), 2]
        yield f"{i}, falling, hits a zombie", [MOB.format("zombie", ""), 1, HAND + i, ("walk", 0.5, -57.5, 0.5), ("walk", 0.5, -58.5, 0.5), ("walk", 0.5, -59, 0.5), ("rest", 0.3), ("hit", "zombie"), 2]
    for kind in "item_frame painting armor_stand oak_boat minecart end_crystal shulker_bullet fireball leash_knot chest_minecart tnt_minecart interaction".split():
        yield f"a blow to {kind}", [MOB.format(kind, ",Facing:1b,facing:0b" if kind in ("item_frame", "painting") else ""), 1, HAND + "iron_sword", ("rest", 0.4), ("hit", kind), 1, ("rest", 0.4), ("hit", kind), 2]
    worn = "item replace entity Ann armor.chest with iron_chestplate"
    for what, before in {"bare": [], "worn": [worn], "protected": [worn + "[enchantments={protection:4}]"], "thorny": [worn + "[enchantments={thorns:3}]"], "nearly broken": [worn + "[damage=239]"],
                         "sheltered": ["effect give Ann absorption 9 1"], "with a totem": ["item replace entity Ann weapon.offhand with totem_of_undying"],
                         "behind a shield": ["item replace entity Ann weapon.offhand with shield", ("use",), ("click", (0, 0, 0), 1), ("rest", 0.2)], "asleep": ["setblock 0 -60 2 red_bed", UP, 1]}.items():
        for how, blow in {"a blow": "damage Ann 5 mob_attack by @n[type=zombie]", "a deadly blow": "damage Ann 90 mob_attack by @n[type=zombie]", "a shot": "damage Ann 5 arrow by @n[type=arrow] from @n[type=zombie]", "Bob": "damage Ann 5 player_attack by Bob",
                          "a deadly blow of Bob": "damage Ann 90 player_attack by Bob", "fire": "damage Ann 5 on_fire", "a fall": "damage Ann 5 fall", "a blast": "damage Ann 5 explosion", "death": "damage Ann 90 magic", "thirst": "damage Ann 90 starve"}.items():
            yield f"{how} to Ann, {what}", [MOB.format("zombie", ""), "summon arrow 0.5 -58 3.5 {NoGravity:1b}", 1, *before, 1, ("rest", 0.15), blow, 3]
    bow = lambda e: ["item replace entity Ann weapon.offhand with arrow 5", HAND + "bow" + e, ("use",), ("rest", 0.4), ("release",), 12]  # noqa: E731
    for e in ("", "[enchantments={power:2}]", "[enchantments={flame:1}]", "[enchantments={infinity:1}]", "[enchantments={punch:2}]"):
        yield f"bow{e} into the air", bow(e)
        yield f"bow{e} at a zombie", [MOB.format("zombie", ""), 1, *bow(e)]
        yield f"bow{e} kills a zombie", [MOB.format("zombie", ",Health:1f"), 1, *bow(e)]
        yield f"bow{e} at Bob", ["tp Bob 0.5 -60 3.5", 1, *bow(e)]
        yield f"bow{e} at a target", ["setblock 0 -59 5 target", 1, *bow(e)]
    for e in ("", "[enchantments={multishot:1}]", "[enchantments={piercing:2}]", "[enchantments={quick_charge:3}]"):
        load = ["item replace entity Ann weapon.offhand with arrow 5", HAND + "crossbow" + e, ("use",), ("rest", 0.5), ("release",), 1]
        yield f"crossbow{e} loaded", load
        yield f"crossbow{e} at a zombie", [MOB.format("zombie", ",Health:3f"), 1, *load, ("use",), 8]
    for e in ("", "[enchantments={loyalty:3}]", "[enchantments={channeling:1}]", "[enchantments={impaling:3}]"):
        yield f"trident{e} at a zombie", [MOB.format("zombie", ""), 1, HAND + "trident" + e, ("use",), ("rest", 0.4), ("release",), 25]
        yield f"trident{e} at the ground", [HAND + "trident" + e, "tp Ann 0.5 -60 0.5 0 60", ("rest", 0.1), ("use",), ("rest", 0.4), ("release",), 12]
    for e in ("", "[enchantments={unbreaking:1}]"):
        yield f"fishing_rod{e} into the air", [HAND + "fishing_rod" + e, ("use",), 6, ("use",), 2]
        yield f"fishing_rod{e} at a pig", [MOB.format("pig", ""), 1, HAND + "fishing_rod" + e, ("use",), 8, ("use",), 2]
        yield f"fishing_rod{e} at a thing", ["fill 0 -60 2 0 -60 6 stone", "summon item 0.5 -59 2.5 {Item:{id:stone},PickupDelay:32767s}", 1, HAND + "fishing_rod" + e, ("use",), 8, ("use",), 2]
    for b in "stone oak_log diamond_ore coal_ore spawner wheat[age=7] bee_nest cobweb oak_leaves glass ice chest infested_stone tnt[unstable=true] turtle_egg decorated_pot pumpkin grass_block cake".split():
        for i in "netherite_pickaxe[enchantments={efficiency:200}] shears[enchantments={efficiency:200}] netherite_pickaxe[enchantments={efficiency:200,silk_touch:1}] netherite_pickaxe[enchantments={efficiency:200,fortune:3}] iron_pickaxe[enchantments={efficiency:200},damage=249]".split():
            yield f"{b} mined with {i}", [f"setblock 0 -60 2 {b}", HAND + i, 1, ("rest", 0.1), ("dig", (0, -60, 2)), ("rest", 0.05), 2]
    yield "a thing picked up", ["summon item 0.5 -60 0.5 {Item:{id:stone,count:3}}", 3]
    yield "Bob's thing picked up", ["summon item 0.5 -60 0.5 {Item:{id:stone,count:3},Thrower:[I;0,0,0,0]}", 3]
    yield "a thing dropped", [HAND + "stone $", ("drop",), 3]
    yield "hands swapped", [HAND + "stone $", ("swap",), 3]
    yield "an orb", ["summon experience_orb 0.5 -60 0.5 {Value:9}", 4]
    yield "an orb mends", [HAND + "iron_sword[enchantments={mending:1},damage=50]", "summon experience_orb 0.5 -60 0.5 {Value:9}", 4]
    for e in ("speed", "instant_damage", "absorption", "levitation", "invisibility", "oozing", "infested", "wind_charged", "weaving", "hunger", "health_boost"):
        yield f"effect {e}", [f"effect give Ann {e} 1", 2, "damage Ann 2 generic", 25]
    for d in ("the_nether", "the_end"):
        yield f"to {d}", [f"execute in {d} run tp Ann 0.5 90 0.5", 5, "execute in overworld run tp Ann 0.5 -60 0.5", 5]
    yield "a vault opened", ["setblock 0 -60 2 vault", 45, HAND + "trial_key $", UP, 4]
    yield "a recipe", ["recipe give Ann stick", 2]
    yield "to bed", ["setblock 0 -60 2 red_bed[part=foot]", "setblock 0 -60 3 red_bed[part=head]", "time set midnight", 1, UP, 4, "tp Ann 0.5 -60 0.5", 2]
    yield "a cure", [f"summon zombie_villager 0.5 -60 2.5 {{NoAI:1b,Silent:1b,ConversionTime:2}}", "data modify entity @n[type=zombie_villager] ConversionPlayer set from entity Ann UUID", 5]
    yield "a golem made", ["setblock 0 -60 2 snow_block", "setblock 0 -59 2 snow_block", HAND + "carved_pumpkin $", ("click", (0, -59, 2), 1), 2]
    yield "a pig by lightning", [MOB.format("pig", ""), 1, "summon lightning_bolt 0.5 -60 2.5", 4]
    yield "a blast of her own", [MOB.format("zombie", ",Health:2f"), "summon tnt 0.5 -60 3.5 {fuse:2}", "data modify entity @n[type=tnt] owner set from entity Ann UUID", 6]
    yield "a fall", ["tp Ann 0.5 -52 0.5", ("walk", 0.5, -55, 0.5), ("walk", 0.5, -58, 0.5), ("walk", 0.5, -60, 0.5), 3]
    yield "a push away", ["summon wind_charge 0.5 -59.5 0.5 {Motion:[0d,-0.4d,0d]}", 6]
    yield from screens()
    yield "an equipped mob", [MOB.format("pig", ",equipment:{saddle:{id:saddle}}"), 1, ("touch", "pig"), 3, "ride Ann dismount", 2]


def screens():
    """What is done in screens: what lies in the hotbar, where it goes (Java's slots, Bedrock's names of them), what comes out."""
    def screen(name, first, start, items, puts, java, bedrock, out, touch=None, times=1, wait=1):
        # `puts`: (hotbar slot, how many, Java's slot, Bedrock's); `java`, `bedrock`: what is chosen there; `out`: Java's slot, Bedrock's (None: made by what is chosen), how many;
        # `times`: all at once with the shift key.
        clicks = [m for k, n, slot, _ in puts for m in [(start + k, 0, 0), *[(slot, 1, 0)] * n, (start + k, 0, 0)]] + java
        asks = [[["place", n, ["hotbar", k], slot]] for k, n, _, slot in puts]
        if out:
            clicks += [(out[0], 0, 0), (start + 8, 0, 0)] if times == 1 else [(out[0], 0, 1)]
            asks += [bedrock + ([["consume", n, slot] for _, n, _, slot in puts] if bedrock else []) + [["take", out[2], out[1] or "out", ["hotbar", 8]]]]
        else:
            asks += bedrock
        yield name, [*first, *[f"item replace entity Ann hotbar.{i} with {x}" for i, x in enumerate(items)], wait, *([touch or UP, 1, ("rest", 0.1)] if first else []), ("menu", clicks, asks), 1, ("rest", 0.1), ("close",), 2]

    block = lambda b: [f"setblock 0 -60 2 {b}"]  # noqa: E731
    rich = "xp set Ann 30 levels"
    yield from screen("sticks in the hand", [], 36, ["oak_planks 4"], [(0, 1, 1, ["crafting_input", 28]), (0, 1, 3, ["crafting_input", 30])], [], [["craft", "stick"]], (0, None, 4))
    yield from screen("sticks in the hand, all at once", [], 36, ["oak_planks 8"], [(0, 3, 1, ["crafting_input", 28]), (0, 3, 3, ["crafting_input", 30])], [], [["craft", "stick", 3]], (0, None, 12), times=3)
    yield from screen("bread at a table", block("crafting_table"), 37, ["wheat 4"], [(0, 1, i, ["crafting_input", 31 + i]) for i in (1, 2, 3)], [], [["craft", "bread"]], (0, None, 1))
    for b, i, r in (("furnace", "iron_ingot", "iron_ingot_from_smelting_raw_iron"), ("smoker", "cooked_beef", "cooked_beef_from_smoking"), ("blast_furnace", "gold_ingot", "gold_ingot_from_blasting_raw_gold")):
        yield from screen(f"out of a {b}", block(f'{b}{{Items:[{{Slot:2b,id:{i},count:3}}],RecipesUsed:{{"minecraft:{r}":3}}}}'), 30, [], [], [], [], (2, ["furnace_output", 2], 3))
    yield from screen("into a furnace", block("furnace"), 30, ["raw_iron 3", "coal 3"], [(0, 3, 0, ["furnace_ingredient", 0]), (1, 2, 1, ["furnace_fuel", 1])], [], [], None)
    yield from screen("cut", block("stonecutter"), 29, ["smooth_stone 3"], [(0, 1, 0, ["stonecutter_input", 3])], [("button", 0)], [["craft", "smooth_stone_slab_from_smooth_stone_stonecutting"]], (1, None, 2))
    smith = lambda *r: [(k, 1, k, [f"smithing_table_{w}", s]) for k, (w, s) in enumerate((("template", 53), ("input", 51), ("material", 52)))]  # noqa: E731
    yield from screen("cut, all at once", block("stonecutter"), 29, ["smooth_stone 5"], [(0, 4, 0, ["stonecutter_input", 3])], [("button", 0)], [["craft", "smooth_stone_slab_from_smooth_stone_stonecutting", 4]], (1, None, 8), times=4)
    yield from screen("smithed", block("smithing_table"), 31, ["netherite_upgrade_smithing_template", "diamond_sword", "netherite_ingot"], smith(), [], [["craft", "netherite_sword_smithing"]], (3, None, 1))
    yield from screen("trimmed", block("smithing_table"), 31, ["coast_armor_trim_smithing_template", "iron_chestplate", "gold_ingot"], smith(), [], [["craft", "coast_armor_trim_smithing_template_smithing_trim"]], (3, None, 1))
    yield from screen("named", [rich, *block("anvil")], 30, ["iron_sword"], [(0, 1, 0, ["anvil_input", 1])], [("name", "x")], [["name", "x"]], (2, None, 1))
    yield from screen("mended", [rich, *block("anvil")], 30, ["iron_sword[damage=100]", "iron_ingot"], [(0, 1, 0, ["anvil_input", 1]), (1, 1, 1, ["anvil_material", 2])], [], [["name", ""]], (2, None, 1))
    yield from screen("ground", block("grindstone"), 30, ["iron_sword[enchantments={sharpness:3}]"], [(0, 1, 0, ["grindstone_input", 16])], [], [["grind"]], (2, None, 1))
    yield from screen("enchanted", [rich, *block("enchanting_table")], 29, ["iron_sword", "lapis_lazuli 3"], [(0, 1, 0, ["enchanting_input", 14]), (1, 3, 1, ["enchanting_lapis", 15])], [("rest", 0.1), ("button", 0), ("rest", 0.1)],
                      [[["enchant", 0], ["consume", 1, ["enchanting_input", 14]], ["consume", 1, ["enchanting_lapis", 15]], ["place", 1, "out", ["enchanting_input", 14]]]], None)
    yield from screen("woven", block("loom"), 31, ["white_banner", "red_dye"], [(0, 1, 0, ["loom_input", 9]), (1, 1, 1, ["loom_dye", 10])], [("button", 0)], [["loom", "bl"]], (3, None, 1))
    yield from screen("brewed", block("brewing_stand{Items:[{Slot:0b,id:potion,components:{potion_contents:{potion:swiftness}}}]}"), 32, [], [], [], [], (0, ["brewing_result", 1], 1))
    offers = "{maxUses:9,xp:3,buy:{id:emerald,count:2},sell:{id:diamond}}"
    pay = [["beacon", 3, 0], ["destroy", 1, ["beacon_payment", 27]]]  # (Haste, by the number each edition has for it.)
    yield from screen("a beacon's haste", ["fill -1 -61 1 1 -61 3 iron_block", *block("beacon")], 28, ["emerald 2"], [(0, 1, 0, ["beacon_payment", 27])], [("beacon", 2, None)], [pay], None, wait=85)
    yield from screen("out of a chest, all at once", block("chest{Items:[{Slot:3b,id:diamond,count:5}]}"), 54, [], [], [], [], (3, ["container", 3], 5), times=5)
    only = lambda name, first, start, items, java, **k: screen(name + " (Java)", first, start, items, [], java, [], None, **k)  # noqa: E731
    spread = lambda slots, button: [(-999, button, 5), *[(s, button + 1, 5) for s in slots], (-999, button + 2, 5)]  # noqa: E731
    yield from only("spread out", [], 36, ["stone 9"], [(36, 0, 0), *spread((37, 38, 39), 0)])
    yield from only("spread out one by one", [], 36, ["stone 9"], [(36, 0, 0), *spread((37, 38, 39), 4), (36, 0, 0)])
    yield from only("collected", [], 36, ["stone 9", "stone 5", "stone 7"], [(36, 0, 0), (36, 0, 6), (36, 0, 0)])
    yield from only("a grid left full", [], 36, ["oak_planks 4"], [(36, 0, 0), (1, 1, 0), (3, 1, 0)])
    yield from only("a table left full", block("crafting_table"), 37, ["oak_planks 4"], [(37, 0, 0), (1, 1, 0), (4, 1, 0)])
    yield from only("into a bundle", [], 36, ["stone 9", "bundle"], [(36, 0, 0), (37, 0, 0), (38, 0, 0)])
    yield from only("a bundle over things", [], 36, ["stone 9", "bundle"], [(37, 0, 0), (36, 0, 0), (38, 0, 0)])
    yield from only("out of a bundle", [], 36, ["bundle[bundle_contents=[{id:stone,count:3},{id:diamond}]]"], [(36, 1, 0), (38, 0, 0)])
    yield from only("a map copied", block("cartography_table"), 30, ["filled_map[map_id=0]", "map 2"], [(30, 0, 1), (31, 0, 1), (2, 0, 1)])
    yield from only("a map locked", block("cartography_table"), 30, ["filled_map[map_id=0]", "glass_pane"], [(30, 0, 1), (31, 0, 1), (2, 0, 0), (38, 0, 0)])
    yield from only("a book taken off", ["setblock 0 -60 2 lectern[has_book=true]{Book:{id:written_book,components:{written_book_content:{title:x,author:y,pages:[a,b]}}}}"], 0, [], [("button", 2), ("rest", 0.1), ("button", 3)])
    yield from only("a crafter filled", block("crafter"), 36, ["oak_planks 4"], [(36, 0, 0), (0, 1, 0), (3, 1, 0), (36, 0, 0)])
    yield from only("saddled in the screen", ["summon horse 0.5 -60 2.5 {NoAI:1b,Silent:1b,Tame:1b}", ("sneak", 1)], 29, ["saddle", "iron_horse_armor"], [(29, 0, 1), (30, 0, 1)], touch=("touch", "horse"))
    yield from only("more than fits", ["item replace entity Ann hotbar.8 with diamond 64", "setblock 0 -60 2 chest{Items:[{Slot:0b,id:diamond,count:9}]}"], 54, ["diamond 60"], [(0, 0, 1)])
    yield from only("made in creative", ["gamemode creative Ann"], 36, ["stone 3"], [("creative", 37, 1, 5), ("creative", 37, 0, 0), (36, 2, 3), (38, 0, 0), ("creative", -1, 1, 5)])
    yield from only("too dear", block("anvil"), 30, ["iron_sword"], [(30, 0, 1), ("name", "x"), (2, 0, 1)])
    yield from only("a stack named", [rich, *block("anvil")], 30, ["stone 9"], [(30, 0, 1), ("name", "x"), (2, 0, 1)])
    yield from only("a book enchants", [rich, *block("anvil")], 30, ["iron_sword", "enchanted_book[stored_enchantments={sharpness:3}]"], [(30, 0, 1), (31, 0, 1), (2, 0, 1)])
    yield from only("ground, two in one", block("grindstone"), 30, ["iron_sword[damage=99]", "iron_sword[damage=88,enchantments={unbreaking:2}]"], [(30, 0, 1), (31, 0, 1), (2, 0, 1)])
    yield from screen("dropped from the pointer", [], 36, ["diamond 5"], [], [(36, 0, 0), (-999, 0, 0)], [[["take", 5, ["hotbar", 0], ["cursor", 0]]], [["drop", 5, ["cursor", 0]]]], None)
    yield from screen("swapped", [], 36, ["diamond 5", "stick"], [], [(37, 0, 2)], [[["swap", 0, ["hotbar", 1], ["hotbar", 0]]]], None)
    for kind, more in (("villager", "VillagerData:{profession:farmer,level:1,type:plains},"), ("wandering_trader", "")):
        yield from screen(f"bought of a {kind}", [f"summon {kind} 0.5 -60 2.5 {{NoAI:1b,Silent:1b,{more}Offers:{{Recipes:[{offers}]}}}}"], 30, ["emerald 5"], [(0, 2, 0, ["trade2_ingredient1", 4])], [("trade", 0)], [["trade", 0]], (2, None, 1), ("touch", kind))
    yield from screen("bought, all at once", [f"summon villager 0.5 -60 2.5 {{NoAI:1b,Silent:1b,VillagerData:{{profession:farmer,level:1,type:plains}},Offers:{{Recipes:[{offers}]}}}}"], 30, ["emerald 7"], [(0, 6, 0, ["trade2_ingredient1", 4])], [("trade", 0)],
                      [["trade", 0, 3]], (2, None, 3), ("touch", "villager"), times=3)
    yield from screen("smithed at once", block("smithing_table"), 31, ["netherite_upgrade_smithing_template 2", "diamond_sword", "netherite_ingot 2"], smith(), [], [["craft", "netherite_sword_smithing"]], (3, None, 1), times=2)
    yield from screen("out of a chest", block("chest{Items:[{Slot:3b,id:diamond,count:5}]}"), 54, [], [], [], [], (3, ["container", 3], 5))
    yield from screen("into a chest", block("chest"), 54, ["diamond 5"], [(0, 5, 3, ["container", 3])], [], [], None)
    yield from screen("a chest of loot", block('chest{LootTable:"chests/simple_dungeon",LootTableSeed:5L}'), 54, [], [], [], [], None)
    yield from screen("put on", [], 36, ["iron_chestplate[enchantments={protection:1}]"], [(0, 1, 6, ["armor", 1])], [], [], None)
    yield from screen("to the other hand", [], 36, ["shield"], [(0, 1, 45, ["offhand", 1])], [], [], None)
    yield from screen("thrown out of the screen", [], 36, ["diamond 5"], [], [(36, 1, 4)], [[["drop", 5, ["hotbar", 0]]]], None)


def about(acts):
    """What lies in the hand, the block in front and who is there, for COUNTED."""
    last = lambda pattern, other: ([m for a in acts if isinstance(a, str) for m in re.findall(pattern, a)] or [other])[-1]  # noqa: E731
    return {"held": last(r"weapon\.(?:main|off)hand with (?!air)(\w+)", "stone"), "block": last(r"^setblock 0 -60 2 (\w+)", "stone"), "mob": last(r"^summon (?!item )(\w+)", "zombie")}


def pack(jar, folder, *only):
    files = {"pack.mcmeta": {"pack": {"description": "found", "min_format": 129, "max_format": 129}}}
    fn = lambda name, lines: files.__setitem__(f"data/f/function/{name}.mcfunction", "\n".join(lines) + "\n")
    short = {k: f"f.{i}" for i, k in enumerate(SCORES)}
    fn("load", [f"scoreboard objectives add {short[k]} {c}" for k, c in SCORES.items()])
    files["data/minecraft/tags/function/load.json"] = {"values": ["f:load", "f:counted"]}
    things = [about(acts) for _, acts in deeds()]
    fn("counted", [f"scoreboard objectives add f.{k}.{x} minecraft.{k}:minecraft.{x}" for k, of in COUNTED.items() for x in sorted({t[of] for t in things})])
    fn("count", [f"$execute store result storage f:f said[-1].s_{k} int 1 run scoreboard players get @s f.{k}.$({of})" for k, of in COUNTED.items()])
    fn("begin", [f"$scoreboard players set @a f.{k}.$({of}) 0" for k, of in COUNTED.items()])
    at = "storage f:f said[-1]"
    # (Number n of the copies is at x, y, z of chunk c.)
    fn("load", [*files["data/f/function/load.mcfunction"].splitlines(), "scoreboard objectives add f.shot dummy", f"execute in overworld run forceload add {SHELF[0]} 0 {SHELF[0] + LONG * 16 - 1} 0",
                *(f"scoreboard players set #{n} f.shot {n}" for n in {3, 4, 16, *PER})])
    op = lambda *of: [f"scoreboard players operation #{a} f.shot {o} #{b} f.shot" for a, o, b in of]
    fn("shot", ["scoreboard players add #n f.shot 1", f"execute store result {at}.shot int 1 run scoreboard players get #n f.shot", *op(("c", "=", "n")),
                *(x for k, n in zip("xzy", (PER[0], PER[2], PER[1])) for x in op((k, "=", "c"), (k, "%=", n), ("c", "/=", n))),
                *op(("x", "*=", 3), ("y", "*=", 4), ("z", "*=", 4), ("c", "*=", 16), ("x", "+=", "c")),
                *(f"execute store result storage f:f at.{k} int 1 run scoreboard players {'add' if n > 0 else 'remove'} #{k} f.shot {abs(n)}" for k, n in zip("xyz", SHELF)), "function f:copy with storage f:f at"])
    fn("copy", ["$execute in overworld run clone " + " ".join(str(k[i]) for i in (0, 1) for k in FRONT) + " $(x) $(y) $(z) strict"])
    fn("look", [f"data modify {at}.d set from storage f:f deed", f"execute if entity @s[type=player] run data modify {at}.who set from entity @s UUID",
                *(f"data modify {at}.{k} set from entity @s {k}" for k in OF_ALL),
                *(f"execute if entity @s[type=player] store result {at}.s_{k} int 1 run scoreboard players get @s {short[k]}" for k in SCORES), "execute if entity @s[type=player] run function f:count with storage f:f of",
                "tag @s add f.me", "execute at @s as @n[tag=!f.me,distance=..8,type=!marker] run function f:near", "tag @s remove f.me",
                *(f"execute at @s store result {at}.n_{k} int 1 if entity @e[type={t},distance=..8]" for k, t in
                  {"items": "item", "orbs": "experience_orb", "arrows": "#arrows", "all": "!player"}.items()), "function f:shot"])
    fn("near", [f"data modify {at}.near set value {{}}", *(f"data modify {at}.near.{k} set from entity @s {k}" for k in OF_NEAR)])

    # (While everything is made ready for the next deed nothing is written down.)
    def told(name, text, more=()):
        fn(name, [f'execute unless data storage f:f {{deed:""}} run data modify storage f:f said append value {{t:"{text}"}}',
                  'execute unless data storage f:f {deed:""} run function f:look', *more])

    fn("anew", ["execute in overworld run tp Ann 0.5 -60 0.5 0 0", "execute in overworld run tp Bob 20.5 -60 20.5 0 0", "ride Ann dismount", "clear @a", "gamemode survival @a", "effect clear @a", "time set day", "weather clear",
                "execute in overworld run fill -4 -60 -4 6 -50 6 air", "execute in overworld run fill -4 -61 -4 6 -61 6 stone", "execute in overworld run fill -4 -62 -4 6 -62 6 dirt", "effect give @a instant_health 1 9 true", "effect give @a saturation 1 19 true",
                "xp set @a 0 points", "xp set @a 0 levels", "gamerule mob_drops false", "gamerule block_drops false", "gamerule spawn_mobs false", "gamerule random_tick_speed 0", "gamerule natural_health_regeneration false", "gamerule keep_inventory false",
                "recipe take @a *", *(f"scoreboard players set @a {short[k]} 0" for k in SCORES if k not in ("health", "food", "armor", "xp", "level")), "kill @e[type=!player]"])

    for t in only or sorted({*TRIGGERS, *PLAIN} - SILENT):
        files[f"data/f/advancement/{t}.json"] = {"criteria": {"c": {"trigger": t, "conditions": next(iter(criteria(t)))[1]}}, "rewards": {"function": f"f:adv/{t}"}}
        told(f"adv/{t}", t, [] if t in ONCE else [f"advancement revoke @s only f:{t}"])
    if not only:
        with zipfile.ZipFile(jar) as z:
            inner = [n for n in z.namelist() if re.fullmatch(r"META-INF/versions/.*\.jar", n)]
            if inner:
                z = zipfile.ZipFile(io.BytesIO(z.read(inner[0])))
            for n in z.namelist():
                if n.startswith("data/minecraft/enchantment/") and n.endswith(".json"):
                    e = json.loads(z.read(n))
                    run = lambda name: {"effect": {"type": "minecraft:run_function", "function": f"f:ench/{name}"}}
                    fx = e.setdefault("effects", {})
                    fx.setdefault("minecraft:post_attack", []).extend({"enchanted": a, "affected": b, **run(f"{a}_{b}")} for a in WHO for b in WHO)
                    for k in ("hit_block", "projectile_spawned", "location_changed"):
                        fx.setdefault(f"minecraft:{k}", []).append(run(k))
                    files[n] = e
        for name in [f"{a}_{b}" for a in WHO for b in WHO] + ["hit_block", "projectile_spawned", "location_changed"]:
            told(f"ench/{name}", f"enchantment {name}")
    for path, what in files.items():
        path = os.path.join(folder, path)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            f.write(what if isinstance(what, str) else json.dumps(what))
    print(len(files), "files")


def tidy(k, x):
    """What depends on when a tick came, or on dice alone, is left out."""
    if k == "active_effects":
        return sorted(f"{e['id']} {e.get('amplifier', 0)}" for e in x)
    if k in ("Inventory", "equipment", "SelectedItem", "Item", "Passengers"):
        return json.dumps(x, sort_keys=True)
    if k in ("HurtTime", "DeathTime"):
        return int(re.sub(r"\D", "", str(x)) or 0) > 0
    if k in ("Fire", "TicksFrozen"):
        return not str(x).startswith(("0", "-"))
    if isinstance(x, str) and re.fullmatch(r"-?[\d.]+(E-?\d+)?[dfsbL]?", x):
        return round(float(x.rstrip("dfsbL")), 3)
    return x


def shots(world):
    """The blocks of copy number n, as {"block x y z": what stood there}."""
    import world_swap as ws
    path = next(iter(glob.glob(f"{world}/dimensions/minecraft/overworld/region/r.3.0.mca") or glob.glob(f"{world}/region/r.3.0.mca")), None)
    there, land = ws.chunks(path) if path else {}, {}
    for c in range(LONG):
        if read := there.get((SHELF[0] // 16 + c) % 32 + SHELF[2] // 16 * 32):
            chunk = read()
            data = {(b["x"], b["y"], b["z"]): b for b in chunk.get("block_entities", ())}
            land[c] = {int(re.sub(r"\D", "", str(x["Y"]))) * (-1 if str(x["Y"]).startswith("-") else 1): x["block_states"][1] for x in chunk["sections"] if "block_states" in x}, data

    def of(n):
        x, z, y, c = n % PER[0], n // PER[0] % PER[2], n // PER[0] // PER[2] % PER[1], n // PER[0] // PER[2] // PER[1]
        blocks, data = land.get(c, ({}, {}))
        out = {}
        for i in range(48):
            dx, dy, dz = i % 3, i // 3 % 4, i // 12
            bx, by, bz = x * 3 + dx, SHELF[1] + y * 4 + dy, z * 4 + dz
            row, more = blocks.get(by >> 4), data.get((SHELF[0] + c * 16 + bx, by, SHELF[2] + bz))
            more = {k: v for k, v in (more or {}).items() if k not in ("x", "y", "z", "keepPacked", "id")}
            out[f"block {FRONT[0][0] + dx} {FRONT[1][0] + dy} {FRONT[2][0] + dz}"] = (row[(by & 15) * 256 + bz * 16 + bx] if row else None, json.dumps(more, sort_keys=True))
        return out
    return of


def heard(world):
    """What was found, by who (the end of the UUID, 0: no player) and what ran the function, one after another."""
    import world_swap as ws
    out, order, blocks = collections.defaultdict(list), collections.defaultdict(list), shots(world)
    for path in glob.glob(f"{world}/data/f/command_storage.dat") or glob.glob(f"{world}/data/**/*command_storage*f*", recursive=True):
        raw = open(path, "rb").read()
        said = ws.nbt(gzip.decompress(raw) if raw[:2] == b"\x1f\x8b" else raw)
        said = said.get("data", said).get("contents", {}).get("f", {})
        ann = said.get("ann")
        for e in said.get("said", []):
            near = e.pop("near", None)
            flat = {"near": near is not None} | {k: tidy(k, x) for k, x in e.items()} | {f"near.{k}": tidy(k, x) for k, x in (near or {}).items()}
            who = flat.pop("who", None)
            flat |= blocks(int(flat.pop("shot", 0)))
            key = flat.pop("d", ""), "Ann" if who and who == ann else str(who[1][-1] if who else "nobody"), flat.pop("t")
            out[key].append(flat)
            order[key[0]].append(key[2])
    return out, order


def compare(worlds):
    (v, v_order), (f, f_order), *twin = (heard(w) for w in worlds)
    w = twin[0][0] if twin else v
    only, show = os.environ.get("FIELDS", "").split(), int(os.environ.get("SHOW", 2))
    looks, apart, often = 0, collections.defaultdict(list), collections.defaultdict(list)
    # (What only a Java player does is left out where one of them has none.)
    own = [k for k in v.keys() | f.keys() if "(Java)" in k[0]]
    leave = set() if any(k in v for k in own) and any(k in f for k in own) else set(own)
    for key in sorted((v.keys() | f.keys()) - leave, key=str):
        a, a2, b = v.get(key, []), w.get(key, []), f.get(key, [])
        if len(a) != len(b):
            if len(a) == len(a2):
                often[key[2]].append((" ".join(key[:2]), len(a), len(b)))
            continue
        looks += len(a)
        for i, (x, y) in enumerate(zip(a, b)):
            z = a2[i] if len(a2) == len(a) else x
            if "near" in x and "near" in y and (x["near"] or y["near"]) and x["near"] != y["near"]:
                x, y = ({k: q for k, q in e.items() if not k.startswith("near.")} for e in (x, y))
            for k in x.keys() | y.keys():
                if x.get(k) != y.get(k) and x.get(k) == z.get(k) and (not only or k in only):
                    apart[key[2], k].append((" ".join(key[:2]), i, x.get(k), y.get(k)))
    for (t, k), found in sorted(apart.items()):
        print(f"{t}: {k}, {len(found)} times")
        for who, i, x, y in found[:show]:
            print(f"    {who} the {i + 1}th\n      V {x}\n      F {y}")
    for t, l in sorted(often.items()):
        print(f"{t}: not as often: " + ", ".join(f"{who}: {a} and {b}" for who, a, b in l[:max(show, 6)]))
    # The same moments in another order: which of two that came one after the other came later.
    swapped = collections.defaultdict(list)
    for deed, a in v_order.items():
        b = f_order.get(deed, [])
        if a != b and sorted(a) == sorted(b):
            i = next(i for i, (x, y) in enumerate(zip(a, b)) if x != y)
            swapped[a[i], b[i]].append(deed)
    for (x, y), deeds in sorted(swapped.items(), key=lambda s: -len(s[1])):
        print(f"order: {x} comes before {y}, {len(deeds)} times: {'; '.join(deeds[:show])}")
    print(f"looked {looks} times, {len({t for t, _ in apart})} kinds of moments differ, {len(often)} came another number of times")


def every_mob(reports):
    """Every living thing clicked twice with what players carry (`play … -m`; `-m baby` for the young)."""
    items = "air shears red_dye wheat bucket water_bucket lead name_tag[custom_name=x] bone cod carrot wheat_seeds golden_apple golden_dandelion saddle chest brush honeycomb iron_axe iron_ingot flint_and_steel stone stick iron_helmet"
    single = "shears water_bucket saddle iron_axe flint_and_steel iron_helmet brush"
    eggs = sorted(k.removeprefix("minecraft:").removesuffix("_spawn_egg") for k in json.load(open(f"{reports}/registries.json"))["minecraft:item"]["entries"] if k.endswith("_spawn_egg"))
    young = "baby" in sys.argv
    for kind in eggs:
        for i in [*items.split(), f"{kind}_spawn_egg"]:
            yield f"{i} to a {'young ' * young}{kind}", [MOB.format(kind, ",Age:-9999,IsBaby:1b" if young else ""), 1, HAND + i + ("" if i in single else " 3"), ("touch", kind), 1, ("rest", 0.1), ("touch", kind), 2, ("close",)]


def all_blocks(reports):
    return sorted(k.removeprefix("minecraft:") for k in json.load(open(f"{reports}/registries.json"))["minecraft:block"]["entries"])


def every_block(reports):
    """Every block clicked with an empty hand, a stick and a block (`play … -b`)."""
    not_there = "air cave_air void_air water lava moving_piston end_portal end_gateway nether_portal".split()
    for block in all_blocks(reports):
        for i in () if block in not_there else ("air", "stick", "stone 3"):
            yield f"{i} at a {block}", [f"setblock 0 -60 2 {block}", 1, HAND + i, UP, 1, ("rest", 0.1), FACE, 2, ("close",)]


def every_break(reports):
    """Every block mined at a blow (`play … -x`)."""
    for block in all_blocks(reports):
        for i in () if block in ("air", "cave_air", "void_air", "water", "lava", "moving_piston") else ("air", "netherite_pickaxe", "shears"):
            yield f"{block} mined with {i}", ["attribute Ann block_break_speed base set 1024", "gamerule block_drops true", f"setblock 0 -60 2 {block}", 1, HAND + i, ("rest", 0.05), ("dig", (0, -60, 2)), 2, "attribute Ann block_break_speed base reset"]


def every_item(reports):
    """Every item used on the ground and into the air (`play … -i`)."""
    for i in sorted(k.removeprefix("minecraft:") for k in json.load(open(f"{reports}/registries.json"))["minecraft:item"]["entries"] if k != "minecraft:air"):
        yield f"{i} at a stone", [HAND + i, CLICK, 1, ("rest", 0.1), HAND + i, ("use",), 1, ("release",), 2, ("close",)]


def every_fight(reports):
    """Every living thing hit and killed with a sword, an arrow and a snowball (`play … -k`)."""
    sword, arrow = HAND + "iron_sword", ["summon arrow 0.5 -59.8 1.2 {Motion:[0.0,0.0,1.5],Tags:[shot]}", "data modify entity @n[type=arrow] Owner set from entity Ann UUID", 25]
    for kind in sorted(k.removeprefix("minecraft:").removesuffix("_spawn_egg") for k in json.load(open(f"{reports}/registries.json"))["minecraft:item"]["entries"] if k.endswith("_spawn_egg")):
        for state, more in (("", ""), ("dying ", ",Health:1f")):
            yield f"iron_sword at a {state}{kind}", ["time set midnight", MOB.format(kind, more), 1, sword, ("rest", 0.4), ("hit", kind), 1, ("rest", 0.4), ("hit", kind), 25]
            yield f"arrow at a {state}{kind}", ["time set midnight", MOB.format(kind, more), 1, sword, *arrow]
        yield f"snowball at a {kind}", ["time set midnight", MOB.format(kind, ""), 1, HAND + "snowball 3", ("walk", 0.5, -60, 0.6), ("rest", 0.1), ("use",), 10]


def play(v, f, reports, only=()):
    """Both servers' Ann does all of it, in a game that stands still but for the ticks it is given."""
    import concurrent.futures as c
    import pack_play as pp
    pp.tf.Bot.names = {x["protocol_id"]: k.removeprefix("minecraft:") for k, x in json.load(open(f"{reports}/packets.json"))["play"]["clientbound"].items()}
    for reg, x in json.load(open(f"{reports}/registries.json")).items():
        pp.tf.Bot.kinds[reg.removeprefix("minecraft:")] = {e["protocol_id"]: n for n, e in x["entries"].items()}
    pp.javabot.HOST = "127.0.0.1"
    todo = []
    for name, acts in {"-m": every_mob, "-b": every_block, "-i": every_item, "-k": every_fight, "-x": every_break}.get(next((a for a in sys.argv if a in ("-m", "-b", "-i", "-k", "-x")), ""), lambda _: deeds())(reports):
        if name.endswith("(Java)") and (v + f).count(":") - (v != "-") - (f != "-"):
            continue
        if "-o" in sys.argv:
            name, acts = f"{name}, other hand", [a.replace("weapon.mainhand", "weapon.offhand") if isinstance(a, str) else a for a in acts]
        ways = ("1", "3", "creative") if any(isinstance(a, str) and "$" in a for a in acts) else ("",)
        todo += [(f"{name}, {w}".rstrip(", "), [a.replace("$", w if w == "3" else "1") if isinstance(a, str) else a for a in acts], w) for w in ways if not only or name in only]

    def side(i):
        game, rcon, *bedrock = (v, f)[i].split(":")
        if bedrock:
            from bedrock_side import BedrockSide
            s = BedrockSide("bedrock", int(rcon), int(game), int(bedrock[0]), None, ("Ann", "Bob"))
        else:
            s = pp.Side(("vanilla", "flint")[i], int(rcon), int(game), None, ("Ann", "Bob"))
            s.hand = int("-o" in sys.argv)
        s.r.cmd("data modify storage f:f ann set from entity Ann UUID")
        s.r.cmd('data modify storage f:f deed set value ""')
        for name, acts, way in todo:
            if bedrock:
                s.all_told()
            s.back()
            s.r.cmd("function f:anew")
            s.step(2)
            if way == "creative":
                s.r.cmd("gamemode creative Ann")
            s.r.cmd("data modify storage f:f of set value " + json.dumps(about(acts)))
            s.r.cmd("function f:begin with storage f:f of")
            s.r.cmd(f"data modify storage f:f deed set value {json.dumps(name)}")
            for a in acts:
                s.step(a) if isinstance(a, int) else s.do(a)
            s.step(1)
            s.r.cmd('data modify storage f:f deed set value ""')
        s.r.cmd("save-all flush")
        return len(todo)

    with c.ThreadPoolExecutor(2) as pool:
        print(*pool.map(side, [i for i in (0, 1) if (v, f)[i] != "-"]), "things done")


if __name__ == "__main__":
    sys.dont_write_bytecode = True
    if sys.argv[1] == "play":
        play(*sys.argv[2:5], sys.argv[sys.argv.index("-d") + 1].split(";") if "-d" in sys.argv else ())
        sys.exit()
    if sys.argv[1] == "pack":
        pack(*sys.argv[2:])
    else:
        compare(sys.argv[2:])
