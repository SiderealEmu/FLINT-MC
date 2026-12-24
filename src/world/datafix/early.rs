//! The steps from 1.14 to 1.17 (`DataFixers.addFixers`) for structure templates: data packs
//! still bring files that old, while worlds do not (see `OLDEST`). Only what a template can
//! hold is here: blocks, their data, entities and items. Of the steps to 1.14 there are the
//! names of blocks: a file that does not say its version goes through them, too.

use super::items::id;
use super::{blocks, compound, on, rename, string, walk, Do, Do::{All, BlockEntity, Each, Entity, Rename}, Fields, Kind::*};
use crate::nbt::{Compound, Tag};

type Names = &'static [(&'static str, &'static str)];

const SHULKER: Names = &[("purple_shulker_box", "shulker_box")];
const SEAGRASS: Names = &[("sea_grass", "seagrass"), ("tall_sea_grass", "tall_seagrass")];
const PRISMARINE: Names = &[("prismarine_bricks_slab", "prismarine_brick_slab"), ("prismarine_bricks_stairs", "prismarine_brick_stairs")];
const KELP: Names = &[("kelp_top", "kelp"), ("kelp", "kelp_plant")];
const MELON: Names = &[("melon_block", "melon")];
const BARK: Names = &[
    ("portal", "nether_portal"),
    ("oak_bark", "oak_wood"),
    ("spruce_bark", "spruce_wood"),
    ("birch_bark", "birch_wood"),
    ("jungle_bark", "jungle_wood"),
    ("acacia_bark", "acacia_wood"),
    ("dark_oak_bark", "dark_oak_wood"),
    ("stripped_oak_bark", "stripped_oak_wood"),
    ("stripped_spruce_bark", "stripped_spruce_wood"),
    ("stripped_birch_bark", "stripped_birch_wood"),
    ("stripped_jungle_bark", "stripped_jungle_wood"),
    ("stripped_acacia_bark", "stripped_acacia_wood"),
    ("stripped_dark_oak_bark", "stripped_dark_oak_wood"),
    ("mob_spawner", "spawner"),
];
const CORAL_FANS: Names = &[
    ("tube_coral_fan", "tube_coral_wall_fan"),
    ("brain_coral_fan", "brain_coral_wall_fan"),
    ("bubble_coral_fan", "bubble_coral_wall_fan"),
    ("fire_coral_fan", "fire_coral_wall_fan"),
    ("horn_coral_fan", "horn_coral_wall_fan"),
];
const OAK_SIGNS: Names = &[("stone_slab", "smooth_stone_slab"), ("sign", "oak_sign"), ("wall_sign", "oak_wall_sign")];
const BEEHIVE: Names = &[("bee_hive", "beehive")];
const FUNGUS: Names = &[("warped_fungi", "warped_fungus"), ("crimson_fungi", "crimson_fungus")];
const PIGLIN: Names = &[("zombie_pigman", "zombified_piglin")];
const PIGLIN_EGG: Names = &[("zombie_pigman_spawn_egg", "zombified_piglin_spawn_egg")];
const SOUL: Names = &[("soul_fire_torch", "soul_torch"), ("soul_fire_wall_torch", "soul_wall_torch"), ("soul_fire_lantern", "soul_lantern")];
const PATH: Names = &[("grass_path", "dirt_path")];
const COPPER_AGES: Names = &[
    ("weathered_copper_block", "oxidized_copper_block"),
    ("semi_weathered_copper_block", "weathered_copper_block"),
    ("lightly_weathered_copper_block", "exposed_copper_block"),
    ("weathered_cut_copper", "oxidized_cut_copper"),
    ("semi_weathered_cut_copper", "weathered_cut_copper"),
    ("lightly_weathered_cut_copper", "exposed_cut_copper"),
    ("weathered_cut_copper_stairs", "oxidized_cut_copper_stairs"),
    ("semi_weathered_cut_copper_stairs", "weathered_cut_copper_stairs"),
    ("lightly_weathered_cut_copper_stairs", "exposed_cut_copper_stairs"),
    ("weathered_cut_copper_slab", "oxidized_cut_copper_slab"),
    ("semi_weathered_cut_copper_slab", "weathered_cut_copper_slab"),
    ("lightly_weathered_cut_copper_slab", "exposed_cut_copper_slab"),
    ("waxed_semi_weathered_copper", "waxed_weathered_copper"),
    ("waxed_lightly_weathered_copper", "waxed_exposed_copper"),
    ("waxed_semi_weathered_cut_copper", "waxed_weathered_cut_copper"),
    ("waxed_lightly_weathered_cut_copper", "waxed_exposed_cut_copper"),
    ("waxed_semi_weathered_cut_copper_stairs", "waxed_weathered_cut_copper_stairs"),
    ("waxed_lightly_weathered_cut_copper_stairs", "waxed_exposed_cut_copper_stairs"),
    ("waxed_semi_weathered_cut_copper_slab", "waxed_weathered_cut_copper_slab"),
    ("waxed_lightly_weathered_cut_copper_slab", "waxed_exposed_cut_copper_slab"),
];
const COPPER: Names = &[
    ("waxed_copper", "waxed_copper_block"),
    ("oxidized_copper_block", "oxidized_copper"),
    ("weathered_copper_block", "weathered_copper"),
    ("exposed_copper_block", "exposed_copper"),
];
const DEEPSLATE: Names = &[
    ("grimstone", "deepslate"),
    ("grimstone_slab", "cobbled_deepslate_slab"),
    ("grimstone_stairs", "cobbled_deepslate_stairs"),
    ("grimstone_wall", "cobbled_deepslate_wall"),
    ("polished_grimstone", "polished_deepslate"),
    ("polished_grimstone_slab", "polished_deepslate_slab"),
    ("polished_grimstone_stairs", "polished_deepslate_stairs"),
    ("polished_grimstone_wall", "polished_deepslate_wall"),
    ("grimstone_tiles", "deepslate_tiles"),
    ("grimstone_tile_slab", "deepslate_tile_slab"),
    ("grimstone_tile_stairs", "deepslate_tile_stairs"),
    ("grimstone_tile_wall", "deepslate_tile_wall"),
    ("grimstone_bricks", "deepslate_bricks"),
    ("grimstone_brick_slab", "deepslate_brick_slab"),
    ("grimstone_brick_stairs", "deepslate_brick_stairs"),
    ("grimstone_brick_wall", "deepslate_brick_wall"),
    ("chiseled_grimstone", "chiseled_deepslate"),
];
const VINES: Names = &[("cave_vines_head", "cave_vines"), ("cave_vines_body", "cave_vines_plant")];
const AZALEA: Names = &[("azalea_leaves_flowers", "flowering_azalea_leaves")];
const ATTRIBUTES: Names = &[
    ("generic.maxHealth", "generic.max_health"),
    ("Max Health", "generic.max_health"),
    ("zombie.spawnReinforcements", "zombie.spawn_reinforcements"),
    ("Spawn Reinforcements Chance", "zombie.spawn_reinforcements"),
    ("horse.jumpStrength", "horse.jump_strength"),
    ("Jump Strength", "horse.jump_strength"),
    ("generic.followRange", "generic.follow_range"),
    ("Follow Range", "generic.follow_range"),
    ("generic.knockbackResistance", "generic.knockback_resistance"),
    ("Knockback Resistance", "generic.knockback_resistance"),
    ("generic.movementSpeed", "generic.movement_speed"),
    ("Movement Speed", "generic.movement_speed"),
    ("generic.flyingSpeed", "generic.flying_speed"),
    ("Flying Speed", "generic.flying_speed"),
    ("generic.attackDamage", "generic.attack_damage"),
    ("generic.attackKnockback", "generic.attack_knockback"),
    ("generic.attackSpeed", "generic.attack_speed"),
    ("generic.armorToughness", "generic.armor_toughness"),
];

macro_rules! blocks {
    ($v:literal, $names:ident) => {
        [
            ($v, Rename(BlockName, $names)),
            ($v, Each(State, |t| blocks::state_name(t, $names))),
            ($v, Each(FlatState, |t| blocks::flat_state_name(t, $names))),
        ]
    };
}

pub const STEPS: &[&[(i32, Do)]] = &[
    &[
        (1450, All(State, flattened)),
        (1474, Each(State, |t| blocks::state_name(t, SHULKER))),
        (1484, Each(State, |t| blocks::state_name(t, SEAGRASS))),
        (1487, Each(State, |t| blocks::state_name(t, PRISMARINE))),
        (1488, Each(State, |t| blocks::state_name(t, KELP))),
        (1490, Each(State, |t| blocks::state_name(t, MELON))),
        (1510, Each(State, |t| blocks::state_name(t, BARK))),
        (1515, Each(State, |t| blocks::state_name(t, CORAL_FANS))),
        (1802, Each(State, |t| blocks::state_name(t, OAK_SIGNS))),
    ],
    // (Vanilla's `SpawnerDataFix` of 2831. Done first, so that the walk finds the mobs.)
    &[(2831, BlockEntity("mob_spawner", spawner)), (2831, Entity("spawner_minecart", spawner))],
    &[
        (1948, All(Item, |i| {
            if id(i) == "white_banner" {
                i.inner("tag", |t| t.inner("display", |d| d.change("Name", ominous)));
            }
        })),
        (1953, BlockEntity("banner", |c| c.change("CustomName", ominous))),
        (1955, Entity("villager", |c| {
            let mut level = level(c, 0);
            if level < 2 {
                let trades = c.compound("Offers").and_then(|o| o.list("Recipes")).map_or(0, |l| l.len());
                level = (trades / 2).clamp(1, 5) as i64;
                if level > 1 {
                    c.inner("VillagerData", |d| d.insert("level", Tag::Int(level as i32)));
                }
            }
            worth(c, level);
        })),
        (1955, Entity("zombie_villager", |c| worth(c, level(c, 1)))),
        (1963, Entity("villager", |c| c.change("Gossips", |t| walk::list(super::elements(t).into_iter().filter(|g| g.as_compound().and_then(|g| g.str("Type")) != Some("golem")).collect())))),
        (2209, Rename(ItemName, BEEHIVE)),
    ],
    &blocks!(2209, BEEHIVE),
    &[
        (2501, BlockEntity("furnace", recipes_used)),
        (2501, BlockEntity("blast_furnace", recipes_used)),
        (2501, BlockEntity("smoker", recipes_used)),
        (2503, All(State, wall)),
        (2505, Entity("villager", |c| c.inner("Brain", |b| b.inner("memories", |m| m.0.iter_mut().for_each(|(_, v)| *v = compound([("value", std::mem::replace(v, Tag::Byte(0)))])))))),
        (2508, Rename(ItemName, FUNGUS)),
    ],
    &blocks!(2508, FUNGUS),
    &[
        (2509, All(super::Kind::Entity, |c| c.change("id", |mut t| {
            rename(&mut t, PIGLIN);
            t
        }))),
        (2509, Rename(EntityName, PIGLIN)),
        (2509, Rename(ItemName, PIGLIN_EGG)),
        (2511, All(super::Kind::Entity, owner)),
        (2511, Entity("potion", |c| c.rename("Potion", "Item"))),
        (2514, All(super::Kind::Entity, entity_uuids)),
        (2514, BlockEntity("conduit", |c| halves(c, "target_uuid", "Target"))),
        (2514, BlockEntity("skull", |c| {
            c.inner("Owner", |o| written(o, "Id", "Id"));
            c.rename("Owner", "SkullOwner");
        })),
        (2514, All(Item, |i| {
            let head = id(i) == "player_head";
            i.inner("tag", |t| {
                t.each("AttributeModifiers", |m| least_most(m, "UUID", "UUID"));
                if head {
                    t.inner("SkullOwner", |o| written(o, "Id", "Id"));
                }
            });
        })),
        (2516, Entity("villager", |c| c.each("Gossips", |g| least_most(g, "Target", "Target")))),
        (2516, Entity("zombie_villager", |c| c.each("Gossips", |g| least_most(g, "Target", "Target")))),
        (2518, BlockEntity("jigsaw", |c| {
            let old = |c: &mut Compound, k: &str| string(c.remove(k).as_ref().and_then(|t| t.as_str()).unwrap_or("minecraft:empty"));
            let name = old(c, "attachement_type");
            c.insert("name", name.clone());
            c.insert("target", name);
            let pool = old(c, "target_pool");
            c.insert("pool", pool);
        })),
        (2518, All(State, |s| {
            const TURNS: [(&str, &str); 6] = [("down", "down_south"), ("up", "up_north"), ("north", "north_up"), ("south", "south_up"), ("west", "west_up"), ("east", "east_up")];
            if is(s, "jigsaw") {
                s.inner("Properties", |p| {
                    let facing = p.remove("facing");
                    let facing = facing.as_ref().and_then(|t| t.as_str()).unwrap_or("north");
                    p.insert("orientation", string(TURNS.iter().find(|t| t.0 == facing).map_or(facing, |t| t.1)));
                });
            }
        })),
        (2523, All(Item, |i| i.inner("tag", |t| t.each("AttributeModifiers", |m| m.change("AttributeName", attribute))))),
        (2523, All(super::Kind::Entity, |c| c.each("Attributes", |a| a.change("Name", attribute)))),
        (2528, Rename(ItemName, SOUL)),
    ],
    &blocks!(2528, SOUL),
    &[
        (2529, Entity("strider", |c| {
            if c.flag_or("NoGravity", false) {
                c.insert("NoGravity", Tag::Byte(0));
            }
        })),
        (2531, All(State, dust)),
        (2533, Entity("villager", |c| c.each("Attributes", |a| {
            // (The name is not the one of its time: vanilla never finds it.)
            if a.str("Name") == Some("generic.follow_range") && a.number("Base", 0.0) == 16.0 {
                a.insert("Base", Tag::Double(48.0));
            }
        }))),
        (2535, Entity("shulker", |c| {
            let turned: Vec<f64> = c.list("Rotation").unwrap_or(&[]).iter().map(|t| t.as_f64().unwrap_or(180.0)).collect();
            if let [yaw, rest @ ..] = &turned[..] {
                let all = std::iter::once(yaw - 180.0).chain(rest.iter().copied());
                c.insert("Rotation", walk::list(all.map(Tag::Double).collect()));
            }
        })),
        (2679, All(State, |s| {
            if is(s, "cauldron") {
                if s.compound("Properties").and_then(|p| p.str("level")).unwrap_or("0") == "0" {
                    s.remove("Properties");
                } else {
                    s.insert("Name", string("minecraft:water_cauldron"));
                }
            }
        })),
        (2680, Rename(ItemName, PATH)),
    ],
    &blocks!(2680, PATH),
    &[(2690, Rename(ItemName, COPPER_AGES))],
    &blocks!(2690, COPPER_AGES),
    &[(2691, Rename(ItemName, COPPER))],
    &blocks!(2691, COPPER),
    &[(2696, Rename(ItemName, DEEPSLATE))],
    &blocks!(2696, DEEPSLATE),
    &blocks!(2700, VINES),
    &[(2702, Entity("arrow", pickup)), (2702, Entity("spectral_arrow", pickup)), (2702, Entity("trident", pickup))],
    &blocks!(2717, AZALEA),
    &[(2717, Rename(ItemName, AZALEA))],
];

/// `BlockStateData.upgradeBlockStateTag` for states that are written as they were before 1.13:
/// what a block's few bits could not say was not in the world, so it becomes what is usual.
/// (States of before 1.13 that look different from today's are not known here.)
fn flattened(s: &mut Compound) {
    const SIDES: &[&str] = &["east", "north", "south", "west", "up", "down"];
    let block = walk::short(s.str("Name").unwrap_or("")).to_string();
    s.inner("Properties", |p| {
        // (All of them have to be there.)
        let sides = |p: &mut Compound, n: usize, v: &str| {
            if p.0.len() == n {
                SIDES.iter().for_each(|side| p.change(side, |_| string(v)));
            }
        };
        let set = |p: &mut Compound, n: usize, to: &[(&str, &str)]| {
            if p.0.len() == n {
                to.iter().for_each(|(k, v)| p.change(k, |_| string(*v)));
            }
        };
        match block.as_str() {
            "iron_door" | "spruce_door" | "birch_door" | "jungle_door" | "acacia_door" | "dark_oak_door" => match p.str("half") {
                Some("lower") => set(p, 5, &[("hinge", "right"), ("powered", "false")]),
                _ => set(p, 5, &[("facing", "east"), ("open", "false")]),
            },
            "spruce_fence_gate" | "birch_fence_gate" | "jungle_fence_gate" | "acacia_fence_gate" | "dark_oak_fence_gate" => set(p, 4, &[("in_wall", "false")]),
            "chorus_plant" | "fire" => sides(p, 6, "false"),
            "tripwire" => sides(p, 7, "false"),
            "redstone_wire" => sides(p, 5, "none"),
            "vine" => set(p, 5, &[("up", "true")]),
            "piston_head" => set(p, 3, &[("short", "false")]),
            "mycelium" => set(p, 1, &[("snowy", "false")]),
            _ => {}
        }
    });
}

fn is(state: &Compound, block: &str) -> bool {
    state.str("Name").is_some_and(|n| walk::short(n) == block)
}

/// `SpawnerDataFix`: the mob in a field of its own, beside the light it wants. What has that
/// form already is not taken for a mob.
fn spawner(c: &mut Compound) {
    let mob = |t: Option<&Tag>| t.and_then(|t| t.as_compound()).is_some_and(|m| m.str("id").is_some());
    if mob(c.get("SpawnData")) {
        c.change("SpawnData", |mob| compound([("entity", mob)]));
    }
    if !c.list("SpawnPotentials").unwrap_or(&[]).iter().all(|p| mob(p.as_compound().and_then(|p| p.get("Entity")))) {
        return;
    }
    c.each("SpawnPotentials", |p| {
        let weight = Tag::Int(p.number("Weight", 1.0) as i32);
        p.remove("Weight");
        let mob = p.remove("Entity").unwrap_or_else(|| compound([]));
        let mut data = std::mem::take(p);
        data.insert("entity", mob);
        *p = Compound::of(vec![("data".into(), Tag::Compound(data)), ("weight".into(), weight)]);
    });
}

/// `OminousBannerRenameFix`.
fn ominous(name: Tag) -> Tag {
    match name {
        Tag::String(s) => string(s.replace("\"translate\":\"block.minecraft.illager_banner\"", "\"translate\":\"block.minecraft.ominous_banner\"")),
        t => t,
    }
}

/// A villager's level.
fn level(c: &Compound, or: i64) -> i64 {
    c.compound("VillagerData").and_then(|d| d.int("level")).unwrap_or(or)
}

/// The least experience a villager of that level has, if it has none.
fn worth(c: &mut Compound, level: i64) {
    if c.float("Xp").is_none() {
        c.insert("Xp", Tag::Int([0, 10, 50, 100, 150][(level - 1).clamp(0, 4) as usize]));
    }
}

/// `FurnaceRecipeFix`: numbered fields to one compound.
fn recipes_used(c: &mut Compound) {
    let mut used = Compound::new();
    for i in 0..c.number("RecipesUsedSize", 0.0) as i32 {
        let amount = c.number(&format!("RecipeAmount{i}"), 0.0) as i32;
        c.remove(&format!("RecipeAmount{i}"));
        let recipe = c.remove(&format!("RecipeLocation{i}"));
        if let Some(r) = recipe.as_ref().and_then(|t| t.as_str()).filter(|_| amount > 0) {
            used.insert(if r.contains(':') { r.to_string() } else { format!("minecraft:{r}") }, Tag::Int(amount));
        }
    }
    c.remove("RecipesUsedSize");
    c.insert("RecipesUsed", Tag::Compound(used));
}

/// `WallPropertyFix`: how high a wall reaches to each side.
fn wall(s: &mut Compound) {
    const WALLS: [&str; 14] = [
        "andesite", "brick", "cobblestone", "diorite", "end_stone_brick", "granite", "mossy_cobblestone", "mossy_stone_brick", "nether_brick", "prismarine",
        "red_nether_brick", "red_sandstone", "sandstone", "stone_brick",
    ];
    if s.str("Name").and_then(|n| walk::short(n).strip_suffix("_wall")).is_some_and(|w| WALLS.contains(&w)) {
        s.inner("Properties", |p| {
            for side in ["east", "west", "north", "south"] {
                p.change(side, |t| match t.as_str() {
                    Some(v) => string(if v == "true" { "low" } else { "none" }),
                    None => t,
                });
            }
        });
    }
}

/// `RedstoneWireConnectionsFix`: a dot was drawn for what is a cross now, and a line's ends
/// were left out.
fn dust(s: &mut Compound) {
    if !is(s, "redstone_wire") {
        return;
    }
    s.inner("Properties", |p| {
        let sides = ["east", "west", "north", "south"];
        let [east, west, north, south] = sides.map(|k| p.str(k).unwrap_or("none") != "none");
        let (across, along) = (east || west, north || south);
        for (side, joined, turned) in [("east", east, along), ("west", west, along), ("north", north, across), ("south", south, across)] {
            if !joined && !turned {
                p.change(side, |_| string("side"));
            }
        }
    });
}

fn attribute(t: Tag) -> Tag {
    match t.as_str().and_then(|s| ATTRIBUTES.iter().find(|(old, _)| *old == s)) {
        Some((_, new)) => string(format!("minecraft:{new}")),
        None => t,
    }
}

/// `AbstractArrowPickupFix`.
fn pickup(c: &mut Compound) {
    if c.get("pickup").is_none() {
        let by_player = c.flag_or("player", true);
        c.insert("pickup", Tag::Byte(by_player as i8));
        c.remove("player");
    }
}

// ---------------- ids of entities: once two numbers or a text, now four numbers ----------------

fn four(most: i64, least: i64) -> Tag {
    Tag::IntArray(vec![(most >> 32) as i32, most as i32, (least >> 32) as i32, least as i32])
}

/// The id in the fields `most` and `least`: none if one of them is 0.
fn joined(c: &Compound, most: &str, least: &str) -> Option<Tag> {
    let half = |k| c.long(k).filter(|&n| n != 0);
    Some(four(half(most)?, half(least)?))
}

/// `replaceUUIDLeastMost`: `OwnerUUIDMost` and `OwnerUUIDLeast`.
fn least_most(c: &mut Compound, old: &str, new: &str) {
    let (most, least) = (format!("{old}Most"), format!("{old}Least"));
    if let Some(id) = joined(c, &most, &least) {
        c.remove(&most);
        c.remove(&least);
        c.insert(new, id);
    }
}

/// `replaceUUIDMLTag`: `{M, L}`.
fn halves(c: &mut Compound, old: &str, new: &str) {
    if let Some(id) = c.compound(old).and_then(|o| joined(o, "M", "L")) {
        c.remove(old);
        c.insert(new, id);
    }
}

/// `replaceUUIDString`: the id as text.
fn written(c: &mut Compound, old: &str, new: &str) {
    let parts: Option<Vec<u64>> = c.str(old).and_then(|s| s.split('-').map(|p| u64::from_str_radix(p, 16).ok()).collect());
    if let Some([a, b, c1, d, e]) = parts.as_deref() {
        let most = (a & 0xffff_ffff) << 32 | (b & 0xffff) << 16 | c1 & 0xffff;
        let least = (d & 0xffff) << 48 | e & 0xffff_ffff_ffff;
        c.remove(old);
        c.insert(new, four(most as i64, least as i64));
    }
}

/// `EntityProjectileOwnerFix`: who shot or threw it.
fn owner(c: &mut Compound) {
    match walk::short(c.str("id").unwrap_or("")) {
        "arrow" | "spectral_arrow" | "trident" => {
            least_most(c, "OwnerUUID", "OwnerUUID");
            c.drop_all(&["OwnerUUIDMost", "OwnerUUIDLeast"]);
        }
        "llama_spit" => {
            let id = c.compound("Owner").and_then(|o| joined(o, "OwnerUUIDMost", "OwnerUUIDLeast"));
            c.remove("Owner");
            id.into_iter().for_each(|id| c.insert("OwnerUUID", id));
        }
        "egg" | "ender_pearl" | "experience_bottle" | "snowball" | "potion" => {
            halves(c, "owner", "OwnerUUID");
            c.remove("owner");
        }
        _ => {}
    }
}

/// `EntityUUIDFix`.
fn entity_uuids(c: &mut Compound) {
    least_most(c, "UUID", "UUID");
    match walk::short(c.str("id").unwrap_or("")).to_string().as_str() {
        "arrow" | "dragon_fireball" | "firework_rocket" | "fireball" | "llama_spit" | "small_fireball" | "snowball" | "spectral_arrow" | "egg" | "ender_pearl"
        | "experience_bottle" | "potion" | "trident" | "wither_skull" => return c.rename("OwnerUUID", "Owner"),
        "area_effect_cloud" | "evoker_fangs" => return least_most(c, "OwnerUUID", "Owner"),
        "item" => {
            halves(c, "Owner", "Owner");
            return halves(c, "Thrower", "Thrower");
        }
        "shulker_bullet" => {
            halves(c, "Owner", "Owner");
            return halves(c, "Target", "Target");
        }
        "donkey" | "horse" | "llama" | "mule" | "skeleton_horse" | "trader_llama" | "zombie_horse" | "cat" | "parrot" | "wolf" => written(c, "OwnerUUID", "Owner"),
        "bee" | "zombified_piglin" => written(c, "HurtBy", "HurtBy"),
        "zombie_villager" => least_most(c, "ConversionPlayer", "ConversionPlayer"),
        "piglin" => c.inner("Brain", |b| b.inner("memories", |m| m.inner("minecraft:angry_at", |a| written(a, "value", "value")))),
        "fox" => c.rename_with("TrustedUUIDs", "Trusted", |t| {
            walk::list(super::elements(t).into_iter().map(|t| t.as_compound().and_then(|t| joined(t, "M", "L")).unwrap_or(t)).collect())
        }),
        _ => {}
    }
    least_most(c, "LoveCause", "LoveCause");
    c.inner("Leash", |l| least_most(l, "UUID", "UUID"));
    c.each("Attributes", |a| a.each("Modifiers", |m| least_most(m, "UUID", "UUID")));
}
