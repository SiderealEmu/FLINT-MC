//! Villagers until their own AI lands: their `VillagerData` (the biome type, profession and
//! level that pick their looks), its saving, and the rest of their save kept as it was loaded
//! (trades, gossip, experience...) so curing a zombie villager or reloading a world loses
//! nothing. Zombie villagers share the data helpers.

use super::super::data::Value;
use super::super::spawn::{self, Group};
use super::super::types_gen::{id as ty, meta};
use super::super::{Cx, Mob, SpawnReason};
use super::{Behavior, Kind};
use crate::nbt::{Compound, Tag};

/// `VillagerType` registry order (the network ids).
pub const TYPES: [&str; 7] = ["desert", "jungle", "plains", "savanna", "snow", "swamp", "taiga"];
/// `VillagerProfession` registry order (the network ids).
pub const PROFESSIONS: [&str; 15] = [
    "none",
    "armorer",
    "butcher",
    "cartographer",
    "cleric",
    "farmer",
    "fisherman",
    "fletcher",
    "leatherworker",
    "librarian",
    "mason",
    "nitwit",
    "shepherd",
    "toolsmith",
    "weaponsmith",
];
pub const PLAINS: i32 = 2;

/// Vanilla `VillagerData`: type and profession as registry ids, level 1 to 5.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Data {
    pub ty: i32,
    pub profession: i32,
    pub level: i32,
}

impl Data {
    /// `Villager.createDefaultVillagerData`: plains, no profession, level 1.
    pub const DEFAULT: Data = Data { ty: PLAINS, profession: 0, level: 1 };
}

/// The data ids of the villager data and its "finalized" flag for this type.
fn keys(t: u16) -> (u8, u8) {
    if t == ty::ZOMBIE_VILLAGER {
        (meta::ZOMBIE_VILLAGER_VILLAGER_DATA, meta::ZOMBIE_VILLAGER_VILLAGER_DATA_FINALIZED)
    } else {
        (meta::VILLAGER_VILLAGER_DATA, meta::VILLAGER_VILLAGER_DATA_FINALIZED)
    }
}

pub fn get(m: &Mob) -> Data {
    match m.data.get(keys(m.ty).0) {
        Value::Villager { ty, profession, level } => Data { ty: *ty, profession: *profession, level: *level },
        _ => Data::DEFAULT,
    }
}

pub fn set(m: &mut Mob, d: Data) {
    m.data.set(keys(m.ty).0, Value::Villager { ty: d.ty, profession: d.profession, level: d.level.max(1) });
}

pub fn finalized(m: &Mob) -> bool {
    m.data.bool(keys(m.ty).1)
}

pub fn set_finalized(m: &mut Mob, on: bool) {
    m.data.set_bool(keys(m.ty).1, on);
}

/// `VillagerType.byBiome`: desert, jungle, savanna, snow, swamp or taiga biomes, else plains.
pub fn type_by_biome(biome: &str) -> i32 {
    let t = match biome {
        "badlands" | "desert" | "eroded_badlands" | "wooded_badlands" => "desert",
        "bamboo_jungle" | "jungle" | "sparse_jungle" => "jungle",
        "savanna_plateau" | "savanna" | "windswept_savanna" => "savanna",
        "deep_frozen_ocean" | "frozen_ocean" | "frozen_river" | "ice_spikes" | "snowy_beach" | "snowy_taiga" | "snowy_plains" | "grove" | "snowy_slopes"
        | "frozen_peaks" | "jagged_peaks" | "ice_caves" => "snow",
        "swamp" | "mangrove_swamp" => "swamp",
        "old_growth_spruce_taiga" | "old_growth_pine_taiga" | "windswept_gravelly_hills" | "windswept_hills" | "taiga" | "windswept_forest" => "taiga",
        _ => "plains",
    };
    TYPES.iter().position(|&n| n == t).unwrap_or(PLAINS as usize) as i32
}

/// `VillagerDataHolder.finalizeVillagerType`: the first time, take the type of the biome here.
pub fn finalize_type(m: &mut Mob, cx: &Cx) {
    if finalized(m) {
        return;
    }
    let p = m.block_pos();
    let biome = cx.view.biome(p[0], p[1], p[2]);
    let name = crate::data::blocks::registry().biomes.get(biome as usize).map_or("plains", |b| b.0);
    let d = Data { ty: type_by_biome(name), ..get(m) };
    set(m, d);
    set_finalized(m, true);
}

/// `VillagerData.CODEC`.
pub fn to_nbt(d: Data) -> Tag {
    let mut c = Compound::new();
    let name = |list: &[&str], i: i32| format!("minecraft:{}", list.get(i as usize).copied().unwrap_or(list[0]));
    c.insert("level", Tag::Int(d.level));
    c.insert("profession", Tag::String(name(&PROFESSIONS, d.profession)));
    c.insert("type", Tag::String(name(&TYPES, d.ty)));
    Tag::Compound(c)
}

/// `VillagerData.CODEC` reading: missing (or unknown) parts take the defaults.
pub fn from_nbt(t: &Tag) -> Option<Data> {
    let c = t.as_compound()?;
    let find = |list: &[&str], k: &str| c.str(k).and_then(|s| list.iter().position(|&n| n == s.strip_prefix("minecraft:").unwrap_or(s))).map(|i| i as i32);
    Some(Data {
        ty: find(&TYPES, "type").unwrap_or(PLAINS),
        profession: find(&PROFESSIONS, "profession").unwrap_or(0),
        level: c.int("level").map_or(1, |l| (l as i32).max(1)),
    })
}

/// The save keys villagers keep until their behaviour reads them.
const KEPT: [&str; 8] = ["Offers", "Gossips", "Xp", "FoodLevel", "LastRestock", "LastGossipDecay", "RestocksToday", "Inventory"];

/// The kept part of a villager's save.
pub fn kept(m: &mut Mob) -> &mut Compound {
    if !matches!(m.kind, Kind::Villager { .. }) {
        m.kind = Kind::Villager { kept: Box::default() };
    }
    match &mut m.kind {
        Kind::Villager { kept } => kept,
        _ => unreachable!(),
    }
}

/// Vanilla `Villager` (data and saving only).
pub struct Villager;
pub static VILLAGER: Villager = Villager;

impl Behavior for Villager {
    fn create(&self, m: &mut Mob) {
        set(m, Data::DEFAULT);
        kept(m);
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if m.spawn_reason == SpawnReason::Breeding {
            let d = Data { profession: 0, ..get(m) };
            set(m, d);
        }
        finalize_type(m, cx);
        spawn::finalize_base(m, cx, group);
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("VillagerData", to_nbt(get(m)));
        c.insert("VillagerDataFinalized", Tag::Byte(finalized(m) as i8));
        if let Kind::Villager { kept } = &m.kind {
            for k in KEPT {
                if let Some(v) = kept.get(k) {
                    c.insert(k, v.clone());
                }
            }
        }
        if c.get("Xp").is_none() {
            c.insert("Xp", Tag::Int(0));
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        let d = c.get("VillagerData").and_then(from_nbt);
        if c.int("VillagerDataFinalized").unwrap_or(0) != 0 || d.is_some() {
            set_finalized(m, true);
            set(m, d.unwrap_or(Data::DEFAULT));
        }
        let kept = kept(m);
        for k in KEPT {
            if let Some(v) = c.get(k) {
                kept.insert(k, v.clone());
            }
        }
    }
}
