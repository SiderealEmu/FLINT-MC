//! Game rules: every vanilla 26.4.1 rule with its type and default, stored like vanilla in
//! `<world>/data/minecraft/game_rules.dat`. `/gamerule` (src/game/sim/commands/rules.rs)
//! changes them; the rest of the game reads them by name through `Sim::rules`.

use super::features::{Features, Flag};
use super::mob::types::Category;
use crate::nbt::{Compound, Tag};
use crate::world::dim::Dim;
use rustc_hash::FxHashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Every vanilla 26.4.1 game rule and its default (bool rules hold 0 or 1), in registry order.
pub const RULES: &[(&str, bool, i32)] = &[
    ("advance_time", true, 1),
    ("advance_weather", true, 1),
    ("allow_entering_nether_using_portals", true, 1),
    ("block_drops", true, 1),
    ("block_explosion_drop_decay", true, 1),
    ("command_blocks_work", true, 1),
    ("command_block_output", true, 1),
    ("drowning_damage", true, 1),
    ("elytra_movement_check", true, 1),
    ("ender_pearls_vanish_on_death", true, 1),
    ("entity_drops", true, 1),
    ("fall_damage", true, 1),
    ("fire_damage", true, 1),
    ("fire_spread_radius_around_player", false, 128),
    ("forgive_dead_players", true, 1),
    ("freeze_damage", true, 1),
    ("global_sound_events", true, 1),
    ("immediate_respawn", true, 0),
    ("keep_inventory", true, 0),
    ("lava_source_conversion", true, 0),
    ("limited_crafting", true, 0),
    ("locator_bar", true, 1),
    ("log_admin_commands", true, 1),
    ("max_block_modifications", false, 32768),
    ("max_command_forks", false, 65536),
    ("max_command_sequence_length", false, 65536),
    ("max_entity_cramming", false, 24),
    ("max_minecart_speed", false, 8),
    ("max_snow_accumulation_height", false, 1),
    ("mob_drops", true, 1),
    ("mob_explosion_drop_decay", true, 1),
    ("mob_griefing", true, 1),
    ("natural_health_regeneration", true, 1),
    ("player_movement_check", true, 1),
    ("players_nether_portal_creative_delay", false, 0),
    ("players_nether_portal_default_delay", false, 80),
    ("players_sleeping_percentage", false, 100),
    ("projectiles_can_break_blocks", true, 1),
    ("pvp", true, 1),
    ("raids", true, 1),
    ("random_tick_speed", false, 3),
    ("reduced_debug_info", true, 0),
    ("respawn_radius", false, 10),
    ("send_command_feedback", true, 1),
    ("show_advancement_messages", true, 1),
    ("show_death_messages", true, 1),
    ("spawner_blocks_work", true, 1),
    ("spawn_mobs", true, 1),
    ("spawn_monsters", true, 1),
    ("spawn_patrols", true, 1),
    ("spawn_phantoms", true, 1),
    ("spawn_wandering_traders", true, 1),
    ("spawn_wardens", true, 1),
    ("spectators_generate_chunks", true, 1),
    ("spread_vines", true, 1),
    ("tnt_explodes", true, 1),
    ("tnt_explosion_drop_decay", true, 0),
    ("universal_anger", true, 0),
    ("water_source_conversion", true, 1),
];

/// What the rules are at one moment (for a player who joins).
#[derive(Clone)]
pub struct Values(Vec<i32>);

impl Values {
    pub fn get(&self, name: &str) -> i32 {
        find(name).map_or(0, |i| self.0[i])
    }
    pub fn bool(&self, name: &str) -> bool {
        self.get(name) != 0
    }
}

/// The world's game rules. Bool rules hold 0 or 1.
pub struct Rules {
    values: Vec<i32>,
    path: PathBuf,
    /// Keys from the file Flint does not know, written back unchanged.
    extra: Compound,
    dirty: bool,
    /// The world's experiments: rules of experiments it lacks are not saved.
    pub features: Features,
    /// Whether monsters come by themselves while mobs do (vanilla `ServerChunkCache.spawnEnemies`):
    /// what [`Rules::may_monsters_come`] found when it was last asked.
    monsters_come: bool,
    /// How many mobs turn up by themselves where a plugin has it otherwise than the game (nothing that
    /// is kept: the plugin says so again when it starts).
    spawning: Vec<(Dim, Category, Spawning)>,
}

/// How many mobs of a category turn up by themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spawning {
    /// For each player (vanilla `MobCategory.max`).
    pub most: i32,
    /// Looked for in every so many ticks; never when that is 0.
    pub every: u64,
}

impl Spawning {
    /// As vanilla has it.
    pub fn plain(c: Category) -> Spawning {
        Spawning { most: c.max(), every: if c.persistent() { 400 } else { 1 } }
    }
    /// Whether a tick is one in which they are looked for.
    pub fn now(self, tick: u64) -> bool {
        self.every != 0 && tick % self.every == 0
    }
}

/// Whether a world with these experiments has the rule (vanilla `GameRule.isEnabled`):
/// `max_minecart_speed` belongs to the `minecart_improvements` experiment.
pub fn enabled(name: &str, f: Features) -> bool {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    name != "max_minecart_speed" || f.has(Flag::MinecartImprovements)
}

/// A rule's position in [`RULES`], by name with or without the `minecraft:` prefix.
pub fn find(name: &str) -> Option<usize> {
    static PLACES: OnceLock<FxHashMap<&str, usize>> = OnceLock::new();
    let places = PLACES.get_or_init(|| RULES.iter().enumerate().map(|(i, r)| (r.0, i)).collect());
    places.get(name.strip_prefix("minecraft:").unwrap_or(name)).copied()
}

impl Rules {
    /// As they are where nobody has changed any, and kept nowhere.
    pub fn plain() -> Rules {
        Rules { values: RULES.iter().map(|r| r.2).collect(), path: PathBuf::new(), extra: Compound::new(), dirty: false, features: Features::VANILLA, monsters_come: true, spawning: Vec::new() }
    }

    /// Take the values of others.
    pub fn follow(&mut self, others: &Rules) {
        self.values.clone_from(&others.values);
        self.features = others.features;
        self.monsters_come = others.monsters_come;
        self.spawning.clone_from(&others.spawning);
    }

    /// How many mobs of a category turn up by themselves in a dimension.
    pub fn spawning(&self, d: Dim, c: Category) -> Spawning {
        self.spawning.iter().find(|s| (s.0, s.1) == (d, c)).map_or_else(|| Spawning::plain(c), |s| s.2)
    }
    /// The same from now on, or as vanilla has it.
    pub fn set_spawning(&mut self, d: Dim, c: Category, to: Option<Spawning>) {
        self.spawning.retain(|s| (s.0, s.1) != (d, c));
        self.spawning.extend(to.map(|to| (d, c, to)));
    }
    pub fn plain_spawning(&mut self) {
        self.spawning.clear();
    }

    /// `MinecraftServer.updateMobSpawningFlags`: done as the server starts, when the difficulty is set
    /// and when the rule `spawn_monsters` is, but not for `spawn_mobs`. So who forbids all mobs, sets
    /// the difficulty and allows them again gets animals, but no monsters until one of these is done.
    pub fn may_monsters_come(&mut self) {
        self.monsters_come = self.bool("spawn_mobs") && self.bool("spawn_monsters");
    }
    pub fn monsters_come(&self) -> bool {
        self.monsters_come
    }

    pub fn load(dir: &Path) -> Rules {
        let mut r = Rules { path: dir.join("data/minecraft/game_rules.dat"), ..Rules::plain() };
        if let Ok(root) = crate::world::read_gzip_nbt(&r.path) {
            if let Some(data) = root.compound("data") {
                for (k, v) in data.0.iter() {
                    let n = match v {
                        Tag::Byte(b) => *b as i32,
                        Tag::Int(i) => *i,
                        Tag::String(s) => match s.as_str() {
                            "true" => 1,
                            "false" => 0,
                            s => s.parse().unwrap_or(0),
                        },
                        _ => continue,
                    };
                    match find(k) {
                        Some(i) => r.values[i] = n,
                        None => {
                            r.extra.insert(k, v.clone());
                        }
                    }
                }
            }
        } else {
            r.dirty = true;
        }
        r.may_monsters_come();
        r
    }

    pub fn get(&self, name: &str) -> i32 {
        find(name).map(|i| self.values[i]).unwrap_or(0)
    }
    pub fn values(&self) -> Values {
        Values(self.values.clone())
    }
    pub fn bool(&self, name: &str) -> bool {
        self.get(name) != 0
    }
    pub fn int(&self, name: &str) -> i32 {
        self.get(name)
    }
    pub fn set(&mut self, name: &str, v: i32) {
        if let Some(i) = find(name) {
            self.values[i] = v;
            self.dirty = true;
            if RULES[i].0 == "spawn_monsters" {
                self.may_monsters_come();
            }
        }
    }

    /// Write `game_rules.dat` if anything changed.
    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let mut data = self.extra.clone();
        for (i, (name, is_bool, _)) in RULES.iter().enumerate().filter(|(_, r)| enabled(r.0, self.features)) {
            let v = self.values[i];
            data.insert(format!("minecraft:{name}"), if *is_bool { Tag::Byte((v != 0) as i8) } else { Tag::Int(v) });
        }
        let mut root = Compound::new();
        root.insert("data", Tag::Compound(data));
        root.insert("DataVersion", Tag::Int(crate::data::generated::DATA_VERSION));
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match crate::world::write_gzip_nbt(&self.path, &root) {
            Ok(()) => self.dirty = false,
            Err(e) => log::warn!("could not save {}: {e}", self.path.display()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monsters_wait_for_a_new_look_at_the_rules() {
        let mut r = Rules::plain();
        r.set("spawn_mobs", 0);
        assert!(r.monsters_come(), "nobody looked");
        r.may_monsters_come();
        r.set("spawn_mobs", 1);
        assert!(!r.monsters_come());
        r.set("spawn_monsters", 1);
        assert!(r.monsters_come());
        r.set("spawn_monsters", 0);
        assert!(!r.monsters_come());
    }

    #[test]
    fn saves_and_loads_like_vanilla() {
        let dir = std::env::temp_dir().join(format!("flint-rules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut r = Rules::load(&dir);
        assert!(r.bool("advance_time") && !r.bool("keep_inventory"));
        assert_eq!(r.int("minecraft:random_tick_speed"), 3);
        r.set("keep_inventory", 1);
        r.set("random_tick_speed", 7);
        r.save();
        let root = crate::world::read_gzip_nbt(&dir.join("data/minecraft/game_rules.dat")).unwrap();
        let data = root.compound("data").unwrap();
        assert!(matches!(data.get("minecraft:keep_inventory"), Some(Tag::Byte(1))));
        assert!(matches!(data.get("minecraft:random_tick_speed"), Some(Tag::Int(7))));
        let r = Rules::load(&dir);
        assert!(r.bool("keep_inventory"));
        assert_eq!(r.int("random_tick_speed"), 7);
        assert_eq!(RULES.len(), 59);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
