//! Entities, players and block entities.

use super::{compound, dye, elements, inline_pos, items, on, string, walk, Fields};
use crate::nbt::{Compound, Tag};

/// `EntityVariantFix`: numbered variants by name.
pub fn variant(c: &mut Compound, old: &str, names: &[&str], default: Option<&str>) {
    c.rename_with(old, "variant", |t| match t.as_f64() {
        Some(n) => names.get(n as i32 as usize).copied().or(default).map_or(t, |n| string(format!("minecraft:{n}"))),
        None => t,
    });
}

/// `EffectDurationFix`.
pub fn effect_factors(c: &mut Compound) {
    for list in ["Effects", "ActiveEffects", "CustomPotionEffects"] {
        c.each(list, |e| {
            let duration = e.number("Duration", -1.0) as i32;
            e.inner("FactorCalculationData", |f| {
                let since = f.remove("effect_changed_timestamp").and_then(|t| t.as_f64()).unwrap_or(-1.0) as i32;
                f.insert("ticks_active", Tag::Int(since.wrapping_sub(duration)));
            });
        });
    }
}

/// The names of effects that were numbers (`MobEffectIdFix`).
fn effect(t: Tag) -> Option<Tag> {
    const NAMES: [&str; 33] = [
        "speed", "slowness", "haste", "mining_fatigue", "strength", "instant_health", "instant_damage", "jump_boost", "nausea", "regeneration", "resistance",
        "fire_resistance", "water_breathing", "invisibility", "blindness", "night_vision", "hunger", "weakness", "poison", "wither", "health_boost",
        "absorption", "saturation", "glowing", "levitation", "luck", "unluck", "slow_falling", "conduit_power", "dolphins_grace", "bad_omen",
        "hero_of_the_village", "darkness",
    ];
    let n = t.as_f64()? as i32;
    NAMES.get(usize::try_from(n - 1).ok()?).map(|n| string(format!("minecraft:{n}")))
}

fn effect_field(c: &mut Compound, old: &str, new: &str) {
    if let Some(e) = c.remove(old).and_then(effect) {
        c.insert(new, e);
    }
}

fn effect_instance(e: &mut Compound) {
    effect_field(e, "Id", "id");
    for (old, new) in [("Ambient", "ambient"), ("Amplifier", "amplifier"), ("Duration", "duration"), ("ShowParticles", "show_particles"), ("ShowIcon", "show_icon")] {
        e.rename(old, new);
    }
    e.rename_with("HiddenEffect", "hidden_effect", |mut t| {
        on(&mut t, effect_instance);
        t
    });
}

/// A list of effects, its field renamed too.
pub fn effects(c: &mut Compound, old: &str, new: &str) {
    if let Some(l @ Tag::List(..)) = c.remove(old) {
        let mut l = elements(l);
        l.iter_mut().for_each(|e| on(e, effect_instance));
        c.insert(new, walk::list(l));
    }
}

fn stew(from: &mut Compound) -> Compound {
    let mut out = Compound::new();
    if let Some(e) = from.remove("EffectId").and_then(effect) {
        out.insert("id", e);
    }
    if let Some(d) = from.remove("EffectDuration") {
        out.insert("duration", d);
    }
    out
}

pub fn mooshroom_stew(c: &mut Compound) {
    let e = stew(c);
    if !e.0.is_empty() {
        c.insert("stew_effects", walk::list(vec![Tag::Compound(e)]));
    }
}

pub fn beacon_effects(c: &mut Compound) {
    effect_field(c, "Primary", "primary_effect");
    effect_field(c, "Secondary", "secondary_effect");
}

pub fn item_effects(item: &mut Compound) {
    let id = items::id(item).to_string();
    item.inner("tag", |tag| match id.as_str() {
        "suspicious_stew" => {
            if let Some(l @ Tag::List(..)) = tag.remove("Effects") {
                let mut l = elements(l);
                l.iter_mut().for_each(|e| {
                    on(e, |e| {
                        let new = stew(e);
                        new.0.into_iter().for_each(|(k, v)| e.insert(k, v));
                    })
                });
                tag.insert("effects", walk::list(l));
            }
        }
        id if items::POTIONS.contains(&id) => effects(tag, "CustomPotionEffects", "custom_potion_effects"),
        _ => {}
    });
}

/// `PrimedTntBlockStateFixer`.
pub fn tnt(c: &mut Compound) {
    c.insert("block_state", compound([("Name", string("minecraft:tnt"))]));
    if let Some(f) = c.get("Fuse").cloned() {
        c.insert("fuse", f);
    }
}

fn arrow_item(c: &mut Compound, id: &str) {
    c.insert("item", compound([("id", string(format!("minecraft:{id}"))), ("Count", Tag::Int(1))]));
}

pub fn arrow(c: &mut Compound) {
    let plain = c.str("Potion").is_none_or(|p| p == "minecraft:empty");
    arrow_item(c, if plain { "arrow" } else { "tipped_arrow" });
}

pub fn spectral_arrow(c: &mut Compound) {
    arrow_item(c, "spectral_arrow");
}

/// `HorseBodyArmorItemFix`.
pub fn body_armor(c: &mut Compound, old: &str, worn: bool) {
    let Some(armor) = c.remove(old) else { return };
    if worn {
        for (list, empty) in [("ArmorItems", Tag::Compound(Compound::new())), ("ArmorDropChances", Tag::Float(0.085))] {
            c.change(list, |l| {
                let mut l = elements(l);
                if let Some(e) = l.get_mut(2) {
                    *e = empty;
                }
                walk::list(l)
            });
        }
    }
    c.insert("body_armor_item", armor);
    c.insert("body_armor_drop_chance", Tag::Float(2.0));
}

/// `ChestedHorsesInventoryZeroIndexingFix`.
pub fn chest_slots(c: &mut Compound) {
    c.each("Items", |i| i.change("Slot", |s| Tag::Byte((s.as_f64().unwrap_or(2.0) as i32 - 2) as i8)));
}

/// `FixWolfHealth`: tame wolves have twice the health.
pub fn wolf_health(c: &mut Compound) {
    let mut doubled = false;
    c.each("Attributes", |a| {
        if a.str("Name").is_some_and(|n| walk::short(n) == "generic.max_health") && a.number("Base", 0.0) == 20.0 {
            a.insert("Base", Tag::Double(40.0));
            doubled = true;
        }
    });
    if doubled {
        c.change("Health", |h| Tag::Float(h.as_f64().unwrap_or(0.0) as f32 * 2.0));
    }
}

/// `TippedArrowPotionToItemFix`.
pub fn arrow_potion(c: &mut Compound) {
    let parts: Vec<_> = [("Potion", "Potion"), ("custom_potion_effects", "custom_potion_effects"), ("Color", "CustomPotionColor")]
        .into_iter()
        .filter_map(|(old, new)| Some((new, c.remove(old)?)))
        .collect();
    if parts.is_empty() {
        return;
    }
    c.inner("item", |i| {
        if i.compound("tag").is_none() {
            i.insert("tag", Tag::Compound(Compound::new()));
        }
        i.inner("tag", |t| parts.into_iter().for_each(|(k, v)| t.insert(k, v)));
    });
}

/// `AreaEffectCloudPotionFix`.
pub fn cloud_potion(c: &mut Compound) {
    let mut p = Compound::new();
    for (old, new) in [("Color", "custom_color"), ("effects", "custom_effects"), ("Potion", "potion")] {
        if let Some(v) = c.remove(old) {
            p.insert(new, v);
        }
    }
    if !p.0.is_empty() {
        c.insert("potion_contents", Tag::Compound(p));
    }
}

/// `EmptyItemInVillagerTradeFix`.
pub fn empty_trade(c: &mut Compound) {
    if c.compound("buyB").is_none_or(nothing) {
        c.remove("buyB");
    }
}

fn nothing(item: &Compound) -> bool {
    items::id(item).is_empty() || items::id(item) == "air" || item.number("count", 0.0) as i32 == 0
}

pub fn empty_brushable(c: &mut Compound) {
    if c.compound("item").is_some_and(nothing) {
        c.remove("item");
    }
}

/// `AttributeModifierIdFix`: modifiers had a UUID and a name, and have an id.
fn modifiers(l: Tag) -> Tag {
    if !matches!(l, Tag::List(..)) {
        return l;
    }
    // (In the order they first come in.)
    let mut out: Vec<(String, Compound)> = Vec::new();
    let put = |out: &mut Vec<(String, Compound)>, id: String, mut m: Compound| {
        m.insert("id", string(&*id));
        m.drop_all(&["uuid", "name"]);
        match out.iter_mut().find(|(i, _)| *i == id) {
            Some(slot) => slot.1 = m,
            None => out.push((id, m)),
        }
    };
    for m in elements(l) {
        let Tag::Compound(mut m) = m else { continue };
        let uuid = match m.get("uuid") {
            Some(Tag::IntArray(a)) if a.len() == 4 => Some(a.iter().fold(0u128, |n, &i| n << 32 | i as u32 as u128)),
            _ => None,
        };
        let name = m.str("name").unwrap_or("").to_string();
        let by_name = || {
            Some(match name.as_str() {
                "Random spawn bonus" => "random_spawn_bonus",
                "Random zombie-spawn bonus" => "zombie_random_spawn_bonus",
                "Leader zombie bonus" => "leader_zombie_bonus",
                "Zombie reinforcement callee charge" => "reinforcement_callee_charge",
                "Zombie reinforcement caller charge" => "reinforcement_caller_charge",
                _ => return None,
            })
        };
        if let Some(id) = uuid.and_then(|u| MODIFIER_IDS.iter().find(|(k, _)| *k == u)) {
            put(&mut out, format!("minecraft:{}", id.1), m);
        } else if let Some(id) = by_name() {
            // Several of these are one now, as strong as all together.
            let id = format!("minecraft:{id}");
            match out.iter_mut().find(|(i, _)| *i == id) {
                Some((_, first)) => first.insert("amount", Tag::Double(first.number("amount", 0.0) + m.number("amount", 0.0))),
                None => put(&mut out, id, m),
            }
        } else {
            let id = uuid.map_or("unknown".to_string(), |u| uuid::Uuid::from_u128(u).hyphenated().to_string());
            put(&mut out, format!("minecraft:{id}"), m);
        }
    }
    walk::list(out.into_iter().map(|(_, m)| Tag::Compound(m)).collect())
}

pub fn item_modifiers(item: &mut Compound) {
    item.inner("components", |c| c.inner("minecraft:attribute_modifiers", |a| a.change("modifiers", modifiers)));
}

pub fn attributes(c: &mut Compound) {
    c.rename("Attributes", "attributes");
    c.each("attributes", |a| {
        a.rename("Name", "id");
        a.rename("Base", "base");
        a.each("Modifiers", |m| {
            for (old, new) in [("UUID", "uuid"), ("Name", "name"), ("Amount", "amount")] {
                m.rename(old, new);
            }
            m.rename_with("Operation", "operation", |o| {
                string(match o.as_f64().unwrap_or(0.0) as i32 {
                    0 => "add_value",
                    1 => "add_multiplied_base",
                    2 => "add_multiplied_total",
                    _ => "invalid",
                })
            });
        });
        a.rename_with("Modifiers", "modifiers", modifiers);
    });
}

const MODIFIER_IDS: [(u128, &str); 40] = [
    (0x736565d2_e1a7_403d_a3f8_1aeb3e302542, "creative_mode_block_range"),
    (0x98491ef6_97b1_4584_ae82_71a8cc85cf73, "creative_mode_entity_range"),
    (0x91AEAA56_376B_4498_935B_2F7F68070635, "effect.speed"),
    (0x7107DE5E_7CE8_4030_940E_514C1F160890, "effect.slowness"),
    (0xAF8B6E3F_3328_4C0A_AA36_5BA2BB9DBEF3, "effect.haste"),
    (0x55FCED67_E92A_486E_9800_B47F202C4386, "effect.mining_fatigue"),
    (0x648D7064_6A60_4F59_8ABE_C2C23A6DD7A9, "effect.strength"),
    (0xC0105BF3_AEF8_46B0_9EBC_92943757CCBE, "effect.jump_boost"),
    (0x22653B89_116E_49DC_9B6B_9971489B5BE5, "effect.weakness"),
    (0x5D6F0BA2_1186_46AC_B896_C61C5CEE99CC, "effect.health_boost"),
    (0xEAE29CF0_701E_4ED6_883A_96F798F3DAB5, "effect.absorption"),
    (0x03C3C89D_7037_4B42_869F_B146BCB64D2E, "effect.luck"),
    (0xCC5AF142_2BD2_4215_B636_2605AED11727, "effect.unluck"),
    (0x6555be74_63b3_41f1_a245_77833b3c2562, "evil"),
    (0x1eaf83ff_7207_4596_b37a_d7a07b3ec4ce, "powder_snow"),
    (0x662A6B8D_DA3E_4C1C_8813_96EA6097278D, "sprinting"),
    (0x020E0DFB_87AE_4653_9556_831010E291A0, "attacking"),
    (0x766bfa64_11f3_11ea_8d71_362b9e155667, "baby"),
    (0x7E0292F2_9434_48D5_A29F_9583AF7DF27F, "covered"),
    (0x9e362924_01de_4ddd_a2b2_d0f7a405a174, "suffocating"),
    (0x5CD17E52_A79A_43D3_A529_90FDE04B181E, "drinking"),
    (0xB9766B59_9566_4402_BC1F_2EE2A276D836, "baby"),
    (0x49455A49_7EC5_45BA_B886_3B90B23A1718, "attacking"),
    (0x845DB27C_C624_495F_8C9F_6020A9A58B6B, "armor.boots"),
    (0xD8499B04_0E66_4726_AB29_64469D734E0D, "armor.leggings"),
    (0x9F3D476D_C118_4544_8365_64846904B48E, "armor.chestplate"),
    (0x2AD3F246_FEE1_4E67_B886_69FD380BB150, "armor.helmet"),
    (0xC1C72771_8B8E_BA4A_ACE0_81A93C8928B2, "armor.body"),
    (0xb572ecd2_ac0c_4071_abde_9594af072a37, "enchantment.fire_protection"),
    (0x40a9968f_5c66_4e2f_b7f4_2ec2f4b3e450, "enchantment.blast_protection"),
    (0x07a65791_f64d_4e79_86c7_f83932f007ec, "enchantment.respiration"),
    (0x60b1b7db_fffd_4ad0_817c_d6c6a93d8a45, "enchantment.aqua_affinity"),
    (0x11dc269a_4476_46c0_aff3_9e17d7eb6801, "enchantment.depth_strider"),
    (0x87f46a96_686f_4796_b035_22e16ee9e038, "enchantment.soul_speed"),
    (0xb9716dbd_50df_4080_850e_70347d24e687, "enchantment.soul_speed"),
    (0x92437d00_c3a7_4f2e_8f6c_1f21585d5dd0, "enchantment.swift_sneak"),
    (0x5d3d087b_debe_4037_b53e_d84f3ff51f17, "enchantment.sweeping_edge"),
    (0x3ceb37c0_db62_46b5_bd02_785457b01d96, "enchantment.efficiency"),
    (0xCB3F55D3_645C_4F38_A497_9C13A33DB5CF, "base_attack_damage"),
    (0xFA233E1C_4180_4865_B01B_BCCE9785ACA3, "base_attack_speed"),
];

/// Another name for an attribute, `f(old)` (with its namespace), in an entity.
pub fn attribute_names(c: &mut Compound, f: fn(&str) -> Option<String>) {
    c.each("attributes", |a| a.change("id", |t| t.as_str().and_then(f).map(Tag::String).unwrap_or(t)));
}

pub fn no_prefix(id: &str) -> Option<String> {
    let id = walk::short(id);
    ["generic.", "horse.", "player.", "zombie."].iter().find_map(|p| id.strip_prefix(p)).map(|s| format!("minecraft:{s}"))
}

pub fn name_tag(id: &str) -> Option<String> {
    (id == "minecraft:nameplate_distance").then(|| "minecraft:name_tag_distance".into())
}

/// `EntityAttributeBaseValueFix`.
pub fn follow_range(c: &mut Compound, old: f64, new: f64) {
    c.each("attributes", |a| {
        if a.str("id").is_some_and(|i| walk::short(i) == "follow_range") {
            let base = a.number("base", 0.0);
            a.insert("base", Tag::Double(if base == old { new } else { base }));
        }
    });
}

/// `BoatSplitFix`.
pub fn boat(c: &mut Compound) {
    let chest = match c.str("id").map(walk::short) {
        Some("boat") => false,
        Some("chest_boat") => true,
        _ => return,
    };
    let wood = match c.remove("Type") {
        Some(Tag::String(w)) if ["spruce", "birch", "jungle", "acacia", "cherry", "dark_oak", "mangrove", "bamboo"].contains(&&*w) => w,
        _ => "oak".into(),
    };
    let kind = if wood == "bamboo" { "raft" } else { "boat" };
    c.insert("id", string(format!("minecraft:{wood}_{}{kind}", if chest { "chest_" } else { "" })));
}

/// `DropChancesFormatFix`.
pub fn drop_chances(c: &mut Compound) {
    let of = |t: Option<Tag>| t.map(elements).unwrap_or_default().iter().map(|t| t.as_f64().unwrap_or(0.085f32 as f64) as f32).collect::<Vec<_>>();
    let (armor, hands) = (of(c.remove("ArmorDropChances")), of(c.remove("HandDropChances")));
    let body = c.remove("body_armor_drop_chance").and_then(|t| t.as_f64()).unwrap_or(0.085f32 as f64) as f32;
    let mut out = Compound::new();
    let slots = ["feet", "legs", "chest", "head"].into_iter().zip(armor).chain(["mainhand", "offhand"].into_iter().zip(hands)).chain([("body", body)]);
    for (slot, chance) in slots {
        if chance != 0.085 {
            out.insert(slot, Tag::Float(chance));
        }
    }
    if !out.0.is_empty() {
        c.insert("drop_chances", Tag::Compound(out));
    }
}

/// `SaddleEquipmentSlotFix`.
pub fn saddle(c: &mut Compound) {
    match c.str("id").map(walk::short).unwrap_or("") {
        "horse" | "skeleton_horse" | "zombie_horse" | "donkey" | "mule" | "camel" | "llama" | "trader_llama" if c.get("SaddleItem").is_some() => {
            c.rename("SaddleItem", "saddle");
        }
        "pig" | "strider" => {
            let on = c.flag_or("Saddle", false);
            c.remove("Saddle");
            if !on {
                return;
            }
            c.insert("saddle", compound([("id", string("minecraft:saddle")), ("count", Tag::Int(1))]));
        }
        _ => return,
    }
    let mut chances = c.compound("drop_chances").cloned().unwrap_or_default();
    chances.insert("saddle", Tag::Float(2.0));
    c.insert("drop_chances", Tag::Compound(chances));
}

/// `EquipmentFormatFix`: what an entity wears, by the name of the slot.
pub fn equipment(c: &mut Compound) {
    let mut out = Compound::new();
    let mut put = |slot: &str, item: Tag| {
        if item.as_compound().is_some_and(|i| i.get("id").is_some()) {
            out.insert(slot, item);
        }
    };
    let (armor, hands) = (c.remove("ArmorItems"), c.remove("HandItems"));
    for (list, slots) in [(hands, &["mainhand", "offhand"][..]), (armor, &["feet", "legs", "chest", "head"])] {
        slots.iter().zip(list.map(elements).unwrap_or_default()).for_each(|(s, i)| put(s, i));
    }
    for (old, slot) in [("body_armor_item", "body"), ("saddle", "saddle")] {
        if let Some(Tag::Compound(i)) = c.remove(old) {
            put(slot, Tag::Compound(i));
        }
    }
    if !out.0.is_empty() {
        c.insert("equipment", Tag::Compound(out));
    }
}

/// `PlayerEquipmentFix`.
pub fn player_equipment(c: &mut Compound) {
    let mut worn = Compound::new();
    c.change("Inventory", |l| {
        let mut l = elements(l);
        l.retain_mut(|i| {
            let Tag::Compound(item) = i else { return true };
            let slot = match item.number("Slot", -1.0) as i32 {
                100 => "feet",
                101 => "legs",
                102 => "chest",
                103 => "head",
                -106 => "offhand",
                _ => return true,
            };
            item.remove("Slot");
            worn.insert(slot, std::mem::replace(i, Tag::Byte(0)));
            false
        });
        walk::list(l)
    });
    c.insert("equipment", Tag::Compound(worn));
}

/// `EntityFallDistanceFloatToDoubleFix`.
pub fn fall_distance(c: &mut Compound) {
    c.rename_with("FallDistance", "fall_distance", |t| Tag::Double(t.as_f64().unwrap_or(0.0) as f32 as f64));
}

/// `ThrownPotionSplitFix`.
pub fn thrown_potion(c: &mut Compound) {
    let lingering = c.compound("Item").is_some_and(|i| items::id(i) == "lingering_potion");
    c.insert("id", string(if lingering { "minecraft:lingering_potion" } else { "minecraft:splash_potion" }));
}

/// `InlineBlockPosFormatFix`.
pub fn sleeping_pos(c: &mut Compound) {
    inline_pos(c, ["SleepingX", "SleepingY", "SleepingZ"], "sleeping_pos");
}

pub fn turtle_pos(c: &mut Compound) {
    c.drop_all(&["TravelPosX", "TravelPosY", "TravelPosZ"]);
    inline_pos(c, ["HomePosX", "HomePosY", "HomePosZ"], "home_pos");
    c.rename("HasEgg", "has_egg");
}

pub fn player_pos(c: &mut Compound) {
    sleeping_pos(c);
    if ["SpawnX", "SpawnY", "SpawnZ"].iter().all(|k| c.whole(k).is_some()) {
        let mut r = Compound::new();
        inline_pos(c, ["SpawnX", "SpawnY", "SpawnZ"], "pos");
        for (old, new) in [("pos", "pos"), ("SpawnAngle", "angle"), ("SpawnDimension", "dimension"), ("SpawnForced", "forced")] {
            if let Some(v) = c.remove(old) {
                r.insert(new, v);
            }
        }
        c.insert("respawn", Tag::Compound(r));
    }
    if let Some(p) = c.remove("enteredNetherPosition") {
        let at = |k| Tag::Double(p.as_compound().map_or(0.0, |c| c.number(k, 0.0)));
        c.insert("entered_nether_pos", Tag::List(6, vec![at("x"), at("y"), at("z")]));
    }
}

/// `PlayerRespawnDataFix`.
pub fn player_respawn(c: &mut Compound) {
    c.inner("respawn", |r| {
        if r.str("dimension").is_none() {
            r.insert("dimension", string("minecraft:overworld"));
        }
        let yaw = r.remove("angle").and_then(|t| t.as_f64()).unwrap_or(0.0);
        r.insert("yaw", Tag::Float(yaw as f32));
        r.insert("pitch", Tag::Float(0.0));
    });
}

pub fn locator_style(c: &mut Compound) {
    c.inner("locator_bar_icon", |i| i.insert("style", string("minecraft:default")));
}

// ---------------- block entities ----------------

const EMPTY: &str = r#"{"text":""}"#;
const OLD_SIGN: [&str; 10] =
    ["Text1", "Text2", "Text3", "Text4", "FilteredText1", "FilteredText2", "FilteredText3", "FilteredText4", "Color", "GlowingText"];

/// `BlockEntitySignDoubleSidedEditableTextFix`: signs with two sides.
pub fn sign_sides(c: &mut Compound) {
    let lines = |c: &Compound, what: &str| -> Vec<Option<Tag>> { (1..5).map(|i| c.get(&format!("{what}{i}")).cloned()).collect() };
    let text: Vec<Tag> = lines(c, "Text").into_iter().map(|l| l.unwrap_or_else(|| string(EMPTY))).collect();
    let filtered = lines(c, "FilteredText");
    let mut front = Compound(vec![
        ("messages".into(), walk::list(text.clone())),
        ("color".into(), c.get("Color").cloned().unwrap_or_else(|| string("black"))),
        ("has_glowing_text".into(), c.get("GlowingText").cloned().unwrap_or(Tag::Byte(0))),
    ]);
    if filtered.iter().any(Option::is_some) {
        front.insert("filtered_messages", walk::list(filtered.into_iter().zip(text).map(|(f, t)| f.unwrap_or(t)).collect()));
    }
    let back = [("messages", walk::list(vec![string(EMPTY); 4])), ("color", string("black")), ("has_glowing_text", Tag::Byte(0))];
    c.insert("front_text", Tag::Compound(front));
    c.insert("back_text", compound(back));
    c.insert("is_waxed", Tag::Byte(0));
    c.insert("_filtered_correct", Tag::Byte(1));
    c.drop_all(&OLD_SIGN);
}

/// `DropInvalidSignDataFix`.
pub fn sign_filtered(c: &mut Compound) {
    if c.flag_or("_filtered_correct", false) {
        c.remove("_filtered_correct");
        return;
    }
    for side in ["front_text", "back_text"] {
        c.inner(side, |t| {
            let Some(filtered @ Tag::List(..)) = t.get("filtered_messages").cloned() else { return };
            let lines = t.get("messages").cloned().map(elements).unwrap_or_default();
            let new: Vec<Tag> = elements(filtered)
                .into_iter()
                .enumerate()
                .map(|(i, l)| if l.as_str() == Some(EMPTY) { lines.get(i).cloned().unwrap_or_else(|| string(EMPTY)) } else { l })
                .collect();
            if new == lines {
                t.remove("filtered_messages");
            } else {
                t.insert("filtered_messages", walk::list(new));
            }
        });
    }
    c.drop_all(&OLD_SIGN);
}

/// `BeehiveFieldRenameFix`.
pub fn beehive(c: &mut Compound) {
    c.rename("Bees", "bees");
    c.each("bees", |b| {
        b.rename("EntityData", "entity_data");
        b.rename("TicksInHive", "ticks_in_hive");
        b.rename("MinOccupationTicks", "min_ticks_in_hive");
    });
}

/// `BannerPatternFormatFix`.
pub fn banner(c: &mut Compound) {
    const PATTERNS: [(&str, &str); 41] = [
        ("b", "base"), ("bl", "square_bottom_left"), ("br", "square_bottom_right"), ("tl", "square_top_left"), ("tr", "square_top_right"),
        ("bs", "stripe_bottom"), ("ts", "stripe_top"), ("ls", "stripe_left"), ("rs", "stripe_right"), ("cs", "stripe_center"), ("ms", "stripe_middle"),
        ("drs", "stripe_downright"), ("dls", "stripe_downleft"), ("ss", "small_stripes"), ("cr", "cross"), ("sc", "straight_cross"),
        ("bt", "triangle_bottom"), ("tt", "triangle_top"), ("bts", "triangles_bottom"), ("tts", "triangles_top"), ("ld", "diagonal_left"),
        ("rd", "diagonal_up_right"), ("lud", "diagonal_up_left"), ("rud", "diagonal_right"), ("mc", "circle"), ("mr", "rhombus"), ("vh", "half_vertical"),
        ("hh", "half_horizontal"), ("vhr", "half_vertical_right"), ("hhb", "half_horizontal_bottom"), ("bo", "border"), ("cbo", "curly_border"),
        ("gra", "gradient"), ("gru", "gradient_up"), ("bri", "bricks"), ("glb", "globe"), ("cre", "creeper"), ("sku", "skull"), ("flo", "flower"),
        ("moj", "mojang"), ("pig", "piglin"),
    ];
    c.rename("Patterns", "patterns");
    c.each("patterns", |p| {
        p.rename_with("Pattern", "pattern", |t| match t.as_str().and_then(|s| PATTERNS.iter().find(|(old, _)| *old == s)) {
            Some((_, new)) => string(format!("minecraft:{new}")),
            None => t,
        });
        let color = p.number("Color", 0.0) as i64;
        p.remove("Color");
        p.insert("color", string(dye(color)));
    });
}

/// `PlayerHeadBlockProfileFix`.
pub fn skull(c: &mut Compound) {
    let (owner, extra) = (c.get("SkullOwner").cloned(), c.get("ExtraType").cloned());
    if let Some(p) = owner.or(extra) {
        c.drop_all(&["SkullOwner", "ExtraType"]);
        c.insert("profile", items::profile(p));
    }
}

/// `BannerEntityCustomNameToOverrideComponentFix`.
pub fn ominous_banner(c: &mut Compound) {
    if c.str("CustomName").and_then(super::text::translation).as_deref() == Some("block.minecraft.ominous_banner") {
        let name = c.remove("CustomName").unwrap();
        c.insert("components", compound([("minecraft:item_name", name), ("minecraft:hide_additional_tooltip", Tag::Compound(Compound::new()))]));
    }
}

/// `TrialSpawnerConfigFix`.
pub fn trial_config(c: &mut Compound) {
    let mut config = Compound::new();
    for k in [
        "spawn_range",
        "total_mobs",
        "simultaneous_mobs",
        "total_mobs_added_per_player",
        "simultaneous_mobs_added_per_player",
        "ticks_between_spawn",
        "spawn_potentials",
        "loot_tables_to_eject",
        "items_to_drop_when_ominous",
    ] {
        if let Some(v) = c.remove(k) {
            config.insert(k, v);
        }
    }
    if !config.0.is_empty() {
        c.insert("normal_config", Tag::Compound(config));
    }
}

/// `TrialSpawnerConfigInRegistryFix`: the settings the game's own trial chambers wrote out in
/// full are named now.
pub fn trial_config_name(c: &mut Compound) {
    let (Some(normal), Some(ominous)) = (c.compound("normal_config"), c.compound("ominous_config")) else { return };
    let Some(name) = trial_name(normal, ominous) else { return };
    c.insert("normal_config", string(format!("minecraft:trial_chamber/{name}/normal")));
    c.insert("ominous_config", string(format!("minecraft:trial_chamber/{name}/ominous")));
}

fn trial_name(normal: &Compound, ominous: &Compound) -> Option<String> {
    // (name, mobs with weights, mobs at once, more per player, ticks between, gear when ominous)
    type Kind = (&'static str, &'static str, f64, f64, i64, &'static str);
    const KINDS: [Kind; 13] = [
        ("breeze", "breeze", 1.0, 0.5, 20, ""),
        ("melee/husk", "husk", 3.0, 0.5, 20, "melee"),
        ("melee/spider", "spider", 3.0, 0.5, 20, ""),
        ("melee/zombie", "zombie", 3.0, 0.5, 20, "melee"),
        ("ranged/poison_skeleton", "bogged", 3.0, 0.5, 20, "ranged"),
        ("ranged/skeleton", "skeleton", 3.0, 0.5, 20, "ranged"),
        ("ranged/stray", "stray", 3.0, 0.5, 20, "ranged"),
        ("slow_ranged/poison_skeleton", "bogged", 4.0, 2.0, 160, "ranged"),
        ("slow_ranged/skeleton", "skeleton", 4.0, 2.0, 160, "ranged"),
        ("slow_ranged/stray", "stray", 4.0, 2.0, 160, "ranged"),
        ("small_melee/baby_zombie", "zombie", 2.0, 0.5, 20, "melee"),
        ("small_melee/cave_spider", "cave_spider", 3.0, 0.5, 20, ""),
        ("small_melee/silverfish", "silverfish", 3.0, 0.5, 20, ""),
    ];
    let slime = ("small_melee/slime", "slime", 3.0, 0.5, 20, "");
    KINDS.iter().chain([&slime]).find(|k| trial_like(k, normal, ominous)).map(|k| k.0.to_string())
}

fn trial_like(&(name, mob, at_once, more, ticks, gear): &(&str, &str, f64, f64, i64, &str), normal: &Compound, ominous: &Compound) -> bool {
    let float = |v: f64| Tag::Float(v as f32);
    let spawns = |gear: &str| {
        let one = |fields: Vec<(&'static str, Tag)>, weight: i32| {
            let mut entity = Compound(fields.into_iter().map(|(k, v)| (k.to_string(), v)).collect());
            entity.insert("id", string(format!("minecraft:{mob}")));
            let mut data = Compound(vec![("entity".into(), Tag::Compound(entity))]);
            if !gear.is_empty() {
                let table = string(format!("minecraft:equipment/trial_chamber_{gear}"));
                data.insert("equipment", compound([("loot_table", table), ("slot_drop_chances", Tag::Float(0.0))]));
            }
            compound([("data", Tag::Compound(data)), ("weight", Tag::Int(weight))])
        };
        walk::list(match name {
            "small_melee/slime" => vec![one(vec![("Size", Tag::Int(1))], 3), one(vec![("Size", Tag::Int(2))], 1)],
            "small_melee/baby_zombie" => vec![one(vec![("IsBaby", Tag::Byte(1))], 1)],
            _ => vec![one(vec![], 1)],
        })
    };
    let mut plain = Compound(vec![
        ("simultaneous_mobs".into(), float(at_once)),
        ("simultaneous_mobs_added_per_player".into(), float(more)),
        ("spawn_potentials".into(), spawns("")),
        ("ticks_between_spawn".into(), Tag::Int(ticks as i32)),
    ]);
    if name == "breeze" {
        plain.insert("total_mobs", float(2.0));
        plain.insert("total_mobs_added_per_player", float(1.0));
    }
    if !same(&Tag::Compound(plain.clone()), &Tag::Compound(normal.clone())) {
        return false;
    }
    let loot = |table: &str, weight| compound([("data", string(format!("minecraft:spawners/ominous/trial_chamber/{table}"))), ("weight", Tag::Int(weight))]);
    let mut hard = Compound(vec![("loot_tables_to_eject".into(), walk::list(vec![loot("key", 3), loot("consumables", 7)]))]);
    if !gear.is_empty() {
        hard.insert("spawn_potentials", spawns(gear));
    } else if name == "breeze" {
        hard.insert("simultaneous_mobs", float(2.0));
        hard.insert("total_mobs", float(4.0));
    } else {
        hard.insert("simultaneous_mobs", float(4.0));
        hard.insert("total_mobs", float(12.0));
    }
    // Written with what changes, with everything, or with everything but the defaults.
    let mut full = plain;
    hard.0.iter().for_each(|(k, v)| full.insert(&**k, v.clone()));
    let mut short = full.clone();
    for (k, v) in [
        ("spawn_range", 4.0),
        ("total_mobs", 6.0),
        ("simultaneous_mobs", 2.0),
        ("total_mobs_added_per_player", 2.0),
        ("simultaneous_mobs_added_per_player", 1.0),
        ("ticks_between_spawn", 40.0),
    ] {
        if short.number(k, 0.0) == v {
            short.remove(k);
        }
    }
    let told = Tag::Compound(ominous.clone());
    [hard, full, short].into_iter().any(|c| same(&Tag::Compound(c), &told))
}

/// The same data, whatever the order of its fields.
pub fn same(a: &Tag, b: &Tag) -> bool {
    match (a, b) {
        (Tag::Compound(a), Tag::Compound(b)) => a.0.len() == b.0.len() && a.0.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w))),
        (Tag::List(_, a), Tag::List(_, b)) => a.len() == b.len() && a.iter().zip(b).all(|(v, w)| same(v, w)),
        _ => a == b,
    }
}

/// `ContainerBlockEntityLockPredicateFix`.
pub fn block_lock(c: &mut Compound) {
    if let Some(l) = c.remove("Lock").and_then(items::lock) {
        c.insert("lock", l);
    }
}

/// `JukeboxTicksSinceSongStartedFix`.
pub fn jukebox(c: &mut Compound) {
    let ticks = c.number("TickCount", 0.0) as i64 - c.number("RecordStartTick", 0.0) as i64;
    c.drop_all(&["IsPlaying", "TickCount", "RecordStartTick"]);
    if ticks > 0 {
        c.insert("ticks_since_song_started", Tag::Long(ticks));
    }
}

/// `BlockEntityFurnaceBurnTimeFix`.
pub fn furnace(c: &mut Compound) {
    c.rename("CookTime", "cooking_time_spent");
    c.rename("CookTimeTotal", "cooking_total_time");
    c.rename("BurnTime", "lit_time_remaining");
    if let Some(t) = c.get("lit_time_remaining").cloned() {
        c.insert("lit_total_time", t);
    }
}

/// `ParticleUnflatteningFix`: particles as they were typed in commands.
pub fn particle(t: &mut Tag) {
    let Tag::String(s) = &*t else { return };
    let (id, rest) = s.split_once(' ').map_or((s.as_str(), None), |(a, b)| (a, Some(b)));
    let id = if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") };
    let mut c = Compound(vec![("type".into(), string(&*id))]);
    if let Some(rest) = rest {
        let floats: Option<Vec<f32>> = rest.split(' ').map(|w| w.parse().ok()).collect();
        let floats = floats.unwrap_or_default();
        let color = |f: &[f32]| Tag::List(5, f.iter().map(|&f| Tag::Float(f)).collect());
        match walk::short(&id) {
            "item" => {
                let name = rest.split('{').next().unwrap_or("");
                c.insert("item", compound([("Count", Tag::Int(1)), ("id", string(name))]));
            }
            "block" | "block_marker" | "falling_dust" | "dust_pillar" => c.insert("block_state", typed_state(rest)),
            "dust" if floats.len() >= 4 => {
                c.insert("color", color(&floats[..3]));
                c.insert("scale", Tag::Float(floats[3]));
            }
            "dust_color_transition" if floats.len() >= 7 => {
                c.insert("from_color", color(&floats[..3]));
                c.insert("to_color", color(&floats[4..7]));
                c.insert("scale", Tag::Float(floats[3]));
            }
            "sculk_charge" if !floats.is_empty() => c.insert("roll", Tag::Float(floats[0])),
            "vibration" if floats.len() >= 4 => {
                let at = Tag::IntArray(floats[..3].iter().map(|f| f.floor() as i32).collect());
                c.insert("destination", compound([("type", string("minecraft:block")), ("pos", at)]));
                c.insert("arrival_in_ticks", Tag::Int(floats[3] as i32));
            }
            "shriek" if !floats.is_empty() => c.insert("delay", Tag::Int(floats[0] as i32)),
            _ => {}
        }
    }
    *t = Tag::Compound(c);
}

fn typed_state(s: &str) -> Tag {
    let (name, props) = s.split_once('[').map_or((s, ""), |(a, b)| (a, b.trim_end_matches(']')));
    let name = if name.contains(':') { name.to_string() } else { format!("minecraft:{name}") };
    let mut c = Compound(vec![("Name".into(), Tag::String(name))]);
    let props: Vec<_> = props.split(',').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.trim().to_string(), string(v.trim().trim_matches('"')))).collect();
    if !props.is_empty() {
        c.insert("Properties", Tag::Compound(Compound(props)));
    }
    Tag::Compound(c)
}
