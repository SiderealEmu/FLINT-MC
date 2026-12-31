//! Player attributes (vanilla `AttributeMap`): base values plus the modifiers that held
//! and worn items, their enchantments, mob effects and sprinting add. Java clients get the
//! synced ones (`update_attributes`); the armor bar, the attack cooldown indicator and
//! client-side mining speed all come from them.

use super::effect;
use super::item::ItemStack;
use super::player::Player;
use crate::nbt::{Compound, Tag};

// Registry ids (`minecraft:attribute`, also the Java network id).
pub const ARMOR: u8 = 1;
pub const ARMOR_TOUGHNESS: u8 = 2;
pub const ATTACK_KNOCKBACK: u8 = 4;
pub const ATTACK_DAMAGE: u8 = 3;
pub const ATTACK_SPEED: u8 = 5;
pub const BLOCK_INTERACTION_RANGE: u8 = 8;
pub const BURNING_TIME: u8 = 10;
pub const ENTITY_INTERACTION_RANGE: u8 = 13;
pub const EXPLOSION_KNOCKBACK_RESISTANCE: u8 = 12;
pub const JUMP_STRENGTH: u8 = 19;
pub const KNOCKBACK_RESISTANCE: u8 = 20;
pub const LUCK: u8 = 21;
pub const MAX_ABSORPTION: u8 = 22;
pub const MAX_HEALTH: u8 = 23;
pub const MINING_EFFICIENCY: u8 = 24;
pub const MOVEMENT_SPEED: u8 = 26;
pub const OXYGEN_BONUS: u8 = 28;
pub const SAFE_FALL_DISTANCE: u8 = 29;
pub const SCALE: u8 = 30;
pub const SNEAKING_SPEED: u8 = 31;
pub const SUBMERGED_MINING_SPEED: u8 = 34;
pub const SWEEPING_DAMAGE_RATIO: u8 = 35;
pub const WATER_MOVEMENT_EFFICIENCY: u8 = 37;
pub const MOVEMENT_EFFICIENCY: u8 = 25;
pub const WAYPOINT_TRANSMIT_RANGE: u8 = 38;

pub const COUNT: usize = 40;

/// Every attribute, by its registry id.
pub const NAMES: [&str; COUNT] = [
    "air_drag_modifier", "armor", "armor_toughness", "attack_damage", "attack_knockback",
    "attack_speed", "below_name_distance", "block_break_speed", "block_interaction_range", "bounciness",
    "burning_time", "camera_distance", "explosion_knockback_resistance", "entity_interaction_range",
    "fall_damage_multiplier", "flying_speed", "follow_range", "friction_modifier", "gravity",
    "jump_strength", "knockback_resistance", "luck", "max_absorption", "max_health",
    "mining_efficiency", "movement_efficiency", "movement_speed", "name_tag_distance", "oxygen_bonus",
    "safe_fall_distance", "scale", "sneaking_speed", "spawn_reinforcements", "step_height",
    "submerged_mining_speed", "sweeping_damage_ratio", "tempt_range", "water_movement_efficiency",
    "waypoint_transmit_range", "waypoint_receive_range",
];

/// A player's attributes (vanilla `Player.createAttributes`): registry id, name, the
/// player's base value, range, and whether vanilla syncs it to the client.
const TRACKED: &[(u8, &str, f64, f64, f64, bool)] = &[
    (0, "air_drag_modifier", 1.0, 0.0, 2048.0, true),
    (ARMOR, "armor", 0.0, 0.0, 30.0, true),
    (ARMOR_TOUGHNESS, "armor_toughness", 0.0, 0.0, 20.0, true),
    (ATTACK_DAMAGE, "attack_damage", 1.0, 0.0, 2048.0, false),
    (4, "attack_knockback", 0.0, 0.0, 5.0, false),
    (ATTACK_SPEED, "attack_speed", 4.0, 0.0, 1024.0, true),
    (6, "below_name_distance", 10.0, 0.0, 512.0, true),
    (7, "block_break_speed", 1.0, 0.0, 1024.0, true),
    (BLOCK_INTERACTION_RANGE, "block_interaction_range", 4.5, 0.0, 64.0, true),
    (9, "bounciness", 0.0, 0.0, 1.0, true),
    (BURNING_TIME, "burning_time", 1.0, 0.0, 1024.0, true),
    (11, "camera_distance", 4.0, 0.0, 32.0, true),
    (EXPLOSION_KNOCKBACK_RESISTANCE, "explosion_knockback_resistance", 0.0, 0.0, 1.0, true),
    (ENTITY_INTERACTION_RANGE, "entity_interaction_range", 3.0, 0.0, 64.0, true),
    (14, "fall_damage_multiplier", 1.0, 0.0, 100.0, true),
    (17, "friction_modifier", 1.0, 0.0, 2048.0, true),
    (18, "gravity", 0.08, -1.0, 1.0, true),
    (JUMP_STRENGTH, "jump_strength", 0.42f32 as f64, 0.0, 32.0, true),
    (KNOCKBACK_RESISTANCE, "knockback_resistance", 0.0, -2.0, 1.0, false),
    (LUCK, "luck", 0.0, -1024.0, 1024.0, true),
    (MAX_ABSORPTION, "max_absorption", 0.0, 0.0, 2048.0, true),
    (MAX_HEALTH, "max_health", 20.0, 1.0, 1024.0, true),
    (MINING_EFFICIENCY, "mining_efficiency", 0.0, 0.0, 1024.0, true),
    (25, "movement_efficiency", 0.0, 0.0, 1.0, true),
    (MOVEMENT_SPEED, "movement_speed", 0.1f32 as f64, 0.0, 1024.0, true),
    (27, "name_tag_distance", 64.0, 0.0, 512.0, true),
    (OXYGEN_BONUS, "oxygen_bonus", 0.0, 0.0, 1024.0, true),
    (SAFE_FALL_DISTANCE, "safe_fall_distance", 3.0, -1024.0, 1024.0, true),
    (30, "scale", 1.0, 0.0625, 16.0, true),
    (SNEAKING_SPEED, "sneaking_speed", 0.3, 0.0, 1.0, true),
    (33, "step_height", 0.6, 0.0, 10.0, true),
    (SUBMERGED_MINING_SPEED, "submerged_mining_speed", 0.2, 0.0, 20.0, true),
    (SWEEPING_DAMAGE_RATIO, "sweeping_damage_ratio", 0.0, 0.0, 1.0, true),
    (WATER_MOVEMENT_EFFICIENCY, "water_movement_efficiency", 0.0, 0.0, 1.0, true),
    (WAYPOINT_TRANSMIT_RANGE, "waypoint_transmit_range", 6.0e7, 0.0, 6.0e7, false),
    (39, "waypoint_receive_range", 6.0e7, 0.0, 6.0e7, false),
];

/// Whether players have this attribute at all.
pub fn player_has(id: u8) -> bool {
    TRACKED.iter().any(|t| t.0 == id)
}

/// A player's default base value of an attribute.
pub fn player_default(id: u8) -> f64 {
    TRACKED.iter().find(|t| t.0 == id).map_or(0.0, |t| t.2)
}

/// Vanilla's saved operation names, by our operation number.
pub const OPERATIONS: [&str; 3] = ["add_value", "add_multiplied_base", "add_multiplied_total"];

/// Base values and permanent modifiers from a player's save (vanilla `attributes`, which
/// `/attribute` changes): (attribute, base, modifiers).
pub fn saved(p: &Player) -> Vec<(u8, f64, Vec<Modifier>)> {
    read_saved(&p.extra)
}

/// `AttributeModifier.CODEC`.
pub fn read_modifier(t: &Tag) -> Option<Modifier> {
    let m = t.as_compound()?;
    let op = OPERATIONS.iter().position(|o| Some(*o) == m.str("operation"))? as u8;
    Some(Modifier { id: super::codec::id(m.get("id")?).val?, amount: m.get("amount")?.as_f64()?, op })
}

fn read_saved(data: &Compound) -> Vec<(u8, f64, Vec<Modifier>)> {
    let Some(list) = data.list("attributes") else { return Vec::new() };
    let mut out = Vec::new();
    for t in list {
        let Some(c) = t.as_compound() else { continue };
        let Some(id) = c.get("id").and_then(crate::nbt::Tag::as_str).and_then(by_name) else { continue };
        let base = c.get("base").and_then(crate::nbt::Tag::as_f64).unwrap_or(0.0);
        out.push((id, base, c.list("modifiers").unwrap_or(&[]).iter().filter_map(read_modifier).collect()));
    }
    out
}

/// What `/attribute` added goes with a player's body, while the base values stay.
pub fn forget_modifiers(data: &mut Compound) {
    let Some(Tag::List(kind, list)) = data.remove("attributes") else { return };
    let without = |mut t: Tag| {
        if let Tag::Compound(c) = &mut t {
            c.remove("modifiers");
        }
        t
    };
    data.insert("attributes", Tag::List(kind, list.into_iter().map(without).collect()));
}

/// `Player.readAdditionalSaveData`: who joins walks at the speed of their abilities, whatever base
/// value they had been given.
pub fn walk_as_able(data: &mut Compound) {
    let speed = data.compound("abilities").and_then(|a| a.get("walkSpeed")).and_then(Tag::as_f64).map_or(0.1, |v| v as f32);
    if let Some((_, _, mods)) = read_saved(data).into_iter().find(|s| s.0 == MOVEMENT_SPEED) {
        save(data, MOVEMENT_SPEED, speed as f64, &mods);
    }
}

/// Write one attribute into a player's save, in place of what it said.
pub fn save(data: &mut Compound, a: u8, base: f64, mods: &[Modifier]) {
    let Some(name) = TRACKED.iter().find(|t| t.0 == a).map(|t| t.1) else { return };
    let is = |t: &Tag| t.as_compound().and_then(|c| c.get("id")).and_then(Tag::as_str).and_then(by_name) == Some(a);
    let mut list: Vec<Tag> = data.list("attributes").unwrap_or(&[]).iter().filter(|t| !is(t)).cloned().collect();
    let mut c = Compound::new();
    c.insert("id", Tag::String(format!("minecraft:{name}")));
    c.insert("base", Tag::Double(base));
    if !mods.is_empty() {
        let write = |m: &Modifier| {
            let mut c = Compound::new();
            c.insert("id", Tag::String(m.id.clone()));
            c.insert("amount", Tag::Double(m.amount));
            c.insert("operation", Tag::String(OPERATIONS[m.op as usize].into()));
            Tag::Compound(c)
        };
        c.insert("modifiers", Tag::List(10, mods.iter().map(write).collect()));
    }
    list.push(Tag::Compound(c));
    data.insert("attributes", Tag::List(10, list));
}

/// Vanilla saves the modifiers of running effects with the attributes and takes them back from
/// there. Flint works a player's out from the effects, so they only pass through the save:
/// loading takes them out here, saving puts them in.
pub fn take_effect_modifiers(data: &mut Compound) {
    let ours = |id: &str| (0..effect::COUNT as u8).filter_map(effect::modifier).any(|m| id.strip_prefix("minecraft:") == Some(m.1));
    for (a, base, mut mods) in read_saved(data) {
        let n = mods.len();
        mods.retain(|m| !ours(&m.id));
        if mods.len() != n {
            save(data, a, base, &mods);
        }
    }
}

pub fn put_effect_modifiers(p: &Player, data: &mut Compound) {
    for e in &p.effects {
        let Some((name, id, amount, op)) = effect::modifier(e.id) else { continue };
        let Some(a) = by_name(name) else { continue };
        let (base, mut mods) = read_saved(data).into_iter().find(|s| s.0 == a).map_or((player_default(a), Vec::new()), |s| (s.1, s.2));
        mods.push(Modifier { id: format!("minecraft:{id}"), amount: amount * (e.amplifier as f64 + 1.0), op });
        save(data, a, base, &mods);
    }
}

/// The attributes a player has of their own (vanilla `AttributeMap.attributes`), a bit for each:
/// what something once changed, and four that every player's tick or speed asks for.
pub fn in_use(list: &[Attr]) -> u64 {
    let changed = list.iter().filter(|a| a.mods.iter().any(|m| !m.id.starts_with("flint:")));
    changed.map(|a| a.id).chain([BLOCK_INTERACTION_RANGE, ENTITY_INTERACTION_RANGE, WAYPOINT_TRANSMIT_RANGE, MOVEMENT_SPEED]).fold(0, |all, a| all | 1 << a)
}

/// Those are in the save, also with nothing but their base value.
pub fn put_used(p: &Player, data: &mut Compound) {
    let there = read_saved(data).iter().fold(0u64, |all, s| all | 1 << s.0);
    for t in TRACKED.iter().filter(|t| (p.attrs_used & !there) >> t.0 & 1 != 0) {
        save(data, t.0, t.2, &[]);
    }
}

pub fn by_name(n: &str) -> Option<u8> {
    let n = n.strip_prefix("minecraft:").unwrap_or(n);
    TRACKED.iter().find(|t| t.1 == n).map(|t| t.0)
}

/// A modifier: its id (`minecraft:...`), amount, and operation (0 add, 1 multiply base,
/// 2 multiply total).
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Modifier {
    pub id: String,
    pub amount: f64,
    pub op: u8,
}

/// One attribute as the client gets it: base value and modifiers.
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Attr {
    pub id: u8,
    pub base: f64,
    pub mods: Vec<Modifier>,
}

impl Attr {
    /// Vanilla `AttributeInstance.calculateValue`.
    pub fn value(&self) -> f64 {
        let mut v = self.base;
        for m in self.mods.iter().filter(|m| m.op == 0) {
            v += m.amount;
        }
        let mut r = v;
        for m in self.mods.iter().filter(|m| m.op == 1) {
            r += v * m.amount;
        }
        for m in self.mods.iter().filter(|m| m.op == 2) {
            r *= 1.0 + m.amount;
        }
        let (min, max) = TRACKED.iter().find(|t| t.0 == self.id).map_or((f64::MIN, f64::MAX), |t| (t.3, t.4));
        if r.is_nan() { min } else { r.clamp(min, max) }
    }

    /// What a client takes it to be before it hears of it.
    pub fn is_default(&self) -> bool {
        self.mods.is_empty() && self.base == player_default(self.id)
    }

    pub fn synced(&self) -> bool {
        TRACKED.iter().any(|t| t.0 == self.id && t.5)
    }
}

/// Equipment slots as vanilla names them, with their inventory slot.
const SLOTS: [(&str, u8); 8] = [("mainhand", 1), ("offhand", 2), ("feet", 3), ("legs", 4), ("chest", 5), ("head", 6), ("body", 7), ("saddle", 8)];

/// Whether an `EquipmentSlotGroup` name covers a slot.
fn group_has(group: &str, slot: &str) -> bool {
    match group {
        "any" => true,
        "hand" => slot == "mainhand" || slot == "offhand",
        "armor" => matches!(slot, "feet" | "legs" | "chest" | "head" | "body"),
        g => g == slot,
    }
}

/// Enchantments with attribute effects: name, slot group, attribute, modifier id, and how
/// the amount grows with the level.
const ENCH_ATTRS: &[(&str, &str, u8, &str, fn(f32) -> f32, u8)] = &[
    ("efficiency", "mainhand", MINING_EFFICIENCY, "enchantment.efficiency", |l| l * l + 1.0, 0),
    ("sweeping_edge", "mainhand", SWEEPING_DAMAGE_RATIO, "enchantment.sweeping_edge", |l| l / (l + 1.0), 0),
    ("aqua_affinity", "head", SUBMERGED_MINING_SPEED, "enchantment.aqua_affinity", |l| 4.0 * l, 2),
    ("respiration", "head", OXYGEN_BONUS, "enchantment.respiration", |l| l, 0),
    ("depth_strider", "feet", WATER_MOVEMENT_EFFICIENCY, "enchantment.depth_strider", |l| 0.333_333_34 * l, 0),
    ("swift_sneak", "legs", SNEAKING_SPEED, "enchantment.swift_sneak", |l| 0.15 * l, 0),
    ("fire_protection", "armor", BURNING_TIME, "enchantment.fire_protection", |l| -0.15 * l, 1),
    ("blast_protection", "armor", EXPLOSION_KNOCKBACK_RESISTANCE, "enchantment.blast_protection", |l| 0.15 * l, 0),
];

/// Soul Speed's attribute effects while it runs (`EnchantmentAttributeEffect`s).
pub fn soul_speed(level: u8) -> [(u8, f64); 2] {
    [(MOVEMENT_SPEED, (0.0405f32 + 0.0105f32 * (level as f32 - 1.0)) as f64), (MOVEMENT_EFFICIENCY, 1.0)]
}

/// Every modifier one item gives in one slot.
pub fn item_modifiers(s: &ItemStack, slot: &str, slot_kind: u8, out: &mut impl FnMut(u8, String, f64, u8)) {
    if s.is_empty() {
        return;
    }
    let maxd = s.max_damage();
    if maxd > 0 && s.damage() >= maxd {
        return; // broken items give nothing
    }
    match s.component("attribute_modifiers") {
        Some(t) => {
            // An override: [{type, id, amount, operation, slot}] (or the older {modifiers: [...]}).
            let list = match t {
                Tag::List(_, l) => Some(l),
                Tag::Compound(c) => match c.get("modifiers") {
                    Some(Tag::List(_, l)) => Some(l),
                    _ => None,
                },
                _ => None,
            };
            for m in list.into_iter().flatten().filter_map(Tag::as_compound) {
                let Some(attr) = m.str("type").and_then(by_name) else { continue };
                if !group_has(m.str("slot").unwrap_or("any"), slot) {
                    continue;
                }
                let op = match m.str("operation").unwrap_or("add_value") {
                    "add_multiplied_base" => 1,
                    "add_multiplied_total" => 2,
                    _ => 0,
                };
                let id = m.str("id").unwrap_or("minecraft:unknown");
                let id = if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") };
                out(attr, id, m.get("amount").and_then(Tag::as_f64).unwrap_or(0.0), op);
            }
        }
        None => {
            let info = s.info();
            if slot == "mainhand" && (info.attack_damage != 0.0 || info.attack_speed != 0.0) {
                out(ATTACK_DAMAGE, "minecraft:base_attack_damage".into(), info.attack_damage as f64, 0);
                out(ATTACK_SPEED, "minecraft:base_attack_speed".into(), info.attack_speed as f64, 0);
            }
            if slot_kind >= 3 && info.equip_slot == slot_kind {
                // Body armour (horses, wolves) names its modifiers "armor.body"; a saddle gives none.
                let piece = ["boots", "leggings", "chestplate", "helmet", "body", "saddle"][(slot_kind - 3) as usize];
                if info.armor > 0.0 {
                    out(ARMOR, format!("minecraft:armor.{piece}"), info.armor as f64, 0);
                    out(ARMOR_TOUGHNESS, format!("minecraft:armor.{piece}"), info.toughness as f64, 0);
                }
                if info.knockback_resistance > 0.0 {
                    out(KNOCKBACK_RESISTANCE, format!("minecraft:armor.{piece}"), info.knockback_resistance as f64, 0);
                }
                if slot_kind == 6 && info.armor == 0.0 && (info.name == "carved_pumpkin" || info.name.ends_with("_skull") || info.name.ends_with("_head")) {
                    out(WAYPOINT_TRANSMIT_RANGE, "minecraft:waypoint_transmit_range_hide".into(), -1.0, 2);
                }
            }
        }
    }
    for &(ench, group, attr, id, amount, op) in ENCH_ATTRS {
        if group_has(group, slot) {
            let level = s.enchantment(ench);
            if level > 0 {
                out(attr, format!("minecraft:{id}/{slot}"), amount(level as f32) as f64, op);
            }
        }
    }
    if super::enchant_fx::any() {
        if let Some(i) = super::enchant_fx::SLOTS.iter().position(|s| *s == slot) {
            super::enchant_fx::item_attributes(s, i, out);
        }
    }
}

/// Visit every modifier the player has.
fn modifiers(p: &Player, mut out: impl FnMut(u8, String, f64, u8)) {
    for (s, (slot, kind)) in p.worn.iter().zip(SLOTS) {
        item_modifiers(s, slot, kind, &mut out);
    }
    for e in &p.effects {
        if let Some((attr, id, amount, op)) = effect::modifier(e.id) {
            let Some(attr) = by_name(attr) else { continue };
            out(attr, format!("minecraft:{id}"), amount * (e.amplifier as f64 + 1.0), op);
        }
    }
    for (a, m) in &p.bonuses {
        out(*a, m.id.clone(), m.amount, m.op);
    }
    if p.boots.soul_speed > 0 {
        for (a, amount) in soul_speed(p.boots.soul_speed) {
            out(a, "minecraft:enchantment.soul_speed/feet".into(), amount, 0);
        }
    }
    if let Some(fx) = &p.fx {
        fx.modifiers(&mut out);
    }
    if p.sprinting {
        out(MOVEMENT_SPEED, "minecraft:sprinting".into(), 0.3f32 as f64, 2);
    }
    // `ServerPlayer.updatePlayerAttributes`.
    if p.gamemode == 1 {
        out(BLOCK_INTERACTION_RANGE, "minecraft:creative_mode_block_range".into(), 0.5, 0);
        out(ENTITY_INTERACTION_RANGE, "minecraft:creative_mode_entity_range".into(), 2.0, 0);
    }
    // Combat rules without the attack cooldown: the weapon recharges at once, which also
    // keeps the cooldown meter off a Java player's screen.
    if p.melee.no_cooldown {
        out(ATTACK_SPEED, "flint:no_attack_cooldown".into(), 1024.0, 0);
    }
    // A plugin holds them where they are. (In water a client swims at a speed of its own, but
    // the more of this last one it has, the more it goes by the speed on land. Off the ground
    // that is half at most, so in deep water they still get on at a third of their speed.)
    if p.stays_put() {
        out(MOVEMENT_SPEED, "flint:held_still".into(), -1.0, 2);
        out(JUMP_STRENGTH, "flint:held_still".into(), -1.0, 2);
        out(WATER_MOVEMENT_EFFICIENCY, "flint:held_still".into(), 1.0, 0);
    }
    // `updateFrozenEffectMovementSpeedPenalty`: slower the more frozen.
    if p.env.frozen > 0 {
        let percent = p.env.frozen.min(140) as f32 / 140.0;
        out(MOVEMENT_SPEED, "minecraft:powder_snow".into(), (-0.05f32 * percent) as f64, 0);
    }
}

/// Every tracked attribute with its modifiers.
pub fn snapshot(p: &Player) -> Vec<Attr> {
    let mut list: Vec<Attr> = TRACKED.iter().map(|t| Attr { id: t.0, base: t.2, mods: Vec::new() }).collect();
    for (id, base, mods) in saved(p) {
        if let Some(a) = list.iter_mut().find(|a| a.id == id) {
            a.base = base;
            a.mods = mods;
        }
    }
    modifiers(p, |attr, id, amount, op| {
        if let Some(a) = list.iter_mut().find(|a| a.id == attr) {
            // One modifier per id, the last one wins (vanilla replaces by id).
            a.mods.retain(|m| m.id != id);
            a.mods.push(Modifier { id, amount, op });
        }
    });
    list
}

/// Each attribute's value, indexed by registry id.
pub fn values(list: &[Attr]) -> [f64; COUNT] {
    let mut v = [0.0; COUNT];
    for t in TRACKED {
        v[t.0 as usize] = t.2;
    }
    for a in list {
        v[a.id as usize] = a.value();
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_like_vanilla() {
        let mut a = Attr { id: MOVEMENT_SPEED, base: 0.1f32 as f64, mods: vec![] };
        a.mods.push(Modifier { id: "minecraft:effect.speed".into(), amount: 0.2f32 as f64 * 2.0, op: 2 });
        a.mods.push(Modifier { id: "minecraft:sprinting".into(), amount: 0.3f32 as f64, op: 2 });
        assert!((a.value() - 0.1 * 1.4 * 1.3).abs() < 1e-6);
        let b = Attr { id: ARMOR, base: 0.0, mods: vec![Modifier { id: "x".into(), amount: 40.0, op: 0 }] };
        assert_eq!(b.value(), 30.0);
        let c = Attr { id: BURNING_TIME, base: 1.0, mods: vec![Modifier { id: "x".into(), amount: -0.6, op: 1 }, Modifier { id: "y".into(), amount: -0.15, op: 1 }] };
        assert!((c.value() - 0.25).abs() < 1e-9);
    }

    /// `Player.readAdditionalSaveData`: the speed somebody had been given ends as they leave.
    #[test]
    fn players_join_at_their_own_speed() {
        let speed = |d: &Compound| read_saved(d).into_iter().find(|s| s.0 == MOVEMENT_SPEED).map(|s| (s.1, s.2.len()));
        let mut d = Compound::new();
        walk_as_able(&mut d);
        assert_eq!(speed(&d), None);
        save(&mut d, MOVEMENT_SPEED, 0.7, &[Modifier { id: "f:mod".into(), amount: 1.0, op: 1 }]);
        walk_as_able(&mut d);
        assert_eq!(speed(&d), Some((0.1f32 as f64, 1)));
        let mut able = Compound::new();
        able.insert("walkSpeed", Tag::Float(0.25));
        d.insert("abilities", Tag::Compound(able));
        walk_as_able(&mut d);
        assert_eq!(speed(&d), Some((0.25, 1)));
    }
}
