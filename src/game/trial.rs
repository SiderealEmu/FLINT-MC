//! What trial spawners and vaults save: vanilla `TrialSpawnerConfig`, `TrialSpawner.FullConfig`
//! and `TrialSpawnerStateData.Packed` for trial spawners, `VaultConfig`, `VaultServerData`
//! and `VaultSharedData` for vaults, and what Bedrock clients are told about both. The
//! ticking is in `sim/trial.rs` and `sim/vault.rs`.

use crate::game::item::ItemStack;
use crate::game::mob::save::{uuid_of, uuid_tag};
use crate::game::spawner::{self, Potentials, SpawnData};
use crate::command::reader::valid_id;
use crate::nbt::{Compound, Tag};
use uuid::Uuid;

/// `TrialSpawnerState`, in the order of the `trial_spawner_state` block property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Inactive,
    WaitingForPlayers,
    Active,
    WaitingForRewardEjection,
    EjectingReward,
    Cooldown,
}

impl State {
    pub const ALL: [State; 6] =
        [State::Inactive, State::WaitingForPlayers, State::Active, State::WaitingForRewardEjection, State::EjectingReward, State::Cooldown];

    pub fn name(self) -> &'static str {
        match self {
            State::Inactive => "inactive",
            State::WaitingForPlayers => "waiting_for_players",
            State::Active => "active",
            State::WaitingForRewardEjection => "waiting_for_reward_ejection",
            State::EjectingReward => "ejecting_reward",
            State::Cooldown => "cooldown",
        }
    }

    pub fn by_name(name: &str) -> State {
        State::ALL.into_iter().find(|s| s.name() == name).unwrap_or(State::Inactive)
    }
}

fn namespaced(id: &str) -> String {
    if id.contains(':') {
        id.to_string()
    } else {
        format!("minecraft:{id}")
    }
}

/// A resource key without its `minecraft:` ("spawners/trial_chamber/key"), as data-pack
/// files are looked up.
pub fn path(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// `TrialSpawnerConfig`: how one kind of trial goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub spawn_range: i32,
    pub total_mobs: f32,
    pub simultaneous_mobs: f32,
    pub total_mobs_added_per_player: f32,
    pub simultaneous_mobs_added_per_player: f32,
    pub ticks_between_spawn: i32,
    pub potentials: Potentials,
    /// Loot tables the reward comes from, with their weights.
    pub loot_tables: Vec<(String, i32)>,
    pub ominous_items: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            spawn_range: 4,
            total_mobs: 6.0,
            simultaneous_mobs: 2.0,
            total_mobs_added_per_player: 2.0,
            simultaneous_mobs_added_per_player: 1.0,
            ticks_between_spawn: 40,
            potentials: Vec::new(),
            loot_tables: vec![("minecraft:spawners/trial_chamber/consumables".into(), 1), ("minecraft:spawners/trial_chamber/key".into(), 1)],
            ominous_items: "minecraft:spawners/trial_chamber/items_to_drop_when_ominous".into(),
        }
    }
}

impl Config {
    /// `TrialSpawnerConfig.DIRECT_CODEC`: a field that does not read is as usual.
    pub fn load(c: &Compound) -> Config {
        let d = Config::default();
        let int = |k: &str, d: i32, min: i64, max: i64| c.whole(k).filter(|v| (min..=max).contains(v)).map_or(d, |v| v as i32);
        let float = |k: &str, d: f32| c.float(k).map(|v| v as f32).filter(|v| (0.0..=f32::MAX).contains(v)).unwrap_or(d);
        let eject = |t: &Tag| {
            let e = t.as_compound()?;
            Some((valid_id(e.str("data")?)?, e.whole("weight").filter(|w| *w >= 0)? as i32))
        };
        Config {
            spawn_range: int("spawn_range", d.spawn_range, 1, 128),
            total_mobs: float("total_mobs", d.total_mobs),
            simultaneous_mobs: float("simultaneous_mobs", d.simultaneous_mobs),
            total_mobs_added_per_player: float("total_mobs_added_per_player", d.total_mobs_added_per_player),
            simultaneous_mobs_added_per_player: float("simultaneous_mobs_added_per_player", d.simultaneous_mobs_added_per_player),
            ticks_between_spawn: int("ticks_between_spawn", d.ticks_between_spawn, 0, i32::MAX as i64),
            potentials: c.get("spawn_potentials").and_then(crate::game::codec::elements).map(|l| spawner::load_potentials(&l)).unwrap_or_default(),
            loot_tables: c.list("loot_tables_to_eject").map_or(d.loot_tables, |l| l.iter().filter_map(eject).collect()),
            ominous_items: c.str("items_to_drop_when_ominous").and_then(valid_id).unwrap_or(d.ominous_items),
        }
    }

    /// The codec's output: fields that hold their default are left out.
    pub fn save(&self) -> Compound {
        let d = Config::default();
        let mut c = Compound::new();
        if self.spawn_range != d.spawn_range {
            c.insert("spawn_range", Tag::Int(self.spawn_range));
        }
        for (k, v, dv) in [
            ("total_mobs", self.total_mobs, d.total_mobs),
            ("simultaneous_mobs", self.simultaneous_mobs, d.simultaneous_mobs),
            ("total_mobs_added_per_player", self.total_mobs_added_per_player, d.total_mobs_added_per_player),
            ("simultaneous_mobs_added_per_player", self.simultaneous_mobs_added_per_player, d.simultaneous_mobs_added_per_player),
        ] {
            if v != dv {
                c.insert(k, Tag::Float(v));
            }
        }
        if self.ticks_between_spawn != d.ticks_between_spawn {
            c.insert("ticks_between_spawn", Tag::Int(self.ticks_between_spawn));
        }
        if !self.potentials.is_empty() {
            c.insert("spawn_potentials", spawner::save_potentials(&self.potentials));
        }
        if self.loot_tables != d.loot_tables {
            let l: Vec<Tag> = self
                .loot_tables
                .iter()
                .map(|(t, w)| {
                    let mut e = Compound::new();
                    e.insert("data", Tag::String(t.clone()));
                    e.insert("weight", Tag::Int(*w));
                    Tag::Compound(e)
                })
                .collect();
            c.insert("loot_tables_to_eject", Tag::List(if l.is_empty() { 0 } else { 10 }, l));
        }
        if self.ominous_items != d.ominous_items {
            c.insert("items_to_drop_when_ominous", Tag::String(self.ominous_items.clone()));
        }
        c
    }

    /// `calculateTargetTotalMobs`.
    pub fn target_total_mobs(&self, additional_players: i32) -> i32 {
        (self.total_mobs + self.total_mobs_added_per_player * additional_players as f32).floor() as i32
    }

    /// `calculateTargetSimultaneousMobs`.
    pub fn target_simultaneous_mobs(&self, additional_players: i32) -> i32 {
        (self.simultaneous_mobs + self.simultaneous_mobs_added_per_player * additional_players as f32).floor() as i32
    }

    /// `ticksBetweenItemSpawners`.
    pub const TICKS_BETWEEN_ITEM_SPAWNERS: i64 = 160;

    /// `withSpawning`: the same trial making only this.
    fn with_spawning(&self, data: SpawnData) -> Config {
        Config { potentials: vec![(data, 1)], ..self.clone() }
    }
}

/// `Holder<TrialSpawnerConfig>`: a config of the data pack by its key, or one written out
/// in the block entity.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Held {
    pub key: Option<String>,
    pub config: Config,
}

impl Held {
    /// `RegistryFileCodec`: a string names a `trial_spawner/` file of the data pack.
    fn load(t: Option<&Tag>) -> Option<Held> {
        match t {
            None => Some(Held::default()),
            Some(Tag::String(key)) => {
                let key = namespaced(key);
                let json = crate::data::items::datapack_json(&format!("trial_spawner/{}", path(&key)))?;
                let mut file = crate::world::worldgen::structure::template::json_to_nbt(&json);
                crate::data::small_numbers(&mut file, "entity");
                let Tag::Compound(c) = file else { return None };
                Some(Held { config: Config::load(&c), key: Some(key) })
            }
            Some(Tag::Compound(c)) => Some(Held { key: None, config: Config::load(c) }),
            Some(_) => None,
        }
    }

    fn save(&self) -> Tag {
        match &self.key {
            Some(k) => Tag::String(k.clone()),
            None => Tag::Compound(self.config.save()),
        }
    }
}

/// `TrialSpawner.FullConfig`.
#[derive(Clone, Debug, PartialEq)]
pub struct FullConfig {
    pub normal: Held,
    pub ominous: Held,
    pub target_cooldown_length: i32,
    pub required_player_range: i32,
}

impl Default for FullConfig {
    fn default() -> Self {
        FullConfig { normal: Held::default(), ominous: Held::default(), target_cooldown_length: 36000, required_player_range: 14 }
    }
}

impl FullConfig {
    /// `FullConfig.MAP_CODEC`: a field that does not read is as usual.
    fn load(c: &Compound) -> FullConfig {
        let int = |k: &str, d: i32, min: i64, max: i64| c.whole(k).filter(|v| (min..=max).contains(v)).map_or(d, |v| v as i32);
        FullConfig {
            normal: Held::load(c.get("normal_config")).unwrap_or_default(),
            ominous: Held::load(c.get("ominous_config")).unwrap_or_default(),
            target_cooldown_length: int("target_cooldown_length", 36000, 0, i32::MAX as i64),
            required_player_range: int("required_player_range", 14, 1, 128),
        }
    }

    fn save(&self, c: &mut Compound) {
        let d = Held::default();
        if self.normal != d {
            c.insert("normal_config", self.normal.save());
        }
        if self.ominous != d {
            c.insert("ominous_config", self.ominous.save());
        }
        if self.target_cooldown_length != 36000 {
            c.insert("target_cooldown_length", Tag::Int(self.target_cooldown_length));
        }
        if self.required_player_range != 14 {
            c.insert("required_player_range", Tag::Int(self.required_player_range));
        }
    }
}

/// (`lenientOptionalFieldOf`: with one that is no UUID there are none.)
fn uuid_set(c: &Compound, k: &str) -> Vec<Uuid> {
    let mut out: Vec<Uuid> = Vec::new();
    let list = c.list(k).unwrap_or(&[]);
    if list.iter().any(|t| crate::game::codec::ints(t, 4).err.is_some()) {
        return out;
    }
    for u in list.iter().filter_map(uuid_of) {
        if !out.contains(&u) {
            out.push(u);
        }
    }
    out
}

fn save_uuid_set(c: &mut Compound, k: &str, set: &[Uuid]) {
    if !set.is_empty() {
        c.insert(k, Tag::List(11, set.iter().map(|u| uuid_tag(*u)).collect()));
    }
}

/// A trial spawner's saved state (`TrialSpawner` with its `TrialSpawnerStateData`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TrialSpawner {
    /// `registered_players`: the players the trial is for, in the order they were found.
    pub players: Vec<Uuid>,
    /// `current_mobs`: the trial's mobs that are still about.
    pub mobs: Vec<Uuid>,
    pub cooldown_ends_at: i64,
    pub next_mob_spawns_at: i64,
    pub total_mobs_spawned: i32,
    pub next: Option<SpawnData>,
    pub ejecting: Option<String>,
    pub config: FullConfig,
    /// The block entity's other saved fields, kept as they are.
    pub rest: Compound,
}

const TRIAL_KEYS: [&str; 15] = [
    "id",
    "x",
    "y",
    "z",
    "registered_players",
    "current_mobs",
    "cooldown_ends_at",
    "next_mob_spawns_at",
    "total_mobs_spawned",
    "spawn_data",
    "ejecting_loot_table",
    "normal_config",
    "ominous_config",
    "target_cooldown_length",
    "required_player_range",
];

impl TrialSpawner {
    /// `TrialSpawner.load`, from a block entity (or none: a freshly placed one).
    pub fn load(be: Option<&Compound>) -> TrialSpawner {
        let Some(c) = be else { return TrialSpawner::default() };
        let mut rest = c.clone();
        for k in TRIAL_KEYS {
            rest.remove(k);
        }
        TrialSpawner {
            players: uuid_set(c, "registered_players"),
            mobs: uuid_set(c, "current_mobs"),
            cooldown_ends_at: codec_long(c, "cooldown_ends_at"),
            next_mob_spawns_at: codec_long(c, "next_mob_spawns_at"),
            total_mobs_spawned: c.whole("total_mobs_spawned").filter(|v| *v >= 0).unwrap_or(0) as i32,
            next: c.compound("spawn_data").and_then(SpawnData::load),
            ejecting: c.str("ejecting_loot_table").and_then(valid_id),
            config: FullConfig::load(c),
            rest,
        }
    }

    /// `TrialSpawner.store` (without the block entity's id and position).
    pub fn save(&self) -> Compound {
        let mut c = self.rest.clone();
        save_uuid_set(&mut c, "registered_players", &self.players);
        save_uuid_set(&mut c, "current_mobs", &self.mobs);
        if self.cooldown_ends_at != 0 {
            c.insert("cooldown_ends_at", Tag::Long(self.cooldown_ends_at));
        }
        if self.next_mob_spawns_at != 0 {
            c.insert("next_mob_spawns_at", Tag::Long(self.next_mob_spawns_at));
        }
        if self.total_mobs_spawned != 0 {
            c.insert("total_mobs_spawned", Tag::Int(self.total_mobs_spawned));
        }
        if let Some(n) = &self.next {
            c.insert("spawn_data", Tag::Compound(n.save()));
        }
        if let Some(t) = &self.ejecting {
            c.insert("ejecting_loot_table", Tag::String(t.clone()));
        }
        self.config.save(&mut c);
        c
    }

    /// `activeConfig`.
    pub fn active(&self, ominous: bool) -> &Config {
        if ominous {
            &self.config.ominous.config
        } else {
            &self.config.normal.config
        }
    }

    /// `TrialSpawnerStateData.reset`.
    pub fn reset(&mut self) {
        self.mobs.clear();
        self.next = None;
        self.reset_statistics();
    }

    /// `resetStatistics`.
    pub fn reset_statistics(&mut self) {
        self.players.clear();
        self.total_mobs_spawned = 0;
        self.next_mob_spawns_at = 0;
        self.cooldown_ends_at = 0;
    }

    /// `getOrCreateNextSpawnData`: what comes next, chosen from the active config's list the
    /// first time (`roll` below the list's total weight). True if it had to choose.
    pub fn ensure_next(&mut self, ominous: bool, roll: i32) -> bool {
        if self.next.is_some() {
            return false;
        }
        self.next = Some(spawner::pick(&self.active(ominous).potentials, roll).cloned().unwrap_or_default());
        true
    }

    /// `hasMobToSpawn`, once the next spawn is chosen.
    pub fn has_mob_to_spawn(&self, ominous: bool) -> bool {
        self.next.as_ref().is_some_and(|n| n.entity.str("id").is_some()) || !self.active(ominous).potentials.is_empty()
    }

    /// `countAdditionalPlayers`.
    pub fn additional_players(&self) -> i32 {
        (self.players.len() as i32 - 1).max(0)
    }

    /// `overrideEntityToSpawn` (a spawn egg used on it): both configs make only this mob
    /// from now on, and the trial starts over.
    pub fn override_entity(&mut self, entity: &str, data: Option<&Compound>) {
        let mut spawn = SpawnData::of(entity);
        if let Some(d) = data {
            spawner::merge(&mut spawn.entity, d);
            spawn.entity.insert("id", Tag::String(namespaced(entity)));
        }
        self.reset();
        self.config.normal = Held { key: None, config: self.config.normal.config.with_spawning(spawn.clone()) };
        self.config.ominous = Held { key: None, config: self.config.ominous.config.with_spawning(spawn) };
    }
}

/// What a Java client is told about a trial spawner (`TrialSpawnerStateData.getUpdateTag`):
/// the mob to draw inside and, while it is active, when the next one comes.
pub fn trial_update_tag(be: &Compound) -> Compound {
    let mut out = Compound::new();
    for k in ["next_mob_spawns_at", "spawn_data"] {
        if let Some(v) = be.get(k) {
            out.insert(k, v.clone());
        }
    }
    out
}

/// The Bedrock `TrialSpawner` block actor (as Geyser sends it): the mob shown inside.
pub fn bedrock_trial_spawner(x: i32, y: i32, z: i32, be: Option<&Compound>) -> Compound {
    let mut c = Compound::new();
    c.insert("id", Tag::String("TrialSpawner".into()));
    c.insert("x", Tag::Int(x));
    c.insert("y", Tag::Int(y));
    c.insert("z", Tag::Int(z));
    c.insert("isMovable", Tag::Byte(1));
    let next = be.and_then(|b| b.compound("spawn_data")).and_then(SpawnData::load);
    if let Some(t) = next.as_ref().and_then(|d| d.entity_name()).and_then(crate::game::mob::own::type_named).map(crate::game::mob::types::get) {
        if !t.bedrock.is_empty() {
            let mut d = Compound::new();
            d.insert("TypeId", Tag::String(t.bedrock.into()));
            d.insert("Weight", Tag::Int(1));
            c.insert("spawn_data", Tag::Compound(d));
        }
    }
    c
}

// ---------------------------------------------------------------------------------------
// Vaults
// ---------------------------------------------------------------------------------------

/// `VaultState`, in the order of the `vault_state` block property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultState {
    Inactive,
    Active,
    Unlocking,
    Ejecting,
}

impl VaultState {
    pub const ALL: [VaultState; 4] = [VaultState::Inactive, VaultState::Active, VaultState::Unlocking, VaultState::Ejecting];

    pub fn name(self) -> &'static str {
        match self {
            VaultState::Inactive => "inactive",
            VaultState::Active => "active",
            VaultState::Unlocking => "unlocking",
            VaultState::Ejecting => "ejecting",
        }
    }

    pub fn by_name(name: &str) -> VaultState {
        VaultState::ALL.into_iter().find(|s| s.name() == name).unwrap_or(VaultState::Inactive)
    }
}

const DEFAULT_VAULT_LOOT: &str = "minecraft:chests/trial_chambers/reward";

/// A vault's saved state: `VaultConfig`, `VaultServerData` and `VaultSharedData`.
#[derive(Clone, Debug, PartialEq)]
pub struct Vault {
    // config
    pub loot_table: String,
    pub activation_range: f64,
    pub deactivation_range: f64,
    pub key_item: ItemStack,
    pub display_loot_table: Option<String>,
    // server_data
    /// `rewarded_players`, oldest first (at most 128).
    pub rewarded: Vec<Uuid>,
    pub resumes_at: i64,
    pub items_to_eject: Vec<ItemStack>,
    pub total_ejections_needed: i32,
    // shared_data
    pub display_item: ItemStack,
    pub connected: Vec<Uuid>,
    pub particles_range: f64,
    /// The block entity's other saved fields, kept as they are.
    pub rest: Compound,
}

impl Default for Vault {
    fn default() -> Self {
        Vault {
            loot_table: DEFAULT_VAULT_LOOT.into(),
            activation_range: 4.0,
            deactivation_range: 4.5,
            key_item: crate::data::items::item_id("trial_key").map_or(ItemStack::EMPTY, |id| ItemStack::new(id, 1)),
            display_loot_table: None,
            rewarded: Vec::new(),
            resumes_at: 0,
            items_to_eject: Vec::new(),
            total_ejections_needed: 0,
            display_item: ItemStack::EMPTY,
            connected: Vec::new(),
            particles_range: 4.5,
            rest: Compound::new(),
        }
    }
}

const VAULT_KEYS: [&str; 7] = ["id", "x", "y", "z", "config", "server_data", "shared_data"];

/// `MAX_REWARD_PLAYERS`.
const MAX_REWARDED: usize = 128;

/// `Codec.LONG`: fractions are cut off.
fn codec_long(c: &Compound, k: &str) -> i64 {
    match c.get(k) {
        Some(Tag::Float(v)) => *v as i64,
        Some(Tag::Double(v)) => *v as i64,
        t => t.and_then(Tag::as_i64).unwrap_or(0),
    }
}

/// `ItemStack.lenientOptionalFieldOf`: an item with nothing wrong about it.
fn whole_item(c: &Compound) -> Option<ItemStack> {
    let count = c.get("count").is_none_or(|n| n.cut().is_some_and(|n| (1..=99).contains(&n)));
    let parts = c.get("components").is_none_or(|p| crate::game::component_format::patch(p).err.is_none());
    Some(ItemStack::from_nbt(c)).filter(|s| count && parts && !s.is_empty())
}

impl Vault {
    /// `VaultBlockEntity.loadAdditional`, from a block entity (or none: a freshly placed one).
    pub fn load(be: Option<&Compound>) -> Vault {
        let mut v = Vault::default();
        let Some(c) = be else { return v };
        v.rest = c.clone();
        for k in VAULT_KEYS {
            v.rest.remove(k);
        }
        if let Some(s) = c.compound("server_data") {
            v.rewarded = uuid_set(s, "rewarded_players");
            v.resumes_at = codec_long(s, "state_updating_resumes_at");
            v.items_to_eject = s.list("items_to_eject").unwrap_or(&[]).iter().map(|t| whole_item(t.as_compound()?)).collect::<Option<_>>().unwrap_or_default();
            // `VaultServerData.set` leaves `total_ejections_needed` behind: a vault loaded
            // in the middle of ejecting counts from nothing (only the sound's pitch shows).
        }
        if let Some(cfg) = c.compound("config") {
            // A config that is there replaces the default one field by field; one whose
            // activation range is beyond its deactivation range does not read at all.
            let activation = cfg.float("activation_range").unwrap_or(4.0);
            let deactivation = cfg.float("deactivation_range").unwrap_or(4.5);
            if activation <= deactivation {
                v.loot_table = cfg.str("loot_table").and_then(valid_id).unwrap_or_else(|| DEFAULT_VAULT_LOOT.into());
                v.activation_range = activation;
                v.deactivation_range = deactivation;
                v.key_item = cfg.compound("key_item").and_then(whole_item).unwrap_or_default();
                v.display_loot_table = cfg.str("override_loot_table_to_display").and_then(valid_id);
            }
        }
        if let Some(s) = c.compound("shared_data") {
            v.display_item = s.compound("display_item").and_then(whole_item).unwrap_or_default();
            v.connected = uuid_set(s, "connected_players");
            v.particles_range = s.float("connected_particles_range").unwrap_or(4.5);
        }
        v
    }

    fn shared(&self) -> Compound {
        let mut s = Compound::new();
        if !self.display_item.is_empty() {
            s.insert("display_item", Tag::Compound(self.display_item.to_nbt()));
        }
        save_uuid_set(&mut s, "connected_players", &self.connected);
        if self.particles_range != 4.5 {
            s.insert("connected_particles_range", Tag::Double(self.particles_range));
        }
        s
    }

    /// `VaultBlockEntity.saveAdditional` (without the block entity's id and position).
    pub fn save(&self) -> Compound {
        let mut c = self.rest.clone();
        let mut cfg = Compound::new();
        if self.loot_table != DEFAULT_VAULT_LOOT {
            cfg.insert("loot_table", Tag::String(self.loot_table.clone()));
        }
        if self.activation_range != 4.0 {
            cfg.insert("activation_range", Tag::Double(self.activation_range));
        }
        if self.deactivation_range != 4.5 {
            cfg.insert("deactivation_range", Tag::Double(self.deactivation_range));
        }
        if !self.key_item.is_empty() {
            cfg.insert("key_item", Tag::Compound(self.key_item.to_nbt()));
        }
        if let Some(t) = &self.display_loot_table {
            cfg.insert("override_loot_table_to_display", Tag::String(t.clone()));
        }
        c.insert("config", Tag::Compound(cfg));
        c.insert("shared_data", Tag::Compound(self.shared()));
        let mut s = Compound::new();
        save_uuid_set(&mut s, "rewarded_players", &self.rewarded);
        if self.resumes_at != 0 {
            s.insert("state_updating_resumes_at", Tag::Long(self.resumes_at));
        }
        if !self.items_to_eject.is_empty() {
            s.insert("items_to_eject", Tag::List(10, self.items_to_eject.iter().map(|i| Tag::Compound(i.to_nbt())).collect()));
        }
        if self.total_ejections_needed != 0 {
            s.insert("total_ejections_needed", Tag::Int(self.total_ejections_needed));
        }
        c.insert("server_data", Tag::Compound(s));
        c
    }

    /// `canEjectReward`: it has a key to ask for and is awake.
    pub fn can_eject(&self, state: VaultState) -> bool {
        !self.key_item.is_empty() && state != VaultState::Inactive
    }

    /// `isValidToInsert`: the same item with the same components, and enough of it.
    pub fn accepts(&self, stack: &ItemStack) -> bool {
        stack.stacks_with(&self.key_item) && stack.count >= self.key_item.count
    }

    /// `addToRewardedPlayers`: the newest at the end, the oldest forgotten past 128.
    pub fn reward(&mut self, player: Uuid) {
        if !self.rewarded.contains(&player) {
            self.rewarded.push(player);
        }
        if self.rewarded.len() > MAX_REWARDED {
            self.rewarded.remove(0);
        }
    }

    /// `setItemsToEject`.
    pub fn set_items_to_eject(&mut self, items: Vec<ItemStack>) {
        self.total_ejections_needed = items.len() as i32;
        self.items_to_eject = items;
    }

    /// `getNextItemToEject`: the last of the list goes first.
    pub fn next_item(&self) -> ItemStack {
        self.items_to_eject.last().cloned().unwrap_or(ItemStack::EMPTY)
    }

    /// `ejectionProgress`: 0 for the first item of several up to 1 for the last, which
    /// raises the pitch of the eject sound.
    pub fn ejection_progress(&self) -> f32 {
        if self.total_ejections_needed == 1 {
            return 1.0;
        }
        // `Mth.inverseLerp(left, 1, total)`.
        1.0 - (self.items_to_eject.len() as f32 - 1.0) / (self.total_ejections_needed as f32 - 1.0)
    }
}

/// What a Java client is told about a vault (`VaultBlockEntity.getUpdateTag`): the shared
/// data only.
pub fn vault_update_tag(be: &Compound) -> Compound {
    let mut out = Compound::new();
    out.insert("shared_data", be.get("shared_data").cloned().unwrap_or_else(|| Tag::Compound(Compound::new())));
    out
}

/// The key under which a block entity update for Bedrock carries the entity ids of a
/// vault's connected players (the saved data names them by UUID, Bedrock by id). It is only
/// ever on the copy sent to clients.
pub const BEDROCK_CONNECTED: &str = "flint:connected_ids";

/// The Bedrock `Vault` block actor (as Geyser sends it): the item shown, the players its
/// particles reach for, and their range. `item` writes the display item in Bedrock's form.
pub fn bedrock_vault(be: Option<&Compound>, item: &dyn Fn(&ItemStack) -> Compound) -> Compound {
    let v = Vault::load(be);
    let mut c = Compound::new();
    c.insert("display_item", Tag::Compound(item(&v.display_item)));
    let ids: Vec<Tag> = match be.and_then(|b| b.get(BEDROCK_CONNECTED)) {
        Some(Tag::LongArray(ids)) => ids.iter().map(|i| Tag::Long(*i)).collect(),
        _ => Vec::new(),
    };
    c.insert("connected_players", Tag::List(if ids.is_empty() { 0 } else { 4 }, ids));
    c.insert("connected_particle_range", Tag::Float(v.particles_range as f32));
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compound(pairs: Vec<(&str, Tag)>) -> Compound {
        Compound::of(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }

    #[test]
    fn a_fresh_trial_spawner_saves_nothing_but_what_changed() {
        let mut t = TrialSpawner::load(None);
        assert_eq!(t.config, FullConfig::default());
        assert!(t.save().0.is_empty(), "defaults are left out, like vanilla's codecs");
        t.players.push(Uuid::from_u128(7));
        t.cooldown_ends_at = 36_100;
        t.total_mobs_spawned = 2;
        t.ejecting = Some("minecraft:spawners/trial_chamber/key".into());
        t.next = Some(SpawnData::of("breeze"));
        let saved = t.save();
        assert!(matches!(saved.get("registered_players"), Some(Tag::List(11, l)) if l.len() == 1));
        assert!(matches!(saved.get("cooldown_ends_at"), Some(Tag::Long(36_100))));
        assert_eq!(TrialSpawner::load(Some(&saved)), t);
        let tag = trial_update_tag(&saved);
        assert_eq!(tag.0.len(), 1, "clients get the mob to show: {tag:?}");
        assert!(tag.compound("spawn_data").is_some());
    }

    #[test]
    fn trial_configs_read_inline_and_by_key() {
        let inline = compound(vec![
            ("spawn_range", Tag::Int(6)),
            ("total_mobs", Tag::Float(3.0)),
            (
                "spawn_potentials",
                Tag::List(10, vec![Tag::Compound(compound(vec![("data", Tag::Compound(SpawnData::of("pig").save())), ("weight", Tag::Int(2))]))]),
            ),
            (
                "loot_tables_to_eject",
                Tag::List(
                    10,
                    vec![Tag::Compound(compound(vec![("data", Tag::String("minecraft:spawners/trial_chamber/key".into())), ("weight", Tag::Int(1))]))],
                ),
            ),
        ]);
        let be = compound(vec![("normal_config", Tag::Compound(inline)), ("required_player_range", Tag::Int(20)), ("target_cooldown_length", Tag::Int(100))]);
        let t = TrialSpawner::load(Some(&be));
        let n = &t.config.normal.config;
        assert_eq!((n.spawn_range, n.total_mobs, n.simultaneous_mobs), (6, 3.0, 2.0));
        assert_eq!(n.potentials.len(), 1);
        assert_eq!(n.loot_tables, vec![("minecraft:spawners/trial_chamber/key".to_string(), 1)]);
        assert_eq!((t.config.required_player_range, t.config.target_cooldown_length), (20, 100));
        assert_eq!(t.config.ominous, Held::default());
        assert_eq!(n.target_total_mobs(2), 7, "3 + 2 for each further player");
        assert_eq!(n.target_simultaneous_mobs(1), 3);
        // What it saves reads back the same.
        assert_eq!(TrialSpawner::load(Some(&t.save())), t);
        // A field that cannot be read takes its default, the others stay.
        let bad = compound(vec![("required_player_range", Tag::Int(500)), ("target_cooldown_length", Tag::Int(100))]);
        assert_eq!(TrialSpawner::load(Some(&bad)).config, FullConfig { target_cooldown_length: 100, ..FullConfig::default() });
    }

    #[test]
    fn numbers_without_an_end_are_as_usual() {
        let usual = Config::default();
        for v in [f64::INFINITY, 1.0e39, -1.0, f64::NAN] {
            assert_eq!(Config::load(&compound(vec![("total_mobs", Tag::Double(v))])).total_mobs, usual.total_mobs, "{v}");
        }
        assert_eq!(Config::load(&compound(vec![("total_mobs", Tag::Double(3.0e38))])).total_mobs, 3.0e38);
    }

    #[test]
    fn a_spawn_egg_rewrites_both_configs() {
        let mut t = TrialSpawner::load(None);
        t.players.push(Uuid::from_u128(1));
        t.mobs.push(Uuid::from_u128(2));
        t.override_entity("zombie", None);
        assert!(t.players.is_empty() && t.mobs.is_empty() && t.next.is_none());
        for held in [&t.config.normal, &t.config.ominous] {
            assert_eq!(held.key, None);
            assert_eq!(held.config.potentials, vec![(SpawnData::of("zombie"), 1)]);
        }
        assert!(t.ensure_next(false, 0));
        assert_eq!(t.next.as_ref().unwrap().entity_name(), Some("zombie"));
        assert!(t.has_mob_to_spawn(false));
    }

    #[test]
    fn vaults_save_like_vanilla() {
        let mut v = Vault::load(None);
        assert_eq!(v.key_item.info().name, "trial_key");
        let saved = v.save();
        assert_eq!(saved.compound("config").unwrap().0.len(), 1, "only the key item differs from the codec defaults");
        assert!(saved.compound("shared_data").unwrap().0.is_empty());
        assert!(saved.compound("server_data").unwrap().0.is_empty());
        // No key item in a config that is there: a vault that cannot be opened.
        let be = compound(vec![("config", Tag::Compound(Compound::new()))]);
        assert!(Vault::load(Some(&be)).key_item.is_empty());
        assert!(!Vault::load(Some(&be)).can_eject(VaultState::Active));
        v.set_items_to_eject(vec![v.key_item.clone(), v.key_item.with_count(1), v.key_item.clone()]);
        assert_eq!(v.ejection_progress(), 0.0);
        v.items_to_eject.pop();
        assert_eq!(v.ejection_progress(), 0.5);
        v.items_to_eject.pop();
        assert_eq!(v.ejection_progress(), 1.0);
        for i in 0..130u128 {
            v.reward(Uuid::from_u128(i));
        }
        assert_eq!(v.rewarded.len(), 128);
        assert_eq!(v.rewarded[0], Uuid::from_u128(2), "the oldest are forgotten");
        v.connected.push(Uuid::from_u128(5));
        v.display_item = v.key_item.clone();
        assert!(matches!(v.save().compound("server_data").unwrap().get("total_ejections_needed"), Some(Tag::Int(3))));
        v.total_ejections_needed = 0;
        assert_eq!(Vault::load(Some(&v.save())), v);
        let tag = vault_update_tag(&v.save());
        assert_eq!(tag.0.len(), 1);
        assert!(tag.compound("shared_data").unwrap().compound("display_item").is_some());
    }
}
