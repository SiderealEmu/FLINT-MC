"""What a player on an older Minecraft sees in place of things that version lacks.

Each entry names the closest older relative; a relative that is missing too is looked up in
turn. Blocks keep every property the relative has as well. What counts, in this order: the
same shape to walk on and click at, the same use (a door opens, a leaf breaks like a leaf),
then the same colour.
"""

COLORS = "white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black".split()
WOOD = [
    "planks", "slab", "stairs", "fence", "fence_gate", "door", "trapdoor", "button", "pressure_plate", "sign", "wall_sign",
    "hanging_sign", "wall_hanging_sign", "shelf", "log", "wood", "leaves", "sapling",
]
STAGES = ["", "exposed_", "weathered_", "oxidized_"]

# block: (relative, properties it gets, properties that go by another name)
BLOCKS = {}


def block(name, relative, sets=None, renames=None):
    BLOCKS[name] = (relative, sets or {}, renames or {})


def family(name, slab, stairs, wall=None):
    block(f"{name}_slab", slab)
    block(f"{name}_stairs", stairs)
    if wall:
        block(f"{name}_wall", wall)


def wood(name, relative):
    for part in WOOD:
        block(f"{name}_{part}", f"{relative}_{part}")
    block(f"stripped_{name}_log", f"stripped_{relative}_log")
    block(f"stripped_{name}_wood", f"stripped_{relative}_wood")
    block(f"potted_{name}_sapling", f"potted_{relative}_sapling")


# 1.20.3 to 1.21.1
block("short_grass", "grass")
for s, door in zip(STAGES, ["acacia", "jungle", "warped", "warped"]):
    for w in ["", "waxed_"]:
        block(f"{w}{s}chiseled_copper", f"{w}{s}cut_copper")
        block(f"{w}{s}copper_grate", f"{w}{s}cut_copper")
        block(f"{w}{s}copper_bulb", "redstone_lamp")
        block(f"{w}{s}copper_door", f"{door}_door")
        block(f"{w}{s}copper_trapdoor", f"{door}_trapdoor")
block("crafter", "crafting_table")
block("chiseled_tuff", "tuff")
block("chiseled_tuff_bricks", "chiseled_stone_bricks")
block("polished_tuff", "tuff")
block("tuff_bricks", "stone_bricks")
family("tuff", "stone_slab", "stone_stairs", "stone_brick_wall")
family("polished_tuff", "stone_slab", "stone_stairs", "stone_brick_wall")
family("tuff_brick", "stone_brick_slab", "stone_brick_stairs", "stone_brick_wall")
block("heavy_core", "wither_skeleton_skull")
block("trial_spawner", "spawner")
block("vault", "lodestone")

# 1.21.2 to 1.21.5
wood("pale_oak", "birch")
block("pale_moss_block", "moss_block")
block("pale_moss_carpet", "moss_carpet")
block("pale_hanging_moss", "hanging_roots")
block("creaking_heart", "pale_oak_log")
block("closed_eyeblossom", "white_tulip")
block("open_eyeblossom", "orange_tulip")
block("potted_closed_eyeblossom", "potted_white_tulip")
block("potted_open_eyeblossom", "potted_orange_tulip")
block("resin_block", "orange_concrete")
block("resin_clump", "glow_lichen")
block("resin_bricks", "cut_red_sandstone")
block("chiseled_resin_bricks", "chiseled_red_sandstone")
family("resin_brick", "cut_red_sandstone_slab", "red_sandstone_stairs", "red_sandstone_wall")
block("bush", "fern")
block("firefly_bush", "fern")
block("cactus_flower", "pink_tulip")
block("leaf_litter", "glow_lichen", {"down": "true"})
block("short_dry_grass", "dead_bush")
block("tall_dry_grass", "dead_bush")
block("wildflowers", "pink_petals")
block("test_block", "structure_block")
block("test_instance_block", "structure_block")

# 1.21.6 to 1.21.11
block("dried_ghast", "decorated_pot")
for w in ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry", "bamboo", "crimson", "warped"]:
    block(f"{w}_shelf", f"{w}_trapdoor", {"open": "true"})
for s in STAGES:
    for w in ["", "waxed_"]:
        block(f"{w}{s}copper_bars", "iron_bars")
        block(f"{w}{s}copper_chain", "iron_chain")
        block(f"{w}{s}copper_chest", "chest")
        block(f"{w}{s}copper_golem_statue", "decorated_pot")
        block(f"{w}{s}copper_lantern", "lantern")
        block(f"{w}{s}lightning_rod", "lightning_rod")
block("iron_chain", "chain")
block("copper_torch", "torch")
block("copper_wall_torch", "wall_torch")
del BLOCKS["lightning_rod"]

# 26.1 and 26.2
block("golden_dandelion", "dandelion")
block("potted_golden_dandelion", "potted_dandelion")
block("sulfur", "sandstone")
family("sulfur", "sandstone_slab", "sandstone_stairs", "sandstone_wall")
block("polished_sulfur", "smooth_sandstone")
family("polished_sulfur", "smooth_sandstone_slab", "smooth_sandstone_stairs", "sandstone_wall")
block("sulfur_bricks", "end_stone_bricks")
family("sulfur_brick", "end_stone_brick_slab", "end_stone_brick_stairs", "end_stone_brick_wall")
block("chiseled_sulfur", "chiseled_sandstone")
block("potent_sulfur", "yellow_terracotta")
block("sulfur_spike", "pointed_dripstone")
block("cinnabar", "granite")
family("cinnabar", "granite_slab", "granite_stairs", "granite_wall")
block("polished_cinnabar", "polished_granite")
family("polished_cinnabar", "polished_granite_slab", "polished_granite_stairs", "granite_wall")
block("cinnabar_bricks", "bricks")
family("cinnabar_brick", "brick_slab", "brick_stairs", "brick_wall")
block("chiseled_cinnabar", "chiseled_red_sandstone")

# 26.3
for color, like in {
    "white": "smooth_quartz", "orange": "red_sandstone", "magenta": "purpur", "light_blue": "prismarine_brick", "yellow": "bamboo",
    "lime": "waxed_weathered_cut_copper", "pink": "cherry", "gray": "deepslate_brick", "light_gray": "andesite", "cyan": "waxed_oxidized_cut_copper",
    "purple": "crimson", "blue": "deepslate_tile", "brown": "spruce", "green": "mossy_cobblestone", "red": "mangrove", "black": "nether_brick",
}.items():
    family(f"{color}_wool", f"{like}_slab", f"{like}_stairs")
    family(f"{color}_concrete", f"{like}_slab", f"{like}_stairs")
wood("poplar", "oak")
del BLOCKS["poplar_leaves"]
for color in ["orange", "red", "yellow"]:
    block(f"{color}_poplar_leaves", "oak_leaves")
block("red_shrub", "dead_bush")
block("shelf_mushroom", "cocoa", {"age": "2"})
block("straw_bed", "yellow_bed")

# 26.4
block("brittle_ice", "frosted_ice")
block("ice_crystal", "amethyst_cluster")
block("icicle", "pointed_dripstone")
block("chiseled_packed_ice", "packed_ice")
block("packed_ice_bricks", "packed_ice")
family("packed_ice_brick", "prismarine_brick_slab", "prismarine_brick_stairs", "prismarine_wall")
block("chiseled_soulshale", "dark_prismarine")
block("snow_bricks", "snow_block")
family("snow_brick", "smooth_quartz_slab", "smooth_quartz_stairs", "diorite_wall")
block("polished_calcite", "smooth_quartz")
block("polished_calcite_bricks", "quartz_bricks")
block("calcite_pillar", "quartz_pillar")
family("calcite", "smooth_quartz_slab", "smooth_quartz_stairs", "diorite_wall")
family("polished_calcite", "smooth_quartz_slab", "smooth_quartz_stairs", "diorite_wall")
family("polished_calcite_brick", "quartz_slab", "quartz_stairs", "diorite_wall")

# Items that are not blocks (a block's item follows the block).
ITEMS = {
    "breeze_spawn_egg": "blaze_spawn_egg", "trial_key": "tripwire_hook", "ominous_trial_key": "tripwire_hook",
    "armadillo_scute": "turtle_scute", "turtle_scute": "scute", "armadillo_spawn_egg": "rabbit_spawn_egg",
    "bogged_spawn_egg": "stray_spawn_egg", "bolt_armor_trim_smithing_template": "coast_armor_trim_smithing_template",
    "flow_armor_trim_smithing_template": "coast_armor_trim_smithing_template", "breeze_rod": "blaze_rod",
    "flow_banner_pattern": "globe_banner_pattern", "guster_banner_pattern": "globe_banner_pattern",
    "flow_pottery_sherd": "blade_pottery_sherd", "guster_pottery_sherd": "blade_pottery_sherd", "scrape_pottery_sherd": "blade_pottery_sherd",
    "mace": "blaze_rod", "ominous_bottle": "potion", "wind_charge": "snowball", "wolf_armor": "leather_horse_armor",
    "music_disc_creator": "music_disc_otherside", "music_disc_creator_music_box": "music_disc_otherside", "music_disc_precipice": "music_disc_relic",
    "music_disc_tears": "music_disc_relic", "music_disc_lava_chicken": "music_disc_relic", "music_disc_bounce": "music_disc_relic",
    "music_disc_flurry": "music_disc_relic",
    "bordure_indented_banner_pattern": "globe_banner_pattern", "field_masoned_banner_pattern": "globe_banner_pattern",
    "creaking_spawn_egg": "warden_spawn_egg", "pale_oak_boat": "birch_boat", "pale_oak_chest_boat": "birch_chest_boat",
    "resin_brick": "brick", "blue_egg": "egg", "brown_egg": "egg", "happy_ghast_spawn_egg": "ghast_spawn_egg",
    "copper_nugget": "gold_nugget", "copper_horse_armor": "golden_horse_armor", "copper_golem_spawn_egg": "iron_golem_spawn_egg",
    "netherite_horse_armor": "diamond_horse_armor", "copper_nautilus_armor": "copper_horse_armor", "camel_husk_spawn_egg": "camel_spawn_egg",
    "nautilus_spawn_egg": "dolphin_spawn_egg", "zombie_nautilus_spawn_egg": "dolphin_spawn_egg", "parched_spawn_egg": "skeleton_spawn_egg",
    "sulfur_cube_bucket": "pufferfish_bucket", "sulfur_cube_spawn_egg": "slime_spawn_egg", "poplar_boat": "oak_boat",
    "brittle_ice": "ice", "shelf_mushroom": "brown_mushroom", "poplar_chest_boat": "oak_chest_boat", "frostbite_spawn_egg": "stray_spawn_egg", "ice_ball": "snowball",
}
for c in COLORS:
    ITEMS[f"{c}_bundle"] = "bundle"
    ITEMS[f"{c}_harness"] = "saddle"
    ITEMS[f"{c}_cushion"] = f"{c}_carpet"
for t in ["sword", "pickaxe", "axe", "shovel", "hoe"]:
    ITEMS[f"copper_{t}"] = f"stone_{t}"
for t in ["helmet", "chestplate", "leggings", "boots"]:
    ITEMS[f"copper_{t}"] = f"golden_{t}"
for m in ["wooden", "stone", "copper", "iron", "golden", "diamond", "netherite"]:
    ITEMS[f"{m}_spear"] = "trident"
for m in ["iron", "golden", "diamond", "netherite"]:
    ITEMS[f"{m}_nautilus_armor"] = f"{m}_horse_armor"
for m in [
    "abandoned_camp", "buried_ancient_city", "buried_mineshaft", "buried_treasure", "buried_trial_chambers", "desert_pyramid", "desert_village",
    "jungle_pyramid", "ocean_monument", "plains_village", "savanna_village", "snowy_village", "swamp_hut", "taiga_village", "warm_ocean_ruins",
    "woodland_mansion",
]:
    ITEMS[f"{m}_map"] = "filled_map"

ENTITIES = {
    "bogged": "stray", "breeze": "blaze", "breeze_wind_charge": "snowball", "wind_charge": "snowball", "creaking": "wither_skeleton",
    "ominous_item_spawner": "item", "armadillo": "rabbit", "splash_potion": "potion", "lingering_potion": "potion", "happy_ghast": "ghast",
    "copper_golem": "snow_golem", "mannequin": "armor_stand", "camel_husk": "camel", "nautilus": "dolphin", "zombie_nautilus": "dolphin",
    "parched": "skeleton", "sulfur_cube": "slime", "cushion": "item_frame", "poplar_boat": "oak_boat", "poplar_chest_boat": "oak_chest_boat",
    "frostbite": "stray", "ice_ball": "snowball",
}
for w in ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry", "pale_oak"]:
    ENTITIES[f"{w}_boat"] = "boat"
    ENTITIES[f"{w}_chest_boat"] = "chest_boat"
ENTITIES["bamboo_raft"] = "boat"
ENTITIES["bamboo_chest_raft"] = "chest_boat"

# (Those with nothing after them carry nothing more; `java/older/particle.rs` knows the rest.)
PARTICLES = {
    "block_crumble": "block", "dust_pillar": "block", "dust_plume": "cloud", "gust": "cloud", "gust_emitter_large": "explosion_emitter",
    "gust_emitter_small": "explosion", "small_gust": "cloud", "infested": "crit", "item_cobweb": "crit", "ominous_spawning": "portal",
    "raid_omen": "witch", "trial_omen": "witch", "trial_spawner_detection": "flame", "trial_spawner_detection_ominous": "soul_fire_flame",
    "vault_connection": "enchant", "white_smoke": "smoke", "pale_oak_leaves": "cherry_leaves", "tinted_leaves": "cherry_leaves",
    "firefly": "end_rod", "copper_fire_flame": "flame", "pause_mob_growth": "happy_villager", "reset_mob_growth": "happy_villager",
    "geyser": "cloud", "geyser_base": "cloud", "geyser_plume": "cloud", "geyser_poof": "poof", "noxious_gas": "sneeze",
    "noxious_gas_cloud": "sneeze", "sulfur_bubbles": "bubble", "sulfur_cube_goo": "item_slime", "orange_poplar_leaves": "cherry_leaves",
    "red_poplar_leaves": "cherry_leaves", "yellow_poplar_leaves": "cherry_leaves", "freezing": "snowflake",
}

BLOCK_ENTITIES = {}
MENUS = {"crafter_3x3": "generic_3x3", "jukebox": "generic_9x3"}
EFFECTS = {
    "infested": "unluck", "oozing": "unluck", "raid_omen": "bad_omen", "trial_omen": "bad_omen", "weaving": "unluck", "wind_charged": "unluck",
    "breath_of_the_nautilus": "water_breathing", "freezing": "slowness",
}
STATS = {}
MAP_DECORATIONS = {"trial_chambers": "monument", "abandoned_camp": "target_point", "ancient_city": "monument", "desert_pyramid": "monument", "mineshaft": "target_point", "ocean_ruin_warm": "monument"}
POTIONS = {"infested": "awkward", "oozing": "awkward", "weaving": "awkward", "wind_charged": "awkward", "freezing": "slowness", "long_freezing": "long_slowness"}

# Entries of the registries the server sends (the client has only its own version's).
DYNAMIC = {
    "worldgen/biome": {"pale_garden": "dark_forest", "sulfur_caves": "dripstone_caves", "dappled_forest": "forest", "ice_caves": "frozen_peaks"},
    "damage_type": {"spit": "mob_projectile", "campfire": "in_fire", "wind_charge": "mob_projectile", "ender_pearl": "fall", "mace_smash": "player_attack", "spear": "player_attack", "sulfur_cube_hot": "in_fire"},
    "painting_variant": {},
    "wolf_sound_variant": {}, "wolf_variant": {},
}

# Sounds: the first beginning that fits is replaced, then the result is looked up again.
SOUNDS = [
    ("block.sponge.absorb", "item.bucket.fill"), ("block.sponge.", "block.grass."), ("block.wet_sponge.dries", "block.fire.extinguish"),
    ("block.wet_sponge.", "block.grass."),
    ("block.copper_bulb.turn_", "block.lever.click"), ("block.copper_bulb.", "block.copper."), ("block.copper_door.", "block.iron_door."),
    ("block.copper_grate.", "block.copper."), ("block.copper_trapdoor.", "block.iron_trapdoor."), ("block.crafter.craft", "block.dispenser.dispense"),
    ("block.crafter.fail", "block.dispenser.fail"), ("block.decorated_pot.insert", "block.decorated_pot.hit"),
    ("block.hanging_sign.waxed_interact_fail", "block.sign.waxed_interact_fail"), ("block.polished_tuff.", "block.tuff."), ("block.tuff_bricks.", "block.tuff."),
    ("block.trial_spawner.ambient", ""), ("block.trial_spawner.spawn_mob", "entity.zombie_villager.converted"), ("block.trial_spawner.eject_item", "entity.item.pickup"),
    ("block.trial_spawner.spawn_item", "entity.item.pickup"), ("block.trial_spawner.about_to_spawn_item", "block.beacon.activate"),
    ("block.trial_spawner.ominous_activate", "entity.warden.heartbeat"), ("block.trial_spawner.detect_player", "block.beacon.activate"),
    ("block.trial_spawner.", "block.metal."), ("block.vault.insert_item", "block.lever.click"), ("block.vault.ambient", ""), ("block.vault.eject_item", "entity.item.pickup"),
    ("block.vault.activate", "block.beacon.activate"), ("block.vault.deactivate", "block.beacon.deactivate"), ("block.vault.reject_rewarded_player", "block.dispenser.fail"),
    ("block.vault.", "block.metal."), (".close_shutter", ".hit"), (".open_shutter", ".hit"),
    ("block.cobweb.", "block.wool."), ("block.heavy_core.", "block.netherite_block."),
    ("entity.breeze.idle_", "entity.blaze.ambient"), ("entity.breeze.shoot", "entity.blaze.shoot"), ("entity.breeze.wind_burst", "entity.generic.explode"),
    ("entity.breeze.death", "entity.blaze.death"), ("entity.breeze.hurt", "entity.blaze.hurt"), ("entity.breeze.", "entity.phantom.flap"),
    ("entity.wind_charge.wind_burst", "entity.phantom.flap"), ("entity.wind_charge.throw", "entity.snowball.throw"),
    ("entity.parrot.imitate.breeze", "entity.parrot.imitate.blaze"), ("entity.parrot.imitate.creaking", "entity.parrot.imitate.warden"),
    ("entity.parrot.imitate.bogged", "entity.parrot.imitate.stray"), ("entity.parrot.imitate.frostbite", "entity.parrot.imitate.stray"),
    ("entity.parrot.imitate.parched", "entity.parrot.imitate.skeleton"), ("entity.parrot.imitate.", "entity.parrot.imitate.zombie"),
    ("entity.player.teleport", "entity.enderman.teleport"),
    ("entity.armadillo.brush", "item.brush.brushing.generic"), ("entity.armadillo.scute_drop", "entity.chicken.egg"), ("entity.armadillo.eat", "entity.generic.eat"),
    ("entity.armadillo.hurt_reduced", "entity.turtle.hurt"), ("entity.armadillo.death", "entity.turtle.death"), ("entity.armadillo.hurt", "entity.turtle.hurt"),
    ("entity.armadillo.step", "entity.pig.step"), ("entity.armadillo.", "entity.turtle.shamble"),
    ("entity.bogged.shear", "entity.sheep.shear"), ("entity.bogged.", "entity.stray."), ("entity.donkey.jump", "entity.horse.jump"), ("entity.mule.jump", "entity.horse.jump"),
    ("event.mob_effect.", "event.raid.horn"), ("item.armor.equip_wolf", "item.armor.equip_leather"), ("item.armor.unequip_wolf", "item.armor.equip_leather"),
    ("item.mace.", "block.anvil.land"), ("item.ominous_bottle.dispose", "block.glass.break"), ("item.wolf_armor.damage", "item.shield.block"),
    ("item.wolf_armor.repair", "item.armor.equip_leather"), ("item.wolf_armor.", "item.shield.break"),
    ("music_disc.creator", "music_disc.otherside"), ("music_disc.creator_music_box", "music_disc.otherside"), ("music_disc.", "music_disc.relic"),
    ("block.creaking_heart.hurt", "block.wood.hit"), ("block.creaking_heart.idle", ""), ("block.creaking_heart.spawn", "block.wood.place"), ("block.creaking_heart.", "block.wood."),
    ("block.pale_hanging_moss.", ""), ("block.spawner.", "block.metal."), ("entity.creaking.ambient", "entity.zombie.attack_wooden_door"),
    ("entity.creaking.attack", "entity.iron_golem.attack"), ("entity.creaking.step", "block.wood.step"), ("entity.creaking.", "block.wood.break"),
    ("item.bundle.insert_fail", "item.bundle.insert"), ("ui.hud.bubble_pop", "block.bubble_column.bubble_pop"),
    ("block.eyeblossom.", ""), ("block.resin.", "block.honey_block."), ("block.resin_bricks.", "block.stone."),
    ("block.cactus_flower.", "block.grass."), ("block.deadbush.idle", ""), ("block.firefly_bush.idle", ""), ("block.iron.", "block.metal."),
    ("block.leaf_litter.", "block.grass."), ("block.sand.", ""), ("block.dry_grass.", ""),
    ("entity.wolf_", "entity.wolf."), ("block.dried_ghast.ambient", ""), ("block.dried_ghast.transition", "entity.ghast.ambient"),
    ("block.dried_ghast.", "block.wool."), ("entity.ghastling.spawn", "entity.ghast.ambient"), ("entity.ghastling.", "entity.ghast."),
    ("entity.happy_ghast.harness_goggles_", "item.armor.equip_leather"), ("entity.happy_ghast.equip", "entity.horse.saddle"),
    ("entity.happy_ghast.unequip", "entity.horse.saddle"), ("entity.happy_ghast.riding", ""), ("entity.happy_ghast.", "entity.ghast."),
    ("item.horse_armor.unequip", "entity.horse.armor"), ("item.llama_carpet.unequip", "entity.llama.swag"), ("item.saddle.unequip", "entity.horse.saddle"),
    ("item.lead.break", "entity.leash_knot.break"), ("item.lead.tied", "entity.leash_knot.place"), ("item.lead.untied", "entity.leash_knot.break"),
    ("item.shears.snip", "entity.sheep.shear"),
    ("block.copper_chest_oxidized.", "block.copper_chest."), ("block.copper_chest_weathered.", "block.copper_chest."), ("block.copper_chest.", "block.chest."),
    ("block.copper_golem_statue.", "block.copper."), ("block.shelf.place_item", "entity.item_frame.add_item"), ("block.shelf.take_item", "entity.item_frame.remove_item"),
    ("block.shelf.single_swap", "entity.item_frame.add_item"), ("block.shelf.multi_swap", "entity.item_frame.add_item"),
    ("block.shelf.activate", "block.lever.click"), ("block.shelf.deactivate", "block.lever.click"), ("block.shelf.", "block.wood."),
    ("entity.copper_golem_become_statue", "block.copper.place"), ("entity.copper_golem_oxidized.", "entity.copper_golem."),
    ("entity.copper_golem_weathered.", "entity.copper_golem."), ("entity.copper_golem.death", "entity.iron_golem.death"),
    ("entity.copper_golem.hurt", "entity.iron_golem.hurt"), ("entity.copper_golem.shear", "entity.snow_golem.shear"), ("entity.copper_golem.step", "block.copper.step"),
    ("entity.copper_golem.item_drop", "block.chest.close"), ("entity.copper_golem.no_item_get", "block.chest.open"), ("entity.copper_golem.", "block.copper.hit"),
    ("item.armor.equip_copper", "item.armor.equip_iron"), ("weather.end_flash", ""),
    ("entity.baby_nautilus.", "entity.nautilus."), ("entity.camel_husk.", "entity.camel."), ("entity.nautilus.death", "entity.dolphin.death"),
    ("entity.nautilus.eat", "entity.dolphin.eat"), ("entity.nautilus.hurt", "entity.dolphin.hurt"), ("entity.nautilus.ambient", "entity.dolphin.ambient"),
    ("entity.nautilus.dash", "entity.dolphin.jump"), ("entity.nautilus.riding", ""), ("entity.nautilus.", "entity.dolphin.swim"),
    ("entity.parched.", "entity.skeleton."), ("entity.zombie_horse.angry", "entity.horse.angry"), ("entity.zombie_horse.eat", "entity.horse.eat"),
    ("entity.zombie_nautilus.", "entity.nautilus."), ("item.nautilus_saddle_", "entity.horse.saddle"), ("item.armor.equip_nautilus", "entity.horse.armor"),
    ("item.armor.unequip_nautilus", "entity.horse.armor"), ("item.spear.attack", "entity.player.attack.sweep"), ("item.spear.hit", "item.trident.hit"),
    ("item.spear.lunge_", "item.trident.riptide_1"), ("item.spear.use", "item.trident.throw"), ("item.spear_wood.", "item.spear."),
    ("block.note_block.trumpet", "block.note_block.didgeridoo"),
    ("entity.baby_cat.death", "entity.cat.death"), ("entity.baby_cat.", "entity.cat."), ("entity.baby_chicken.", "entity.chicken."), ("entity.baby_horse.", "entity.horse."),
    ("entity.baby_pig.eat", "entity.pig.eat"), ("entity.baby_pig.", "entity.pig."), ("entity.baby_wolf.", "entity.wolf."), ("entity.cat_royal.", "entity.cat."),
    ("entity.chicken_picky.", "entity.chicken."), ("entity.cow_moody.", "entity.cow."), ("entity.pig.eat", "entity.generic.eat"), ("entity.pig_big.", "entity.pig."), ("entity.pig_mini.", "entity.pig."),
    ("item.golden_dandelion.", "entity.villager.yes"),
    ("block.cinnabar.", "block.stone."), ("block.potent_sulfur.geyser_", "entity.generic.splash"), ("block.potent_sulfur.noxious_gas", "block.fire.extinguish"),
    ("block.potent_sulfur.", "block.stone."), ("block.sulfur.", "block.stone."), ("block.sulfur_spike.", "block.pointed_dripstone."),
    ("entity.small_sulfur_cube.eat", "entity.generic.eat"), ("entity.small_sulfur_cube.", "entity.slime."), ("entity.sulfur_cube.absorb", "entity.item.pickup"),
    ("entity.sulfur_cube.eject", "entity.item.pickup"), ("entity.sulfur_cube.death", "entity.slime.death"), ("entity.sulfur_cube.hurt", "entity.slime.hurt"),
    ("entity.sulfur_cube.jump", "entity.slime.jump"), ("entity.sulfur_cube.", "entity.slime.squish"), ("item.bucket.empty_sulfur_cube", "item.bucket.empty_fish"),
    ("item.bucket.fill_sulfur_cube", "item.bucket.fill_fish"), ("music.overworld.sulfur_caves", "music.overworld.dripstone_caves"),
    ("block.poplar_leaves.ambient", ""), ("block.poplar_leaves.", "block.grass."), ("block.red_shrub.", "block.grass."),
    ("block.shelf_mushroom.bounce", "block.slime_block.fall"), ("block.shelf_mushroom.", "block.fungus."), ("block.straw_bed.break_leave", "block.grass.break"),
    ("block.straw_bed.", "block.grass."), ("entity.cushion.break", "block.wool.break"), ("entity.cushion.place", "block.wool.place"), ("entity.cushion.", "block.wool.hit"),
    ("block.blue_ice.", "block.glass."), ("block.brittle_ice.crack", "block.glass.hit"), ("block.brittle_ice.", "block.glass."), ("block.chiseled_soulshale.", "block.stone."),
    ("block.frosted_ice.", "block.glass."), ("block.ice.ambient", ""), ("block.ice.", "block.glass."), ("block.ice_crystal.ambient", ""),
    ("block.ice_crystal.", "block.amethyst_cluster."), ("block.icicle.", "block.pointed_dripstone."), ("block.packed_ice.", "block.glass."),
    ("entity.drowned.converted_to_zombie", "entity.zombie.converted_to_drowned"), ("entity.frostbite.converted_to_zombie", "entity.zombie.converted_to_drowned"),
    ("entity.frostbite.throw", "entity.snowball.throw"), ("entity.frostbite.", "entity.stray."), ("entity.ice_ball.break", "block.glass.break"),
    ("entity.ice_ball.throw", "entity.snowball.throw"), ("entity.zombie.converted_to_frostbite", "entity.zombie.converted_to_drowned"),
    ("entity.generic.wind_burst", "entity.phantom.flap"),
]
