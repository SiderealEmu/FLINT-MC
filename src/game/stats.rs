//! Player statistics (vanilla 26.4.1 `Stats`, `StatsCounter`, `ServerStatsCounter`): one
//! counter per stat type and value, saved as `<world>/players/stats/<uuid>.json` the way
//! vanilla saves them. The counters change only through `Sim::award_stat` and
//! `Sim::reset_stat` (sim/stats.rs), which also keep scoreboard objectives with a stat
//! criterion up to date.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use uuid::Uuid;

use super::codec::java_escape;

/// Stat types in `minecraft:stat_type` registry order (the ids the award packet uses).
pub const MINED: u8 = 0;
pub const CRAFTED: u8 = 1;
pub const USED: u8 = 2;
pub const BROKEN: u8 = 3;
pub const PICKED_UP: u8 = 4;
pub const DROPPED: u8 = 5;
pub const KILLED: u8 = 6;
pub const KILLED_BY: u8 = 7;
pub const CUSTOM: u8 = 8;
pub const TYPES: [&str; 9] = ["mined", "crafted", "used", "broken", "picked_up", "dropped", "killed", "killed_by", "custom"];

/// `minecraft:custom_stat` in registry order.
pub const CUSTOM_NAMES: [&str; 78] = [
    "leave_game",
    "play_time",
    "total_world_time",
    "time_since_death",
    "time_since_rest",
    "sneak_time",
    "walk_one_cm",
    "crouch_one_cm",
    "sprint_one_cm",
    "walk_on_water_one_cm",
    "fall_one_cm",
    "climb_one_cm",
    "fly_one_cm",
    "walk_under_water_one_cm",
    "minecart_one_cm",
    "boat_one_cm",
    "pig_one_cm",
    "happy_ghast_one_cm",
    "horse_one_cm",
    "aviate_one_cm",
    "swim_one_cm",
    "strider_one_cm",
    "nautilus_one_cm",
    "jump",
    "drop",
    "damage_dealt",
    "damage_dealt_absorbed",
    "damage_dealt_resisted",
    "damage_taken",
    "damage_blocked_by_shield",
    "damage_absorbed",
    "damage_resisted",
    "deaths",
    "mob_kills",
    "animals_bred",
    "player_kills",
    "fish_caught",
    "talked_to_villager",
    "traded_with_villager",
    "eat_cake_slice",
    "fill_cauldron",
    "use_cauldron",
    "clean_armor",
    "clean_banner",
    "clean_shulker_box",
    "interact_with_brewingstand",
    "interact_with_beacon",
    "inspect_dropper",
    "inspect_hopper",
    "inspect_dispenser",
    "play_noteblock",
    "tune_noteblock",
    "pot_flower",
    "trigger_trapped_chest",
    "open_enderchest",
    "enchant_item",
    "play_record",
    "interact_with_furnace",
    "interact_with_crafting_table",
    "open_chest",
    "sleep_in_bed",
    "sleep_in_straw_bed",
    "open_shulker_box",
    "open_barrel",
    "interact_with_blast_furnace",
    "interact_with_smoker",
    "interact_with_lectern",
    "interact_with_campfire",
    "interact_with_cartography_table",
    "interact_with_loom",
    "interact_with_stonecutter",
    "bell_ring",
    "raid_trigger",
    "raid_win",
    "interact_with_anvil",
    "interact_with_grindstone",
    "target_hit",
    "interact_with_smithing_table",
];

/// Custom stats by their registry id.
pub mod custom {
    pub const LEAVE_GAME: u32 = 0;
    pub const PLAY_TIME: u32 = 1;
    pub const TOTAL_WORLD_TIME: u32 = 2;
    pub const TIME_SINCE_DEATH: u32 = 3;
    pub const TIME_SINCE_REST: u32 = 4;
    pub const CROUCH_TIME: u32 = 5;
    pub const WALK_ONE_CM: u32 = 6;
    pub const CROUCH_ONE_CM: u32 = 7;
    pub const SPRINT_ONE_CM: u32 = 8;
    pub const WALK_ON_WATER_ONE_CM: u32 = 9;
    pub const FALL_ONE_CM: u32 = 10;
    pub const CLIMB_ONE_CM: u32 = 11;
    pub const FLY_ONE_CM: u32 = 12;
    pub const WALK_UNDER_WATER_ONE_CM: u32 = 13;
    pub const MINECART_ONE_CM: u32 = 14;
    pub const BOAT_ONE_CM: u32 = 15;
    pub const PIG_ONE_CM: u32 = 16;
    pub const HAPPY_GHAST_ONE_CM: u32 = 17;
    pub const HORSE_ONE_CM: u32 = 18;
    pub const AVIATE_ONE_CM: u32 = 19;
    pub const SWIM_ONE_CM: u32 = 20;
    pub const STRIDER_ONE_CM: u32 = 21;
    pub const NAUTILUS_ONE_CM: u32 = 22;
    pub const JUMP: u32 = 23;
    pub const DROP: u32 = 24;
    pub const DAMAGE_DEALT: u32 = 25;
    pub const DAMAGE_DEALT_ABSORBED: u32 = 26;
    pub const DAMAGE_DEALT_RESISTED: u32 = 27;
    pub const DAMAGE_TAKEN: u32 = 28;
    pub const DAMAGE_BLOCKED_BY_SHIELD: u32 = 29;
    pub const DAMAGE_ABSORBED: u32 = 30;
    pub const DAMAGE_RESISTED: u32 = 31;
    pub const DEATHS: u32 = 32;
    pub const MOB_KILLS: u32 = 33;
    pub const ANIMALS_BRED: u32 = 34;
    pub const PLAYER_KILLS: u32 = 35;
    pub const FISH_CAUGHT: u32 = 36;
    pub const TALKED_TO_VILLAGER: u32 = 37;
    pub const TRADED_WITH_VILLAGER: u32 = 38;
    pub const EAT_CAKE_SLICE: u32 = 39;
    pub const FILL_CAULDRON: u32 = 40;
    pub const USE_CAULDRON: u32 = 41;
    pub const CLEAN_ARMOR: u32 = 42;
    pub const CLEAN_BANNER: u32 = 43;
    pub const CLEAN_SHULKER_BOX: u32 = 44;
    pub const INTERACT_WITH_BREWINGSTAND: u32 = 45;
    pub const INTERACT_WITH_BEACON: u32 = 46;
    pub const INSPECT_DROPPER: u32 = 47;
    pub const INSPECT_HOPPER: u32 = 48;
    pub const INSPECT_DISPENSER: u32 = 49;
    pub const PLAY_NOTEBLOCK: u32 = 50;
    pub const TUNE_NOTEBLOCK: u32 = 51;
    pub const POT_FLOWER: u32 = 52;
    pub const TRIGGER_TRAPPED_CHEST: u32 = 53;
    pub const OPEN_ENDERCHEST: u32 = 54;
    pub const ENCHANT_ITEM: u32 = 55;
    pub const PLAY_RECORD: u32 = 56;
    pub const INTERACT_WITH_FURNACE: u32 = 57;
    pub const INTERACT_WITH_CRAFTING_TABLE: u32 = 58;
    pub const OPEN_CHEST: u32 = 59;
    pub const SLEEP_IN_BED: u32 = 60;
    pub const SLEEP_IN_STRAW_BED: u32 = 61;
    pub const OPEN_SHULKER_BOX: u32 = 62;
    pub const OPEN_BARREL: u32 = 63;
    pub const INTERACT_WITH_BLAST_FURNACE: u32 = 64;
    pub const INTERACT_WITH_SMOKER: u32 = 65;
    pub const INTERACT_WITH_LECTERN: u32 = 66;
    pub const INTERACT_WITH_CAMPFIRE: u32 = 67;
    pub const INTERACT_WITH_CARTOGRAPHY_TABLE: u32 = 68;
    pub const INTERACT_WITH_LOOM: u32 = 69;
    pub const INTERACT_WITH_STONECUTTER: u32 = 70;
    pub const BELL_RING: u32 = 71;
    pub const RAID_TRIGGER: u32 = 72;
    pub const RAID_WIN: u32 = 73;
    pub const INTERACT_WITH_ANVIL: u32 = 74;
    pub const INTERACT_WITH_GRINDSTONE: u32 = 75;
    pub const TARGET_HIT: u32 = 76;
    pub const INTERACT_WITH_SMITHING_TABLE: u32 = 77;
}

/// One statistic: a stat type and the id of its value in the type's registry (a block, an
/// item, an entity type or a custom stat).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Stat {
    pub ty: u8,
    pub id: u32,
}

impl Stat {
    pub const fn custom(id: u32) -> Stat {
        Stat { ty: CUSTOM, id }
    }
    /// A block statistic, by the block's registry index.
    pub const fn mined(block: u16) -> Stat {
        Stat { ty: MINED, id: block as u32 }
    }
    /// An item statistic (`CRAFTED`, `USED`, `BROKEN`, `PICKED_UP` or `DROPPED`).
    pub const fn item(ty: u8, item: u16) -> Stat {
        Stat { ty, id: item as u32 }
    }
    /// An entity type statistic (`KILLED` or `KILLED_BY`).
    pub const fn entity(ty: u8, entity_type: i32) -> Stat {
        Stat { ty, id: entity_type as u32 }
    }

    /// The value's name without its namespace, or None for an id its registry lacks.
    pub fn value_name(self) -> Option<&'static str> {
        let i = self.id as usize;
        match self.ty {
            MINED => crate::data::blocks::registry().blocks.get(i).map(|b| b.name),
            CRAFTED | USED | BROKEN | PICKED_UP | DROPPED => crate::data::items::ITEMS.get(i).map(|it| it.name),
            KILLED | KILLED_BY => crate::data::items::ENTITY_TYPES.get(i).copied(),
            CUSTOM => CUSTOM_NAMES.get(i).copied(),
            _ => None,
        }
    }

    /// A stat by type and value name, each with or without `minecraft:`.
    pub fn parse(ty: &str, value: &str) -> Option<Stat> {
        let ty = TYPES.iter().position(|t| *t == ty.strip_prefix("minecraft:").unwrap_or(ty))? as u8;
        let v = value.strip_prefix("minecraft:").unwrap_or(value);
        let id = match ty {
            MINED => {
                let r = crate::data::blocks::registry();
                r.block_index(r.block(v)?.default) as u32
            }
            CRAFTED | USED | BROKEN | PICKED_UP | DROPPED => crate::data::items::item_id(v)? as u32,
            KILLED | KILLED_BY => crate::data::items::ENTITY_TYPES.iter().position(|n| *n == v)? as u32,
            _ => CUSTOM_NAMES.iter().position(|n| *n == v)? as u32,
        };
        Some(Stat { ty, id })
    }

    /// The scoreboard criterion of a stat, e.g. `minecraft.custom:minecraft.jump`
    /// (`Stat.buildName`).
    pub fn criterion(self) -> Option<String> {
        Some(format!("minecraft.{}:minecraft.{}", TYPES[self.ty as usize], self.value_name()?))
    }

    /// A stat from a scoreboard criterion: `<type>:<value>` with `.` for `:` in both ids
    /// and `minecraft.` optional (`ObjectiveCriteria.byName`).
    pub fn from_criterion(c: &str) -> Option<Stat> {
        let (ty, value) = c.split_once(':')?;
        Stat::parse(ty.strip_prefix("minecraft.").unwrap_or(ty), value.strip_prefix("minecraft.").unwrap_or(value))
    }
}

/// Scoreboard criteria that are no statistics and of no team.
pub const SIMPLE_CRITERIA: [&str; 11] = ["dummy", "trigger", "deathCount", "playerKillCount", "totalKillCount", "health", "xp", "level", "food", "air", "armor"];

/// Every statistic there is.
pub fn every() -> impl Iterator<Item = Stat> {
    (0..TYPES.len() as u8).flat_map(|ty| (0..).map(move |id| Stat { ty, id }).take_while(|s| s.value_name().is_some()))
}

/// `ObjectiveCriteria.byName`: the name a scoreboard criterion is kept under. The error is what
/// is wrong with the ids of a statistic, if it is that.
pub fn criteria_name(c: &str) -> Result<String, Option<String>> {
    let of_team = c.strip_prefix("teamkill.").or_else(|| c.strip_prefix("killedByTeam."));
    if SIMPLE_CRITERIA.contains(&c) || of_team.is_some_and(|color| crate::command::args::TEAM_COLORS[..16].contains(&color)) {
        return Ok(c.to_string());
    }
    // Statistics: <stat type>:<stat>, both ids written with '.' for ':'.
    let Some((ty, stat)) = c.split_once(':') else { return Err(None) };
    let id = |s: &str| -> Result<String, Option<String>> {
        let (space, path) = s.split_once('.').unwrap_or(("", s));
        let full = format!("{}:{path}", if space.is_empty() { "minecraft" } else { space });
        let allowed = |s: &str, more: &str| s.chars().all(|c| c.is_ascii_digit() || c.is_ascii_lowercase() || more.contains(c));
        match () {
            _ if !allowed(space, "_.-") => Err(Some(format!("Non [a-z0-9_.-] character in namespace of identifier: {}", java_escape(&full)))),
            _ if !allowed(path, "/._-") => Err(Some(format!("Non [a-z0-9/._-] character in path of location: {}", java_escape(&full)))),
            _ => Ok(full),
        }
    };
    let ty = id(ty)?;
    if !ty.strip_prefix("minecraft:").is_some_and(|t| TYPES.contains(&t)) {
        return Err(None);
    }
    Stat::parse(&ty, &id(stat)?).and_then(Stat::criterion).ok_or(None)
}

/// Many counters as one, which stops at the largest int as they do.
pub fn together(counts: impl Iterator<Item = i32>) -> i32 {
    counts.map(i64::from).sum::<i64>().clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

/// A player's counters. Custom stats (the ones that change every tick) are a plain array.
#[derive(Clone, Debug)]
pub struct Stats {
    custom: [i32; CUSTOM_NAMES.len()],
    custom_dirty: u128,
    other: BTreeMap<Stat, i32>,
    other_dirty: BTreeSet<Stat>,
    /// Changed since the file was written.
    pub unsaved: bool,
}

impl Default for Stats {
    fn default() -> Self {
        Stats { custom: [0; CUSTOM_NAMES.len()], custom_dirty: 0, other: BTreeMap::new(), other_dirty: BTreeSet::new(), unsaved: false }
    }
}

impl Stats {
    pub fn get(&self, s: Stat) -> i32 {
        if s.ty == CUSTOM {
            self.custom.get(s.id as usize).copied().unwrap_or(0)
        } else {
            self.other.get(&s).copied().unwrap_or(0)
        }
    }

    /// `ServerStatsCounter.setValue`: the stat is sent with the next answer to the client.
    pub fn set(&mut self, s: Stat, v: i32) {
        if s.ty == CUSTOM {
            let Some(slot) = self.custom.get_mut(s.id as usize) else { return };
            *slot = v;
            self.custom_dirty |= 1 << s.id;
        } else {
            self.other.insert(s, v);
            self.other_dirty.insert(s);
        }
        self.unsaved = true;
    }

    /// `StatsCounter.increment`: counters stop at the largest int. Returns the new value.
    pub fn add(&mut self, s: Stat, n: i32) -> i32 {
        let v = (self.get(s) as i64 + n as i64).min(i32::MAX as i64) as i32;
        self.set(s, v);
        v
    }

    /// `markAllDirty`: a player who joins is sent everything on their first request.
    pub fn mark_all_dirty(&mut self) {
        for (i, v) in self.custom.iter().enumerate() {
            if *v != 0 {
                self.custom_dirty |= 1 << i;
            }
        }
        self.other_dirty.extend(self.other.keys().copied());
    }

    /// The stats that changed since the last call, with their values (`sendStats`).
    pub fn take_dirty(&mut self) -> Vec<(Stat, i32)> {
        let mut out: Vec<(Stat, i32)> = std::mem::take(&mut self.other_dirty).into_iter().map(|s| (s, self.other.get(&s).copied().unwrap_or(0))).collect();
        for i in 0..CUSTOM_NAMES.len() {
            if self.custom_dirty >> i & 1 == 1 {
                out.push((Stat::custom(i as u32), self.custom[i]));
            }
        }
        self.custom_dirty = 0;
        out
    }

    /// All of a kind together.
    pub fn sum(&self, ty: u8) -> i32 {
        together(self.other.range(Stat { ty, id: 0 }..=Stat { ty, id: u32::MAX }).map(|(_, v)| *v))
    }

    /// Every stat that was ever set, in order.
    pub fn all(&self) -> Vec<(Stat, i32)> {
        let mut out: Vec<(Stat, i32)> = self.other.iter().map(|(s, v)| (*s, *v)).collect();
        out.extend(self.custom.iter().enumerate().filter(|(i, v)| **v != 0 || self.custom_dirty >> i & 1 == 1).map(|(i, v)| (Stat::custom(i as u32), *v)));
        out
    }

    /// The save file: `{"stats": {"minecraft:custom": {"minecraft:jump": 3}}, "DataVersion": n}`.
    pub fn to_json(&self) -> String {
        let mut groups: BTreeMap<String, serde_json::Map<String, serde_json::Value>> = BTreeMap::new();
        for (s, v) in self.all() {
            let Some(name) = s.value_name() else { continue };
            groups.entry(format!("minecraft:{}", TYPES[s.ty as usize])).or_default().insert(format!("minecraft:{name}"), v.into());
        }
        let stats: serde_json::Map<String, serde_json::Value> = groups.into_iter().map(|(k, v)| (k, serde_json::Value::Object(v))).collect();
        let root = serde_json::json!({ "stats": stats, "DataVersion": crate::data::generated::DATA_VERSION });
        serde_json::to_string_pretty(&root).unwrap_or_default()
    }

    /// Read a save file; stats this version does not know are left out, like vanilla's
    /// partial parse.
    pub fn from_json(text: &str) -> Stats {
        let mut out = Stats::default();
        let Ok(root) = serde_json::from_str::<serde_json::Value>(text) else { return out };
        let Some(groups) = root.get("stats").and_then(|s| s.as_object()) else { return out };
        for (ty, values) in groups {
            let Some(values) = values.as_object() else { continue };
            for (name, v) in values {
                if let (Some(s), Some(v)) = (Stat::parse(ty, name), v.as_i64()) {
                    out.set(s, v.clamp(i32::MIN as i64, i32::MAX as i64) as i32);
                }
            }
        }
        out.custom_dirty = 0;
        out.other_dirty.clear();
        out.unsaved = false;
        out
    }

    pub fn load(world: &Path, uuid: &Uuid) -> Stats {
        match crate::files::read_text(&path(world, uuid)) {
            Ok(text) => Stats::from_json(&text),
            Err(_) => Stats::default(),
        }
    }
}

pub fn path(world: &Path, uuid: &Uuid) -> PathBuf {
    world.join("players/stats").join(format!("{}.json", uuid.hyphenated()))
}

pub fn write_file(path: &Path, stats: Stats) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = crate::files::write_made(path, move || stats.to_json().into()) {
        log::error!("Couldn't save stats to {}: {e}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_criteria() {
        assert_eq!(criteria_name("custom:jump").as_deref(), Ok("minecraft.custom:minecraft.jump"));
        assert_eq!(criteria_name("teamkill.red").as_deref(), Ok("teamkill.red"));
        assert_eq!(criteria_name("custom:nothing"), Err(None));
        assert_eq!(criteria_name("nothing:Jump"), Err(None));
        assert_eq!(criteria_name("minecraft.custom:minecraft.jump'").unwrap_err().unwrap(), "Non [a-z0-9/._-] character in path of location: minecraft:jump'");
        assert_eq!(criteria_name("minecraft.mined:minecraft.sto\"ne").unwrap_err().unwrap(), r#"Non [a-z0-9/._-] character in path of location: minecraft:sto\"ne"#);
        assert_eq!(CUSTOM_NAMES[custom::JUMP as usize], "jump");
        assert_eq!(CUSTOM_NAMES[custom::CROUCH_TIME as usize], "sneak_time");
        assert_eq!(CUSTOM_NAMES[custom::INTERACT_WITH_SMITHING_TABLE as usize], "interact_with_smithing_table");
        assert_eq!(CUSTOM_NAMES[custom::OPEN_SHULKER_BOX as usize], "open_shulker_box");
        let jump = Stat::custom(custom::JUMP);
        assert_eq!(jump.criterion().unwrap(), "minecraft.custom:minecraft.jump");
        assert_eq!(Stat::from_criterion("minecraft.custom:minecraft.jump"), Some(jump));
        assert_eq!(Stat::from_criterion("custom:jump"), Some(jump));
        let stone = Stat::parse("minecraft:mined", "minecraft:stone").unwrap();
        assert_eq!((stone.ty, stone.value_name()), (MINED, Some("stone")));
        assert_eq!(stone.criterion().unwrap(), "minecraft.mined:minecraft.stone");
        let pig = Stat::from_criterion("killed:pig").unwrap();
        assert_eq!((pig.ty, pig.id as i32), (KILLED, crate::data::items::entity_type("pig")));
        assert_eq!(Stat::from_criterion("minecraft.used:minecraft.trial_key").unwrap().value_name(), Some("trial_key"));
        assert_eq!(Stat::from_criterion("dummy"), None);
        assert_eq!(Stat::from_criterion("custom:no_such_stat"), None);
    }

    #[test]
    fn counters_saturate_and_report_what_changed() {
        let mut s = Stats::default();
        let jump = Stat::custom(custom::JUMP);
        let stone = Stat::parse("mined", "stone").unwrap();
        assert_eq!(s.add(jump, 2), 2);
        assert_eq!(s.add(stone, 1), 1);
        assert_eq!(s.add(jump, i32::MAX), i32::MAX, "counters stop at the largest int");
        assert_eq!(s.take_dirty(), vec![(stone, 1), (jump, i32::MAX)]);
        assert!(s.take_dirty().is_empty(), "only what changed since the last request");
        s.set(jump, 0);
        assert_eq!(s.take_dirty(), vec![(jump, 0)], "a reset stat is sent as zero");
        s.mark_all_dirty();
        assert_eq!(s.take_dirty(), vec![(stone, 1)], "everything set, after joining");
    }

    #[test]
    fn the_save_file_reads_back() {
        let mut s = Stats::default();
        s.add(Stat::custom(custom::PLAY_TIME), 40);
        s.add(Stat::parse("used", "trial_key").unwrap(), 1);
        s.add(Stat::parse("killed_by", "zombie").unwrap(), 3);
        let text = s.to_json();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["stats"]["minecraft:custom"]["minecraft:play_time"], 40);
        assert_eq!(v["stats"]["minecraft:used"]["minecraft:trial_key"], 1);
        assert_eq!(v["stats"]["minecraft:killed_by"]["minecraft:zombie"], 3);
        assert_eq!(v["DataVersion"], crate::data::generated::DATA_VERSION);
        let mut back = Stats::from_json(&text);
        assert_eq!(back.all(), s.all());
        assert!(back.take_dirty().is_empty() && !back.unsaved, "a loaded file is clean");
        let odd = Stats::from_json(r#"{"stats":{"minecraft:custom":{"minecraft:jump":5,"minecraft:gone":1},"minecraft:nope":{"a":1}}}"#);
        assert_eq!(odd.all(), vec![(Stat::custom(custom::JUMP), 5)], "unknown stats are skipped");
    }
}
