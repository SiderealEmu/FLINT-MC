//! Every step from 1.18 on, in vanilla's order, with the version that needs it
//! (`DataFixers.addFixers`). Steps for the game client's own files are left out.

use super::items::{component_name, id};
use super::{block_pos, blocks, compound, entities as e, items, level, on, string, text, walk, Do, Do::{All, BlockEntity, Each, Entity, Rename}, Fields, Kind::*};
use crate::nbt::{Compound, Tag};

const CATS: [&str; 11] = ["tabby", "black", "red", "siamese", "british", "calico", "persian", "ragdoll", "white", "jellie", "all_black"];
const EVENTS: &[(&str, &str)] = &[
    ("block_press", "block_activate"),
    ("block_switch", "block_activate"),
    ("block_unpress", "block_deactivate"),
    ("block_unswitch", "block_deactivate"),
    ("drinking_finish", "drink"),
    ("elytra_free_fall", "elytra_glide"),
    ("entity_damaged", "entity_damage"),
    ("entity_dying", "entity_die"),
    ("entity_killed", "entity_die"),
    ("mob_interact", "entity_interact"),
    ("ravager_roar", "entity_roar"),
    ("ring_bell", "block_change"),
    ("shulker_close", "container_close"),
    ("shulker_open", "container_open"),
    ("wolf_shaking", "entity_shake"),
];
const SHARDS: &[(&str, &str)] = &[
    ("pottery_shard_archer", "archer_pottery_shard"),
    ("pottery_shard_prize", "prize_pottery_shard"),
    ("pottery_shard_arms_up", "arms_up_pottery_shard"),
    ("pottery_shard_skull", "skull_pottery_shard"),
];
const SHERDS: &[(&str, &str)] = &[
    ("angler_pottery_shard", "angler_pottery_sherd"),
    ("archer_pottery_shard", "archer_pottery_sherd"),
    ("arms_up_pottery_shard", "arms_up_pottery_sherd"),
    ("blade_pottery_shard", "blade_pottery_sherd"),
    ("brewer_pottery_shard", "brewer_pottery_sherd"),
    ("burn_pottery_shard", "burn_pottery_sherd"),
    ("danger_pottery_shard", "danger_pottery_sherd"),
    ("explorer_pottery_shard", "explorer_pottery_sherd"),
    ("friend_pottery_shard", "friend_pottery_sherd"),
    ("heart_pottery_shard", "heart_pottery_sherd"),
    ("heartbreak_pottery_shard", "heartbreak_pottery_sherd"),
    ("howl_pottery_shard", "howl_pottery_sherd"),
    ("miner_pottery_shard", "miner_pottery_sherd"),
    ("mourner_pottery_shard", "mourner_pottery_sherd"),
    ("plenty_pottery_shard", "plenty_pottery_sherd"),
    ("prize_pottery_shard", "prize_pottery_sherd"),
    ("sheaf_pottery_shard", "sheaf_pottery_sherd"),
    ("shelter_pottery_shard", "shelter_pottery_sherd"),
    ("skull_pottery_shard", "skull_pottery_sherd"),
    ("snort_pottery_shard", "snort_pottery_sherd"),
];
const GRASS: &[(&str, &str)] = &[("grass", "short_grass")];
const SCUTE: &[(&str, &str)] = &[("scute", "turtle_scute")];
const CHAIN: &[(&str, &str)] = &[("chain", "iron_chain")];
const MAPS: &[(&str, &str)] = &[
    ("ocean_explorer_map", "ocean_monument_map"),
    ("swamp_explorer_map", "swamp_hut_map"),
    ("trial_explorer_map", "buried_trial_chambers_map"),
    ("woodland_explorer_map", "woodland_mansion_map"),
    ("jungle_explorer_map", "jungle_pyramid_map"),
];

/// The names of items (with the version they changed in) for the statistics.
pub const ITEM_NAMES: [(i32, &[(&str, &str)]); 6] = [(3438, SHARDS), (3447, SHERDS), (3692, GRASS), (3800, SCUTE), (4541, CHAIN), (5012, MAPS)];
pub const BLOCK_NAMES: [(i32, &[(&str, &str)]); 2] = [(3692, GRASS), (4541, CHAIN)];

pub const STEPS: &[(i32, Do)] = &[
    (2967, All(WorldGen, level::structure_settings)),
    (2970, All(Chunk, blocks::configured_structures)),
    (3077, All(Chunk, blocks::ignored_light)),
    (3084, Rename(EventName, EVENTS)),
    (3086, Entity("cat", |c| e::variant(c, "CatType", &CATS, Some("tabby")))),
    (3087, Entity("frog", |c| e::variant(c, "Variant", &["temperate", "warm", "cold"], None))),
    (3090, Entity("painting", |c| {
        c.rename("Motive", "variant");
        c.rename("Facing", "facing");
    })),
    (3093, Entity("goat", |c| {
        c.insert("HasLeftHorn", Tag::Byte(1));
        c.insert("HasRightHorn", Tag::Byte(1));
    })),
    (3094, All(Item, |i| tag_of(i, &["goat_horn"], |t| {
        const SOUNDS: [&str; 8] = ["ponder", "sing", "seek", "feel", "admire", "call", "yearn", "dream"];
        let n = t.number("SoundVariant", 0.0) as i32 as usize;
        t.remove("SoundVariant");
        t.insert("instrument", string(format!("minecraft:{}_goat_horn", SOUNDS.get(n).unwrap_or(&"ponder"))));
    }))),
    (3097, All(Item, |i| tag_of(i, &["writable_book", "written_book"], |t| t.drop_all(&["filtered_title", "filtered_pages"])))),
    (3097, BlockEntity("sign", |c| c.drop_all(&["FilteredText1", "FilteredText2", "FilteredText3", "FilteredText4"]))),
    (3097, Entity("cat", |c| {
        if c.str("variant") == Some("minecraft:british") {
            c.insert("variant", string("minecraft:british_shorthair"));
        }
    })),
    (3097, All(PoiChunk, blocks::no_unemployed)),
    (3108, All(Chunk, blocks::blending_overworld_only)),
    (3209, All(Item, spawn_egg)),
    (3322, All(super::Kind::Entity, e::effect_factors)),
    (3322, All(Player, e::effect_factors)),
    (3322, All(Item, |i| tag_of(i, &items::POTIONS, e::effect_factors))),
    (3438, BlockEntity("suspicious_sand", |c| c.insert("id", string("minecraft:brushable_block")))),
    (3438, BlockEntity("brushable_block", |c| {
        c.rename("loot_table", "LootTable");
        c.rename("loot_table_seed", "LootTableSeed");
    })),
    (3438, Rename(ItemName, SHARDS)),
    (3439, BlockEntity("sign", e::sign_sides)),
    (3439, BlockEntity("hanging_sign", e::sign_sides)),
    (3440, All(WorldGen, level::overworld_preset)),
    (3440, All(Level, |l| level::no_feature(l, "update_1_20"))),
    (3447, Rename(ItemName, SHERDS)),
    (3448, BlockEntity("decorated_pot", |c| c.rename("shards", "sherds"))),
    (3450, All(Chunk, blocks::fewer_statuses)),
    (3451, All(Chunk, blocks::light)),
    (3459, All(Level, level::dragon_fight)),
    (3564, BlockEntity("sign", e::sign_filtered)),
    (3564, BlockEntity("hanging_sign", e::sign_filtered)),
    (3565, All(Saved("random_sequences"), level::sequences)),
    (3566, All(Saved("scoreboard"), level::display_slots)),
    (3568, BlockEntity("beacon", e::beacon_effects)),
    (3568, Entity("mooshroom", e::mooshroom_stew)),
    (3568, Entity("arrow", |c| e::effects(c, "CustomPotionEffects", "custom_potion_effects"))),
    (3568, Entity("area_effect_cloud", |c| e::effects(c, "Effects", "effects"))),
    (3568, All(super::Kind::Entity, |c| e::effects(c, "ActiveEffects", "active_effects"))),
    (3568, All(Player, |c| e::effects(c, "ActiveEffects", "active_effects"))),
    (3568, All(Item, e::item_effects)),
    (3683, Entity("tnt", e::tnt)),
    (3685, Entity("trident", |c| c.rename("Trident", "item"))),
    (3685, Entity("arrow", e::arrow)),
    (3685, Entity("spectral_arrow", e::spectral_arrow)),
    (3692, Rename(BlockName, GRASS)),
    (3692, Each(State, |t| blocks::state_name(t, GRASS))),
    (3692, Each(FlatState, |t| blocks::flat_state_name(t, GRASS))),
    (3692, Rename(ItemName, GRASS)),
    (3800, Rename(ItemName, SCUTE)),
    (3803, All(Item, |i| i.inner("tag", |t| {
        for k in ["Enchantments", "StoredEnchantments"] {
            t.each(k, |e| e.change("id", |mut id| {
                super::rename(&mut id, &[("sweeping", "sweeping_edge")]);
                id
            }));
        }
    }))),
    (3807, All(Saved("map"), level::map_banner_pos)),
    (3808, Entity("horse", |c| e::body_armor(c, "ArmorItem", true))),
    (3808, Entity("llama", |c| e::body_armor(c, "DecorItem", false))),
    (3808, Entity("trader_llama", |c| e::body_armor(c, "DecorItem", false))),
    (3809, Entity("llama", e::chest_slots)),
    (3809, Entity("trader_llama", e::chest_slots)),
    (3809, Entity("mule", e::chest_slots)),
    (3809, Entity("donkey", e::chest_slots)),
    (3812, Entity("wolf", e::wolf_health)),
    (3813, All(super::Kind::Entity, entity_positions)),
    (3813, BlockEntity("beehive", |c| c.rename_with("FlowerPos", "flower_pos", block_pos))),
    (3813, BlockEntity("end_gateway", |c| c.rename_with("ExitPortal", "exit_portal", block_pos))),
    (3813, All(Saved("map"), level::map_marks)),
    (3813, All(Item, |i| tag_of(i, &["compass"], |t| t.change("LodestonePos", block_pos)))),
    (3814, All(Item, |i| i.inner("tag", |t| t.each("AttributeModifiers", |m| m.change("AttributeName", jump_strength))))),
    (3814, All(super::Kind::Entity, |c| c.each("Attributes", |a| a.change("Name", jump_strength)))),
    (3814, All(Player, |c| c.each("Attributes", |a| a.change("Name", jump_strength)))),
    (3818, BlockEntity("beehive", e::beehive)),
    (3818, BlockEntity("banner", e::banner)),
    (3818, Entity("arrow", e::arrow_potion)),
    (3818, Each(Particle, e::particle)),
    (3818, All(Item, items::components)),
    (3818, Entity("area_effect_cloud", e::cloud_potion)),
    (3820, BlockEntity("skull", e::skull)),
    (3820, All(Components, items::lodestone_target)),
    (3825, All(Item, items::game_names)),
    (3825, BlockEntity("banner", e::ominous_banner)),
    (3825, BlockEntity("trial_spawner", e::trial_config)),
    (3828, All(Trade, e::empty_trade)),
    (3833, BlockEntity("brushable_block", e::empty_brushable)),
    (3939, All(Level, |l| level::no_feature(l, "update_1_21"))),
    (3945, All(Item, e::item_modifiers)),
    (3945, All(super::Kind::Entity, e::attributes)),
    (3945, All(Player, e::attributes)),
    (3945, BlockEntity("jukebox", e::jukebox)),
    (4054, BlockEntity("banner", |c| c.inner("components", items::ominous_rarity))),
    (4054, All(Item, |i| {
        if id(i) == "white_banner" {
            i.inner("components", items::ominous_rarity);
        }
    })),
    (4055, All(Components, |c| {
        c.inner("minecraft:attribute_modifiers", |a| a.each("modifiers", |m| m.change("type", |t| t.as_str().and_then(e::no_prefix).map_or(t, Tag::String))))
    })),
    (4055, All(super::Kind::Entity, |c| e::attribute_names(c, e::no_prefix))),
    (4055, All(Player, |c| e::attribute_names(c, e::no_prefix))),
    (4059, All(Components, items::food)),
    (4061, BlockEntity("trial_spawner", e::trial_config_name)),
    (4064, All(Components, |c| {
        c.rename_with("minecraft:fire_resistant", "minecraft:damage_resistant", |_| compound([("types", string("#minecraft:is_fire"))]))
    })),
    (4067, All(super::Kind::Entity, e::boat)),
    (4067, All(Level, |l| level::no_feature(l, "bundle"))),
    (4068, All(Components, |c| {
        if let Some(l) = c.remove("minecraft:lock").and_then(items::lock) {
            c.insert("minecraft:lock", l);
        }
    })),
    (4068, All(super::Kind::BlockEntity, e::block_lock)),
    (4081, Entity("salmon", |c| {
        if c.str("type") != Some("large") {
            c.insert("type", string("medium"));
        }
    })),
    (4173, Entity("tnt_minecart", |c| c.rename("TNTFuse", "fuse"))),
    (4175, All(Components, |c| {
        c.inner("minecraft:equippable", |e| e.rename("model", "asset_id"));
        c.change("minecraft:custom_model_data", |n| compound([("floats", walk::list(vec![Tag::Float(n.as_f64().unwrap_or(0.0) as f32)]))]));
    })),
    (4176, All(super::Kind::BlockEntity, |c| no_broken_lock(c, "lock"))),
    (4176, All(Components, |c| no_broken_lock(c, "minecraft:lock"))),
    (4180, All(Level, |l| level::no_feature(l, "winter_drop"))),
    (4181, BlockEntity("furnace", e::furnace)),
    (4181, BlockEntity("smoker", e::furnace)),
    (4181, BlockEntity("blast_furnace", e::furnace)),
    (4187, Entity("villager", |c| e::follow_range(c, 48.0, 16.0))),
    (4187, Entity("bee", |c| e::follow_range(c, 48.0, 16.0))),
    (4187, Entity("allay", |c| e::follow_range(c, 48.0, 16.0))),
    (4187, Entity("llama", |c| e::follow_range(c, 40.0, 16.0))),
    (4187, Entity("piglin_brute", |c| e::follow_range(c, 16.0, 12.0))),
    (4187, Entity("warden", |c| e::follow_range(c, 16.0, 24.0))),
    (4290, Each(Text, text::unflatten)),
    // (Vanilla does not look at the flags of what an old hover showed.)
    (4291, All(Text, text::flags)),
    (4291, All(Text, text::legacy_hover)),
    (4292, All(Text, text::events)),
    (4293, All(super::Kind::Entity, e::drop_chances)),
    (4294, All(State, |c| {
        blocks::property(c, "creaking_heart", "active", "creaking_heart_state", |v| if v == "true" { "awake" } else { "uprooted" }.into())
    })),
    (4296, Entity("area_effect_cloud", |c| c.insert("potion_duration_scale", Tag::Float(0.25)))),
    (4297, All(Saved("chunks"), level::forced_chunks)),
    (4299, All(Item, items::bucket_variants)),
    (4300, All(super::Kind::Entity, e::saddle)),
    (4301, All(super::Kind::Entity, e::equipment)),
    (4303, All(super::Kind::Entity, e::fall_distance)),
    (4303, All(Player, e::fall_distance)),
    (4305, All(State, |c| blocks::property(c, "test_block", "test_block_mode", "mode", |v| v.to_string()))),
    (4306, Entity("potion", e::thrown_potion)),
    (4307, All(Components, items::tooltip)),
    (4309, All(Saved("raids"), level::raids)),
    (4309, All(Saved("chunks"), level::ticket_pos)),
    (4312, All(Player, e::player_equipment)),
    (4314, All(Player, e::player_pos)),
    (4314, All(super::Kind::Entity, entity_inline_positions)),
    (4420, Entity("area_effect_cloud", |c| c.rename("Particle", "custom_particle"))),
    (4424, All(Level, |l| level::no_feature(l, "locator_bar"))),
    (4424, All(Player, e::locator_style)),
    (4424, All(super::Kind::Entity, e::locator_style)),
    (4535, Entity("copper_golem", |c| {
        c.change("weather_state", |t| {
            string(match t.as_f64().unwrap_or(0.0) as i32 {
                1 => "exposed",
                2 => "weathered",
                3 => "oxidized",
                _ => "unaffected",
            })
        })
    })),
    (4537, All(Chunk, blocks::light)),
    (4541, Rename(BlockName, CHAIN)),
    (4541, Each(State, |t| blocks::state_name(t, CHAIN))),
    (4541, Each(FlatState, |t| blocks::flat_state_name(t, CHAIN))),
    (4541, Rename(ItemName, CHAIN)),
    (4544, All(Level, level::world_border)),
    (4548, All(Level, level::spawn)),
    (4548, All(Player, e::player_respawn)),
    (4649, All(Components, |c| {
        c.inner("minecraft:consumable", |c| {
            if c.str("animation") == Some("spear") {
                c.insert("animation", string("trident"));
            }
        })
    })),
    (4657, All(Saved("world_border"), level::border_warning)),
    (4658, All(Level, level::game_rules)),
    (4763, Entity("villager", |c| c.insert("VillagerDataFinalized", Tag::Byte(1)))),
    (4763, Entity("zombie_villager", |c| c.insert("VillagerDataFinalized", Tag::Byte(1)))),
    (4766, All(Level, level::clocks)),
    (4769, Rename(Recipe, RECIPES)),
    (4771, All(Level, level::difficulty)),
    (4771, All(Level, level::prepare_files)),
    (4885, All(Components, |c| blocks::no_bed(c, "minecraft:block_entity_data"))),
    (4885, Entity("falling_block", |c| blocks::no_bed(c, "TileEntityData"))),
    (4885, All(Structure, |c| c.each("blocks", |b| blocks::no_bed(b, "nbt")))),
    (4885, All(Chunk, blocks::no_beds)),
    (4888, All(Components, |c| {
        c.each("minecraft:attribute_modifiers", |m| m.change("type", |t| t.as_str().and_then(e::name_tag).map_or(t, Tag::String)))
    })),
    (4888, All(super::Kind::Entity, |c| e::attribute_names(c, e::name_tag))),
    (4888, All(Player, |c| e::attribute_names(c, e::name_tag))),
    (4996, All(Components, |c| c.change("minecraft:pot_decorations", items::pot_sides))),
    (4996, BlockEntity("decorated_pot", |c| {
        let old = c.remove("sherds").unwrap_or_else(|| walk::list(vec![]));
        c.insert("sherds", items::pot_sides(old));
    })),
    (5002, BlockEntity("sign", |c| c.insert("allow_op_features", Tag::Byte(1)))),
    (5002, BlockEntity("hanging_sign", |c| c.insert("allow_op_features", Tag::Byte(1)))),
    (5006, All(State, |c| {
        c.rename("Name", "id");
        c.rename("Properties", "properties");
    })),
    (5007, All(Components, |c| component_name(c, "swing_animation", &["attack_animation", "interact_animation"]))),
    (5008, All(Item, items::explorer_maps)),
    (5008, All(Components, |c| component_name(c, "map_color", &[]))),
    (5009, All(Chunk, blocks::blending_heights)),
    (5012, Rename(ItemName, MAPS)),
    (5013, All(Chunk, blocks::terrain_status)),
    (5014, All(Components, |c| c.drop_all(&["minecraft:block_transformer"]))),
    (5016, All(Item, items::unfilled_treasure_map)),
    (5116, All(Chunk, blocks::noise_biomes)),
    (5122, All(Chunk, blocks::blending)),
    (5123, Rename(Fluid, &[("flowing_water", "water"), ("flowing_lava", "lava")])),
    (5125, All(Components, sounds)),
    (5138, All(Chunk, blocks::heightmaps)),
];

fn tag_of(item: &mut Compound, of: &[&str], f: impl FnOnce(&mut Compound)) {
    if of.contains(&id(item)) {
        item.inner("tag", f);
    }
}

/// `ItemStackSpawnEggFix`.
fn spawn_egg(item: &mut Compound) {
    const EGGS: [&str; 49] = [
        "bat", "blaze", "cave_spider", "chicken", "cow", "creeper", "donkey", "elder_guardian", "ender_dragon", "enderman", "endermite",
        "evocation_illager", "ghast", "guardian", "horse", "husk", "iron_golem", "llama", "magma_cube", "mooshroom", "mule", "ocelot", "pufferfish",
        "parrot", "pig", "polar_bear", "rabbit", "sheep", "shulker", "silverfish", "skeleton", "skeleton_horse", "slime", "snow_golem", "spider", "squid",
        "stray", "turtle", "vex", "villager", "vindication_illager", "witch", "wither", "wither_skeleton", "wolf", "zombie", "zombie_horse",
        "zombie_pigman", "zombie_villager",
    ];
    if id(item) != "pig_spawn_egg" {
        return;
    }
    let of = item.compound("tag").and_then(|t| t.compound("EntityTag")).and_then(|t| t.str("id")).map(|i| walk::short(i).to_string());
    if let Some(of) = of {
        let of = if EGGS.contains(&of.as_str()) { of } else { "pig".into() };
        item.insert("id", string(format!("minecraft:{of}_spawn_egg")));
    }
}

/// `BlockPosFormatAndRenamesFix`.
fn entity_positions(c: &mut Compound) {
    let fields: &[(&str, &str)] = match id(c) {
        "bee" => &[("HivePos", "hive_pos"), ("FlowerPos", "flower_pos")],
        "end_crystal" => &[("BeamTarget", "beam_target")],
        "wandering_trader" => &[("WanderTarget", "wander_target")],
        "witch" | "ravager" | "pillager" | "illusioner" | "evoker" | "vindicator" => &[("PatrolTarget", "patrol_target")],
        _ => &[],
    };
    for (old, new) in fields.iter().chain(&[("Leash", "leash")]) {
        c.rename_with(old, new, block_pos);
    }
}

/// `InlineBlockPosFormatFix`.
fn entity_inline_positions(c: &mut Compound) {
    e::sleeping_pos(c);
    match id(c) {
        "vex" => {
            c.rename("LifeTicks", "life_ticks");
            super::inline_pos(c, ["BoundX", "BoundY", "BoundZ"], "bound_pos");
        }
        "phantom" => {
            c.rename("Size", "size");
            super::inline_pos(c, ["AX", "AY", "AZ"], "anchor_pos");
        }
        "turtle" => e::turtle_pos(c),
        "item_frame" | "glow_item_frame" | "painting" | "leash_knot" => super::inline_pos(c, ["TileX", "TileY", "TileZ"], "block_pos"),
        _ => {}
    }
}

fn jump_strength(mut t: Tag) -> Tag {
    super::rename(&mut t, &[("horse.jump_strength", "generic.jump_strength")]);
    t
}

fn no_broken_lock(c: &mut Compound, field: &str) {
    if c.get(field).is_some_and(items::broken_lock) {
        c.remove(field);
    }
}

/// `DefaultComponentSoundRemainderFix`: sounds that went without saying.
fn sounds(c: &mut Compound) {
    for (component, field, sound) in [
        ("equippable", "equip_sound", "item.armor.equip_generic"),
        ("equippable", "shearing_sound", "item.shears.snip"),
        ("consumable", "sound", "entity.generic.eat"),
    ] {
        c.change(&format!("minecraft:{component}"), |mut t| {
            on(&mut t, |c| {
                if c.get(field).is_none() {
                    c.insert(field, string(format!("minecraft:{sound}")));
                }
            });
            t
        });
    }
}

/// `StonecutterRecipeRenameFix`.
pub const RECIPES: &[(&str, &str)] = &[
    ("chiseled_stone_bricks_stone_from_stonecutting", "chiseled_stone_bricks_from_stone_stonecutting"),
    ("end_stone_brick_slab_from_end_stone_brick_stonecutting", "end_stone_brick_slab_from_end_stone_bricks_stonecutting"),
    ("end_stone_brick_stairs_from_end_stone_brick_stonecutting", "end_stone_brick_stairs_from_end_stone_bricks_stonecutting"),
    ("end_stone_brick_wall_from_end_stone_brick_stonecutting", "end_stone_brick_wall_from_end_stone_bricks_stonecutting"),
    ("mossy_stone_brick_slab_from_mossy_stone_brick_stonecutting", "mossy_stone_brick_slab_from_mossy_stone_bricks_stonecutting"),
    ("mossy_stone_brick_stairs_from_mossy_stone_brick_stonecutting", "mossy_stone_brick_stairs_from_mossy_stone_bricks_stonecutting"),
    ("mossy_stone_brick_wall_from_mossy_stone_brick_stonecutting", "mossy_stone_brick_wall_from_mossy_stone_bricks_stonecutting"),
    ("prismarine_brick_slab_from_prismarine_stonecutting", "prismarine_brick_slab_from_prismarine_bricks_stonecutting"),
    ("prismarine_brick_stairs_from_prismarine_stonecutting", "prismarine_brick_stairs_from_prismarine_bricks_stonecutting"),
    ("quartz_slab_from_stonecutting", "quartz_slab_from_quartz_block_stonecutting"),
    ("stone_brick_walls_from_stone_stonecutting", "stone_brick_wall_from_stone_stonecutting"),
];
/// Advancements that got other names, and the version they changed in.
pub const ADVANCEMENTS: [(i32, &[(&str, &str)]); 2] = [
    (4311, &[("nether/use_lodestone", "adventure/use_lodestone")]),
    (
        4769,
        &[
            ("recipes/building_blocks/chiseled_stone_bricks_stone_from_stonecutting", "recipes/building_blocks/chiseled_stone_bricks_from_stone_stonecutting"),
            ("recipes/building_blocks/end_stone_brick_slab_from_end_stone_brick_stonecutting", "recipes/building_blocks/end_stone_brick_slab_from_end_stone_bricks_stonecutting"),
            ("recipes/building_blocks/end_stone_brick_stairs_from_end_stone_brick_stonecutting", "recipes/building_blocks/end_stone_brick_stairs_from_end_stone_bricks_stonecutting"),
            ("recipes/decorations/end_stone_brick_wall_from_end_stone_brick_stonecutting", "recipes/decorations/end_stone_brick_wall_from_end_stone_bricks_stonecutting"),
            ("recipes/building_blocks/mossy_stone_brick_slab_from_mossy_stone_brick_stonecutting", "recipes/building_blocks/mossy_stone_brick_slab_from_mossy_stone_bricks_stonecutting"),
            ("recipes/building_blocks/mossy_stone_brick_stairs_from_mossy_stone_brick_stonecutting", "recipes/building_blocks/mossy_stone_brick_stairs_from_mossy_stone_bricks_stonecutting"),
            ("recipes/building_blocks/mossy_stone_brick_wall_from_mossy_stone_brick_stonecutting", "recipes/decorations/mossy_stone_brick_wall_from_mossy_stone_bricks_stonecutting"),
            ("recipes/building_blocks/prismarine_brick_slab_from_prismarine_stonecutting", "recipes/building_blocks/prismarine_brick_slab_from_prismarine_bricks_stonecutting"),
            ("recipes/building_blocks/prismarine_brick_stairs_from_prismarine_stonecutting", "recipes/building_blocks/prismarine_brick_stairs_from_prismarine_bricks_stonecutting"),
            ("recipes/building_blocks/quartz_slab_from_stonecutting", "recipes/building_blocks/quartz_slab_from_quartz_block_stonecutting"),
            ("recipes/decorations/stone_brick_walls_from_stone_stonecutting", "recipes/decorations/stone_brick_wall_from_stone_stonecutting"),
        ],
    ),
];
