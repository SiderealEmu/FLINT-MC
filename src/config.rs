//! `flint.toml` configuration. A commented default file is written on first start.

mod check;
mod file;
mod vanilla;

pub use file::{keep_private, save_setting, toml_string};
use serde::Deserialize;
use std::path::Path;

/// The game modes and difficulties by their numbers.
pub const GAMEMODES: [&str; 4] = ["survival", "creative", "adventure", "spectator"];
pub const DIFFICULTIES: [&str; 4] = ["peaceful", "easy", "normal", "hard"];

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub motd: String,
    pub max_players: usize,
    /// Measure the machine at the first start, and choose from that what the owner leaves to
    /// Flint ([`Left`]).
    pub fit_to_machine: bool,
    /// The longest chunk radius any client is sent (each gets what its game asks for).
    #[serde(deserialize_with = "view_or_auto")]
    pub view_distance: u32,
    /// How far around players the world runs (vanilla's simulation-distance).
    pub simulation_distance: u32,
    pub java: JavaConfig,
    pub bedrock: BedrockConfig,
    /// Tokio worker threads; 0 = one per CPU core.
    pub worker_threads: usize,
    /// zlib level for network compression (1 = fastest, 9 = smallest).
    pub compression_level: u32,
    /// Leave rock that nobody can see out of what players are sent (`world/buried.rs`).
    pub plain_buried_rock: bool,
    pub gamemode: String,
    /// peaceful | easy | normal | hard
    pub difficulty: String,
    /// Players can hurt each other.
    pub pvp: bool,
    /// Verify accounts with Mojang (Java) and Xbox Live (Bedrock), and encrypt connections.
    pub online_mode: bool,
    /// Players may link their Java and Bedrock accounts to have one save on both (`/link`).
    pub cross_save: bool,
    /// World folder (vanilla format). Created if it does not exist.
    pub world: String,
    /// The world preset of new worlds: "normal", "flat", "amplified"... or a data pack's.
    pub level_type: String,
    /// Seed of new worlds; empty = random.
    #[serde(deserialize_with = "text_or_number")]
    pub seed: String,
    /// Layers, biome and structures of a new superflat world: vanilla's generator-settings,
    /// a JSON object (empty = "{}").
    pub generator_settings: String,
    /// New worlds get villages, temples and the like (vanilla generate-structures). An
    /// existing world keeps what it was made with.
    pub generate_structures: bool,
    /// Threads generating terrain; 0 = one fewer than the CPU cores.
    pub generation_threads: usize,
    /// A tick uses several cores (docs/multicore-ticking.md); off: one core does it all.
    pub multi_core_ticking: bool,
    /// Threads a tick may use then, the game's own among them; 0 = one for each core (at most 12).
    pub tick_threads: usize,
    /// Permission level `/op` gives (1-4), like vanilla's op-permission-level.
    pub op_permission_level: u8,
    /// Permission level of functions (1-4).
    pub function_permission_level: u8,
    /// Only players on the whitelist may join.
    pub white_list: bool,
    /// Kick players who are not on the whitelist when it is reloaded or turned on.
    pub enforce_whitelist: bool,
    /// A line to type in at the bottom of a terminal, with Tab and the arrow keys.
    pub console_editing: bool,
    /// Show commands run from the console / RCON to online operators.
    pub broadcast_console_to_ops: bool,
    pub broadcast_rcon_to_ops: bool,
    /// `/defaultgamemode` also changes the game mode of everyone online.
    pub force_gamemode: bool,
    /// With nobody online the game keeps running this many seconds, then pauses (vanilla's
    /// pause-when-empty-seconds); 0 never pauses, so force-loaded chunks keep working.
    pub pause_when_empty_seconds: i32,
    /// Players who are not operators can't change blocks this many blocks around the world
    /// spawn (vanilla spawn-protection); off while ops.json is empty, 0 turns it off.
    pub spawn_protection: i32,
    /// Kick players who do nothing for this many minutes (vanilla player-idle-timeout); 0 never.
    pub player_idle_timeout: i32,
    /// Answer server list pings (vanilla enable-status).
    pub enable_status: bool,
    /// Also answer the server list pings of clients older than 1.7 (vanilla
    /// enable-legacy-status); only while enable_status is on.
    pub enable_legacy_status: bool,
    /// Leave player names out of the server list (vanilla hide-online-players).
    pub hide_online_players: bool,
    /// Let clients transferred from another server join (vanilla accepts-transfers).
    pub accepts_transfers: bool,
    /// Comma-separated ids (vanilla allowed-connection-ids): when set, Java clients and
    /// server list pings are only answered if the address they dialled ends in `?_id=<id>`
    /// with one of them (a proxy or launcher adds it); empty: everyone.
    pub allowed_connection_ids: String,
    /// Contact shown with the server status (vanilla status-contact-details); empty: none.
    pub status_contact_details: String,
    /// Comma-separated data pack ids a new world starts with enabled and disabled (vanilla
    /// initial-enabled-packs, initial-disabled-packs). World folder packs are `file/<name>`.
    pub initial_enabled_packs: String,
    pub initial_disabled_packs: String,
    /// Answer GameSpy4 queries on UDP `query_port` (vanilla enable-query, query.port).
    pub enable_query: bool,
    pub query_port: i64,
    /// Kick Java players who send more packets a second than this on average (vanilla
    /// rate-limit); 0: no limit.
    pub rate_limit: i32,
    /// Milliseconds one game tick may take before the server counts as crashed and shuts
    /// down (vanilla max-tick-time); 0 or less: never.
    pub max_tick_time: i64,
    /// Have the session server check that a player logs in from the address they
    /// authenticated from (vanilla prevent-proxy-connections).
    pub prevent_proxy_connections: bool,
    /// Java players' chat must be signed with their account's key (vanilla
    /// enforce-secure-profile; only with online_mode).
    pub enforce_secure_profile: bool,
    /// An outside service that hides bad words in chat, on signs and in books from players who
    /// have text filtering on (vanilla text-filtering-config, a JSON text, and
    /// text-filtering-version).
    pub text_filtering_config: String,
    pub text_filtering_version: i32,
    /// The world border can't reach further than this from 0 (vanilla max-world-size).
    pub max_world_size: i32,
    /// Show players' IP addresses in the log (vanilla log-ips).
    pub log_ips: bool,
    /// Survival players may float in the air without being kicked (vanilla allow-flight).
    pub allow_flight: bool,
    /// A resource pack every Java player is offered (vanilla resource-pack, its SHA-1, id,
    /// whether it is required and the prompt shown, as a JSON text component).
    pub resource_pack: String,
    pub resource_pack_sha1: String,
    pub resource_pack_id: String,
    pub require_resource_pack: bool,
    pub resource_pack_prompt: String,
    /// A "Report Server Bug" link in the client's pause menu (vanilla bug-report-link).
    pub bug_report_link: String,
    /// Show the codeofconduct/<language>.txt text to players when they join, until they
    /// accept it (vanilla enable-code-of-conduct).
    pub enable_code_of_conduct: bool,
    /// A new world is hardcore (vanilla hardcore): difficulty stays hard and dead players
    /// come back as spectators. Existing worlds keep what their level.dat says.
    pub hardcore: bool,
    /// Players (not ops) sending chat messages or commands faster than about one every this
    /// many seconds / 10 are kicked (vanilla chat-spam-threshold-seconds and
    /// command-spam-threshold-seconds); 0 turns the check off.
    pub chat_spam_threshold_seconds: i32,
    pub command_spam_threshold_seconds: i32,
    /// Block updates one change may set off before the rest are skipped (vanilla
    /// max-chained-neighbor-updates); below 0, no limit.
    pub max_chained_neighbor_updates: i32,
    /// How far entities are shown to players, in percent of each type's own range (vanilla
    /// entity-broadcast-range-percentage, 10 to 1000).
    pub entity_broadcast_range_percentage: i32,
    /// How chunks are compressed in region files: "deflate", "lz4" or "none" (vanilla
    /// region-file-compression). Chunks already saved are read whatever they use.
    pub region_file_compression: String,
    /// Have saved chunks on the disk before the region file names them (vanilla
    /// sync-chunk-writes); off, the system writes them when it likes, and a power cut can cost
    /// chunks.
    pub sync_chunk_writes: bool,
    /// The management server (vanilla management-server-*): a JSON-RPC API over WebSocket
    /// for tools that run the server.
    pub management_server_enabled: bool,
    pub management_server_host: String,
    /// 0: any free port (the log says which).
    pub management_server_port: u16,
    /// 40 letters and digits; made and saved here when empty.
    pub management_server_secret: String,
    /// Browser origins allowed to connect, comma separated.
    pub management_server_allowed_origins: String,
    pub management_server_tls_enabled: bool,
    /// A PKCS12 keystore with the certificate and private key.
    pub management_server_tls_keystore: String,
    /// The environment variable MINECRAFT_MANAGEMENT_TLS_KEYSTORE_PASSWORD wins over this.
    pub management_server_tls_keystore_password: String,
    /// Seconds between status notifications to management connections (0: none).
    pub status_heartbeat_interval: u32,
    pub rcon: RconConfig,
    pub proxy: ProxyConfig,
    pub link: LinkConfig,
    pub plugins: PluginsConfig,
    pub replays: ReplaysConfig,
    pub combat: CombatConfig,
    pub anticheat: AntiCheatConfig,
    pub tuning: TuningConfig,
    pub far_terrain: FarTerrainConfig,
    pub idle_terrain: crate::world::ahead::Settings,
    pub upgrade: UpgradeConfig,
    pub log: crate::logfile::Settings,
    pub backup: crate::backup::Settings,
    pub history: crate::history::Settings,
    pub live_stats: LiveStatsConfig,
    pub skins: SkinsConfig,
    pub looks: LooksConfig,
    /// What the file says that Flint knows nothing of, to be told at the start.
    #[serde(skip)]
    pub remarks: Vec<String>,
    /// What else there is to say: where the settings came from.
    #[serde(skip)]
    pub news: Vec<String>,
    /// What the file leaves to Flint.
    #[serde(skip)]
    pub left: Left,
}

/// The settings that depend on how fast the machine is and how much memory it has: true for each
/// that the owner has not set. `crate::machine` chooses those.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Left {
    pub view_distance: bool,
    pub generation_threads: bool,
    pub tick_threads: bool,
    pub worker_threads: bool,
}

impl Left {
    fn of(file: &toml::Table) -> Left {
        let auto = |key: &str| file.get(key).is_none_or(|v| v.as_str().is_some_and(|s| s.eq_ignore_ascii_case(AUTO)));
        // (These have always had a 0 for it.)
        let zero = |key: &str| file.get(key).is_none_or(|v| v.as_integer() == Some(0));
        let one_core = file.get("multi_core_ticking").and_then(|v| v.as_bool()) == Some(false);
        Left {
            view_distance: auto("view_distance"),
            generation_threads: zero("generation_threads"),
            tick_threads: zero("tick_threads") && !one_core,
            worker_threads: zero("worker_threads"),
        }
    }

    pub fn any(&self) -> bool {
        *self != Left::default()
    }
}

/// What the owner writes to leave a setting to Flint.
const AUTO: &str = "auto";

/// A number, or "auto": then the usual one until the machine is known.
fn view_or_auto<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    Ok(number_or_auto(d)?.unwrap_or(USUAL_VIEW))
}

/// A number, or "auto": None.
fn number_or_auto<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Set {
        Number(u32),
        Word(String),
    }
    match Set::deserialize(d) {
        Ok(Set::Number(n)) => Ok(Some(n)),
        Ok(Set::Word(w)) if w.eq_ignore_ascii_case(AUTO) => Ok(None),
        _ => Err(serde::de::Error::custom(format!("expected a number or \"{AUTO}\""))),
    }
}

/// A text, or a number written without quotation marks.
fn text_or_number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Set {
        Number(i64),
        Text(String),
    }
    match Set::deserialize(d) {
        Ok(Set::Number(n)) => Ok(n.to_string()),
        Ok(Set::Text(text)) => Ok(text),
        Err(_) => Err(serde::de::Error::custom("expected a number or a text")),
    }
}

/// What is used where the machine has not been measured.
pub const USUAL_VIEW: u32 = 36;

/// One set of fighting rules for Java and Bedrock players alike (game/combat.rs).
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct CombatConfig {
    /// "java" or "bedrock": the edition whose rules everyone fights by.
    pub rules: String,
    /// Single rules; left out, each follows `rules`.
    pub attack_cooldown: Option<bool>,
    pub sweep_attacks: Option<bool>,
    /// "java" or "bedrock".
    pub weapon_damage: Option<String>,
    pub critical_hits: Option<String>,
    pub knockback: Option<String>,
    /// Blocks of reach accepted beyond a player's own, to allow for lag: for hits on
    /// entities, and for breaking, placing and using blocks.
    pub entity_reach_buffer: f64,
    pub block_reach_buffer: f64,
    /// How Bedrock players see the attack cooldown: "actionbar", "title" or "off".
    pub bedrock_cooldown_indicator: String,
    /// What Bedrock players may hold in the off hand: "java" (anything) or "bedrock".
    pub bedrock_offhand: String,
}

impl Default for CombatConfig {
    fn default() -> Self {
        Self { rules: "java".into(), attack_cooldown: None, sweep_attacks: None, weapon_damage: None, critical_hits: None, knockback: None, entity_reach_buffer: 3.0, block_reach_buffer: 1.0, bedrock_cooldown_indicator: "actionbar".into(), bedrock_offhand: "bedrock".into() }
    }
}

impl CombatConfig {
    /// The rules this section asks for, or what is wrong with it.
    pub fn rules(&self) -> Result<crate::game::combat::Rules, String> {
        use crate::game::combat::{Flavor, Indicator, Rules};
        let flavor = |key: &str, v: &str| match v.to_ascii_lowercase().as_str() {
            "java" => Ok(Flavor::Java),
            "bedrock" => Ok(Flavor::Bedrock),
            other => Err(format!("[combat] {key} = \"{other}\": expected \"java\" or \"bedrock\"")),
        };
        let mut r = match flavor("rules", &self.rules)? {
            Flavor::Java => Rules::java(),
            Flavor::Bedrock => Rules::bedrock(),
        };
        if let Some(v) = self.attack_cooldown {
            r.cooldown = v;
        }
        if let Some(v) = self.sweep_attacks {
            r.sweep = v;
        }
        if let Some(v) = &self.weapon_damage {
            r.damage = flavor("weapon_damage", v)?;
        }
        if let Some(v) = &self.critical_hits {
            r.crits = flavor("critical_hits", v)?;
        }
        if let Some(v) = &self.knockback {
            r.knockback = flavor("knockback", v)?;
        }
        for (name, v) in [("entity_reach_buffer", self.entity_reach_buffer), ("block_reach_buffer", self.block_reach_buffer)] {
            if !(0.0..=64.0).contains(&v) {
                return Err(format!("[combat] {name} = {v}: expected 0 to 64"));
            }
        }
        r.reach_buffer = self.entity_reach_buffer;
        r.block_reach_buffer = self.block_reach_buffer;
        r.indicator = match self.bedrock_cooldown_indicator.to_ascii_lowercase().as_str() {
            "actionbar" | "action_bar" => Indicator::ActionBar,
            "title" => Indicator::Title,
            "off" | "none" | "false" => Indicator::Off,
            other => return Err(format!("[combat] bedrock_cooldown_indicator = \"{other}\": expected \"actionbar\", \"title\" or \"off\"")),
        };
        r.any_offhand = flavor("bedrock_offhand", &self.bedrock_offhand)? == Flavor::Java;
        Ok(r)
    }
}

/// The built-in anti-cheat (game/sim/guard.rs).
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AntiCheatConfig {
    pub enabled: bool,
    /// "correct", "watch" or "off": how players move, what they hit, what they dig and build.
    pub movement: String,
    pub combat: String,
    pub blocks: String,
    /// The most that happens to Bedrock players: only "watch" until real devices have played with it.
    pub bedrock: String,
    /// Times how far off a client may be before anything happens.
    pub tolerance: f64,
    pub tell_operators: bool,
    /// Corrections within a minute after which a player is thrown out. 0: never.
    pub kick_after: u32,
}

impl Default for AntiCheatConfig {
    fn default() -> Self {
        let on = || "correct".to_string();
        Self { enabled: true, movement: on(), combat: on(), blocks: on(), bedrock: "watch".to_string(), tolerance: 1.0, tell_operators: true, kick_after: 0 }
    }
}

impl AntiCheatConfig {
    /// The rules this section asks for, or what is wrong with it.
    pub fn rules(&self) -> Result<crate::game::guard::Rules, String> {
        use crate::game::guard::{Act, Rules};
        let act = |key: &str, v: &str| match v.to_ascii_lowercase().as_str() {
            "correct" => Ok(Act::Correct),
            "watch" => Ok(Act::Watch),
            "off" => Ok(Act::Off),
            other => Err(format!("[anticheat] {key} = \"{other}\": expected \"correct\", \"watch\" or \"off\"")),
        };
        if !(0.1..=100.0).contains(&self.tolerance) {
            return Err(format!("[anticheat] tolerance = {}: expected 0.1 to 100", self.tolerance));
        }
        let rules = Rules {
            movement: act("movement", &self.movement)?,
            combat: act("combat", &self.combat)?,
            blocks: act("blocks", &self.blocks)?,
            bedrock: act("bedrock", &self.bedrock)?,
            tolerance: self.tolerance,
            tell_operators: self.tell_operators,
            kick_after: self.kick_after,
        };
        Ok(if self.enabled { rules } else { Rules::OFF })
    }
}

/// The server's live figures on players' screens (`/stats`).
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct LiveStatsConfig {
    /// "operators", "everyone" or "nobody".
    pub who: String,
    /// Whoever may see them has them before them as they join.
    pub on_join: bool,
}

/// Who may see them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StatsFor {
    Operators,
    Everyone,
    Nobody,
}

impl Default for LiveStatsConfig {
    fn default() -> Self {
        LiveStatsConfig { who: "operators".into(), on_join: false }
    }
}

impl LiveStatsConfig {
    pub fn who(&self) -> Result<StatsFor, String> {
        match self.who.to_ascii_lowercase().as_str() {
            "operators" => Ok(StatsFor::Operators),
            "everyone" => Ok(StatsFor::Everyone),
            "nobody" => Ok(StatsFor::Nobody),
            other => Err(format!("[live_stats] who = \"{other}\": expected \"operators\", \"everyone\" or \"nobody\"")),
        }
    }
}

/// Resource packs that give one edition's players the other's look (src/looks).
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct LooksConfig {
    /// "rules" (the edition whose rules `[combat]` plays by), "java", "bedrock" or "off".
    pub style: String,
    /// Players have to take the pack to join.
    pub require_pack: bool,
    /// Where Bedrock players see Java's attack indicator: "auto", "crosshair" or "hotbar".
    pub attack_indicator: String,
}

impl Default for LooksConfig {
    fn default() -> Self {
        Self { style: "rules".into(), require_pack: true, attack_indicator: "auto".into() }
    }
}

impl LooksConfig {
    /// The look everyone gets (if this server gives one) and the attack indicator's place, or
    /// what is wrong with this section.
    pub fn read(&self, combat: &CombatConfig) -> Result<(Option<crate::looks::Style>, crate::looks::SwordPlace), String> {
        use crate::looks::{Style, SwordPlace};
        let style = match self.style.to_ascii_lowercase().as_str() {
            "rules" if combat.rules.eq_ignore_ascii_case("bedrock") => Some(Style::Bedrock),
            "rules" | "java" => Some(Style::Java),
            "bedrock" => Some(Style::Bedrock),
            "off" | "none" | "false" => None,
            other => return Err(format!("[looks] style = \"{other}\": expected \"rules\", \"java\", \"bedrock\" or \"off\"")),
        };
        let place = match self.attack_indicator.to_ascii_lowercase().as_str() {
            "auto" => SwordPlace::Auto,
            "crosshair" => SwordPlace::Crosshair,
            "hotbar" => SwordPlace::Hotbar,
            other => return Err(format!("[looks] attack_indicator = \"{other}\": expected \"auto\", \"crosshair\" or \"hotbar\"")),
        };
        Ok((style, place))
    }
}

/// Live updates: a new Flint binary takes over without disconnecting anyone.
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct UpgradeConfig {
    /// Update by itself when the binary on disk changes.
    pub watch: bool,
    /// The binary an update starts; empty: the file this server was started from.
    pub binary: String,
    /// Bedrock games whose lists an update changes join again by themselves; false: the update
    /// waits until they have left (bedrock/conn/come_back.rs).
    pub bedrock_rejoin: bool,
}

impl Default for UpgradeConfig {
    fn default() -> Self {
        Self { watch: false, binary: String::new(), bedrock_rejoin: true }
    }
}

/// Skins across editions (see `crate::skin`).
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct SkinsConfig {
    /// Bedrock players see Java players' skins and capes.
    pub java_to_bedrock: bool,
    /// Java players see Bedrock players' skins (needs a signing service: see below).
    pub bedrock_to_java: bool,
    /// MineSkin API key: with it, each new Bedrock skin is uploaded once to be signed.
    pub mineskin_key: String,
    /// Without a signed skin of our own, ask Geyser's public API for the one it last
    /// converted for the player.
    pub geyser_lookup: bool,
    /// Offline mode: look up each Java player's skin by name at Mojang.
    pub offline_lookup: bool,
    /// Hosts Java skin images may be downloaded from (`host` or `host:port`).
    pub texture_hosts: Vec<String>,
    pub mineskin_url: String,
    pub geyser_url: String,
    /// Where names are turned into account ids for `offline_lookup`.
    pub profile_api: String,
    /// Folder for downloaded skins and signed ones.
    pub cache: String,
}

impl Default for SkinsConfig {
    fn default() -> Self {
        Self {
            java_to_bedrock: true,
            bedrock_to_java: true,
            mineskin_key: String::new(),
            geyser_lookup: true,
            offline_lookup: false,
            texture_hosts: vec!["textures.minecraft.net".into()],
            mineskin_url: "https://api.mineskin.org".into(),
            geyser_url: "https://api.geysermc.org".into(),
            profile_api: "https://api.mojang.com".into(),
            cache: "cache/skins".into(),
        }
    }
}

/// Device-aware tuning: what each player is sent is fitted to their device and connection
/// (see `net::tune`).
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct TuningConfig {
    /// false: everybody is always sent everything.
    pub enabled: bool,
    /// Keep adjusting while a player plays, from their latency and chunk speed.
    pub adaptive: bool,
    /// Limits for weak devices and for mid-range ones (0: none); strong devices and Java
    /// clients are limited by `view_distance` alone.
    pub low_view_distance: u32,
    pub mid_view_distance: u32,
    /// Live adjustment never takes a player's view distance below this.
    pub min_view_distance: u32,
}

impl Default for TuningConfig {
    fn default() -> Self {
        Self { enabled: true, adaptive: true, low_view_distance: 0, mid_view_distance: 0, min_view_distance: 4 }
    }
}

/// Far terrain: surface chunks beyond a distance from each player (see `world::far`).
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct FarTerrainConfig {
    pub enabled: bool,
    /// Chunks around a player that are real (everything ticks and can be touched there). None:
    /// as far as the world runs, and never less than usual.
    #[serde(deserialize_with = "number_or_auto")]
    pub real_distance: Option<u32>,
    /// The most a player sees, surface chunks included (takes the place of `view_distance`).
    /// None: what `view_distance` says if the owner has set that, else `fitting`.
    #[serde(deserialize_with = "number_or_auto")]
    pub view_distance: Option<u32>,
    /// The most for this machine, where the owner leaves it open (`crate::machine`).
    #[serde(skip)]
    pub fitting: u32,
}

/// How far the world is real under far terrain, at the least, unless the owner says so.
const USUAL_REAL: u32 = 10;

impl Default for FarTerrainConfig {
    fn default() -> Self {
        Self { enabled: true, real_distance: None, view_distance: None, fitting: crate::world::far::MAX_VIEW }
    }
}

impl Config {
    /// The most chunks around a player that are sent: with far terrain on, surface chunks
    /// reach past `view_distance` (in worlds that have them).
    pub fn max_view(&self) -> u32 {
        self.far().map_or(self.view_distance, |o| o.view_distance as u32)
    }

    /// How far around a player the world is real: loaded, ticking, with its mobs.
    pub fn real_view(&self) -> u32 {
        self.far().map_or(self.view_distance, |o| o.real_distance as u32)
    }

    /// Far terrain's distances, if it is on. An owner who has set `view_distance` and says
    /// nothing else has said how far players see: surface chunks then only fill what of that is
    /// not real, and there are none if all of it is.
    pub fn far(&self) -> Option<crate::world::far::FarOptions> {
        let far = &self.far_terrain;
        if !far.enabled {
            return None;
        }
        let real = far.real_distance.unwrap_or(self.simulation_distance.max(USUAL_REAL));
        let open = if self.left.view_distance { far.fitting } else { self.view_distance };
        if far.view_distance.is_none() && open <= real {
            return None;
        }
        let view = far.view_distance.unwrap_or(open).clamp(3, crate::world::far::MAX_VIEW) as i32;
        Some(crate::world::far::FarOptions { real_distance: (real as i32).clamp(3, view), view_distance: view })
    }
}

/// Recording the game, to watch it again (`/replay`).
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct ReplaysConfig {
    /// Where the recordings are kept.
    pub folder: String,
    /// How far around each recorded player the land is kept, in chunks (2 to 32).
    pub chunks: u32,
    /// Record everything as long as somebody is online, an hour a file.
    pub automatic: bool,
    /// Automatic recordings older than this many days are deleted (0: none for that).
    pub keep_days: u32,
    /// So much room automatic recordings may take, in MB: the oldest go first (0: no limit).
    pub max_size_mb: u32,
}

impl Default for ReplaysConfig {
    fn default() -> Self {
        Self { folder: "replays".into(), chunks: 8, automatic: false, keep_days: 7, max_size_mb: 10_240 }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct PluginsConfig {
    /// Load WebAssembly plugins (`*.wasm`) from `folder`.
    pub enabled: bool,
    /// Holds the plugins and, inside it, each plugin's data folder.
    pub folder: String,
    /// Memory each plugin may use (MB).
    pub max_memory_mb: u32,
    /// A plugin call running longer than this (ms) is stopped and the plugin disabled.
    pub timeout_ms: u32,
    /// How many of the plugins' jobs (work they do beside the game) run at once. 0: half as many
    /// as the machine has cores.
    pub job_threads: u32,
    /// How long one job may take (s).
    pub job_seconds: u32,
    /// Players must take the resource pack built from plugin items to join (otherwise
    /// they may decline it and see those items without their pictures).
    pub require_pack: bool,
    /// Where Java clients download that pack. Empty: from this server's own Java port.
    pub java_pack_url: String,
    /// How big each plugin's database may grow (MB).
    pub database_max_mb: u32,
    /// How often in ten minutes a plugin that stopped by a mistake of its own is started again.
    pub restarts: u32,
    /// Start a plugin anew by itself when its file changes.
    pub watch: bool,
    /// Who may get plugins from the network with `/plugins get` and `update`.
    pub downloads: crate::plugin::Downloads,
    /// `[plugins.network]`: plugin id (or `*`, every plugin) to the hosts it may send web
    /// requests and open web sockets and TCP lines to, and the ports it may listen on
    /// (`"listen 8192"`). Plugins have no network access without an entry.
    pub network: std::collections::BTreeMap<String, Vec<String>>,
    /// `[plugins.web]`: plugin id to the address its web site is shown on. Plugins show no
    /// web site without an entry.
    pub web: std::collections::BTreeMap<String, String>,
}

impl Default for PluginsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            folder: "plugins".into(),
            max_memory_mb: 64,
            timeout_ms: 1000,
            job_threads: 0,
            job_seconds: 60,
            require_pack: false,
            java_pack_url: String::new(),
            database_max_mb: 256,
            restarts: 3,
            watch: false,
            downloads: Default::default(),
            network: Default::default(),
            web: Default::default(),
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct RconConfig {
    pub enabled: bool,
    pub bind: String,
    /// RCON stays off while this is empty.
    pub password: String,
}

impl Default for RconConfig {
    fn default() -> Self {
        Self { enabled: false, bind: "0.0.0.0:25575".into(), password: String::new() }
    }
}

/// One world on several machines (docs/elastic-scaling.md), an experiment: it is not in the file a new server gets.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct LinkConfig {
    /// Where doors reach this server (`flint --door`). Empty: none do.
    pub bind: String,
    /// What a door and its server both know.
    pub secret: String,
    /// Other machines may run a part of this world (`flint --join`).
    pub machines: bool,
    /// For a machine that joined: it keeps a copy of the world, and goes on with it if the first machine dies.
    pub stands_in: bool,
}

/// Behind a proxy (net/proxy.rs).
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct ProxyConfig {
    /// What Velocity signs its word with. Not empty: Java players come through Velocity alone.
    pub velocity_secret: String,
    /// Where WaterdogPE connects from. Not empty: Bedrock players come from there alone.
    pub waterdog_addresses: String,
    /// Where games behind Velocity reach this server's Java port, for packs.
    pub java_pack_address: String,
}

impl ProxyConfig {
    /// Java players come through Velocity.
    pub fn velocity(&self) -> bool {
        !self.velocity_secret.is_empty()
    }

    /// `java_pack_address`, taken apart.
    pub fn packs(&self) -> Result<Option<(String, u16)>, String> {
        let text = self.java_pack_address.trim();
        if text.is_empty() {
            return Ok(None);
        }
        let (host, port) = text.rsplit_once(':').filter(|(h, _)| !h.contains(':') || h.starts_with('[') && h.ends_with(']')).unwrap_or((text, "25565"));
        let host = host.trim_start_matches('[').trim_end_matches(']');
        let port = port.parse::<u16>().ok().filter(|p| *p != 0);
        match port.filter(|p| crate::java::http::pack_url(host, *p, "").is_some()) {
            Some(port) => Ok(Some((host.to_string(), port))),
            None => Err(format!("java_pack_address = \"{text}\": it is an address and a port, like play.example.org:25566")),
        }
    }

    fn check(&self) -> Result<(), String> {
        // A file that somebody copied a line of into the settings may bring its line's end along: both sides
        // would have other secrets, and nobody would see why.
        if self.velocity_secret.trim() != self.velocity_secret {
            return Err("velocity_secret begins or ends with a blank: it is the text of Velocity's forwarding.secret alone".into());
        }
        crate::net::proxy::Addresses::read(&self.waterdog_addresses).map_err(|e| format!("waterdog_addresses: {e}"))?;
        self.packs().map(drop)
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct JavaConfig {
    pub enabled: bool,
    pub bind: String,
    /// Packets at least this large are compressed; -1 disables compression (best for LAN).
    pub compression_threshold: i32,
    /// Announce the server to the LAN games list of Java clients (multicast, UDP 4445).
    pub lan_visibility: bool,
    /// The oldest Java version whose players may join.
    pub oldest_version: String,
    /// Tell players of the world without waiting for answers that are known (java/conn/ahead.rs).
    pub quick_join: bool,
    /// Send one biome in place of several high above the land (`world/high_air.rs`), and in far terrain wherever
    /// nothing has a colour of them (`world/tinted.rs`).
    pub plain_high_air: bool,
    /// Mojang session server (only changed for testing).
    pub session_server: String,
    /// Where Mojang's keys for signed chat come from (only changed for testing).
    pub services_server: String,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct BedrockConfig {
    pub enabled: bool,
    pub bind: String,
    /// Batches at least this large are compressed.
    pub compression_threshold: u16,
    /// Accept NetherNet (WebRTC) connections, the only kind Bedrock 1.26.60+ makes: HTTP
    /// signaling on the same port over TCP, game traffic on the UDP socket RakNet uses.
    pub nethernet: bool,
    /// Answer LAN discovery (UDP 7551) so the server shows in LAN games lists.
    pub lan_visibility: bool,
    /// Let consoles in split screen bring their extra players (up to three more on one
    /// connection). Off: a second player's login is refused, the first one keeps playing.
    pub split_screen: bool,
    /// Show item displays with an entity of Flint's own (`bedrock/hand.rs`) to players who have
    /// one of its packs, instead of the way that works without a pack.
    pub display_entity: bool,
    /// Show plates of the same block of a moving structure as one entity (`bedrock/hull.rs`) to
    /// players who have the pack with what plugins add, instead of each block by itself.
    pub whole_hulls: bool,
    /// What that was called while it was to be tried out. Nobody reads it: the settings files of
    /// that time all say `false`, because the default was written there.
    #[serde(rename = "hull_entity")]
    pub hulls_on_trial: Option<bool>,
    /// Name land to clients that keep it from earlier, and send only what they lack
    /// (`bedrock/conn/keep.rs`).
    pub client_cache: bool,
    /// Show players the world before they ask for it (bedrock/conn/ahead.rs).
    pub quick_join: bool,
    /// Public IP address(es) to give NetherNet clients, comma-separated, for servers behind
    /// NAT or a proxy. Empty: the address the client reached and the local address.
    pub public_address: String,
    /// PEM certificate chain and private key for HTTPS signaling (no trust prompt).
    pub tls_cert: String,
    pub tls_key: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            motd: "A Flint server".into(),
            max_players: 100,
            fit_to_machine: true,
            view_distance: USUAL_VIEW,
            simulation_distance: 10,
            java: JavaConfig::default(),
            bedrock: BedrockConfig::default(),
            worker_threads: 0,
            compression_level: 4,
            plain_buried_rock: true,
            gamemode: "survival".into(),
            difficulty: "easy".into(),
            pvp: true,
            world: "world".into(),
            level_type: "normal".into(),
            seed: String::new(),
            generator_settings: "{}".into(),
            generate_structures: true,
            generation_threads: 0,
            multi_core_ticking: true,
            tick_threads: 0,
            online_mode: true,
            cross_save: true,
            op_permission_level: 4,
            function_permission_level: 2,
            white_list: false,
            enforce_whitelist: false,
            console_editing: true,
            broadcast_console_to_ops: true,
            broadcast_rcon_to_ops: true,
            force_gamemode: false,
            pause_when_empty_seconds: 60,
            spawn_protection: 16,
            player_idle_timeout: 0,
            enable_status: true,
            hide_online_players: false,
            enable_legacy_status: true,
            accepts_transfers: false,
            allowed_connection_ids: String::new(),
            prevent_proxy_connections: false,
            enforce_secure_profile: true,
            text_filtering_config: String::new(),
            text_filtering_version: 0,
            max_tick_time: 60000,
            rate_limit: 0,
            initial_enabled_packs: "vanilla".into(),
            initial_disabled_packs: String::new(),
            enable_query: false,
            query_port: 25565,
            status_contact_details: String::new(),
            max_world_size: 29_999_984,
            log_ips: true,
            allow_flight: false,
            hardcore: false,
            resource_pack: String::new(),
            resource_pack_sha1: String::new(),
            resource_pack_id: String::new(),
            require_resource_pack: false,
            resource_pack_prompt: String::new(),
            bug_report_link: String::new(),
            enable_code_of_conduct: false,
            chat_spam_threshold_seconds: 10,
            command_spam_threshold_seconds: 10,
            max_chained_neighbor_updates: 1_000_000,
            entity_broadcast_range_percentage: 100,
            region_file_compression: "deflate".into(),
            sync_chunk_writes: true,
            management_server_enabled: false,
            management_server_host: "localhost".into(),
            management_server_port: 0,
            management_server_secret: String::new(),
            management_server_allowed_origins: String::new(),
            management_server_tls_enabled: true,
            management_server_tls_keystore: String::new(),
            management_server_tls_keystore_password: String::new(),
            status_heartbeat_interval: 0,
            rcon: RconConfig::default(),
            proxy: ProxyConfig::default(),
            link: LinkConfig::default(),
            plugins: PluginsConfig::default(),
            replays: ReplaysConfig::default(),
            combat: CombatConfig::default(),
            anticheat: AntiCheatConfig::default(),
            tuning: TuningConfig::default(),
            far_terrain: FarTerrainConfig::default(),
            idle_terrain: Default::default(),
            upgrade: UpgradeConfig::default(),
            log: Default::default(),
            backup: Default::default(),
            history: Default::default(),
            live_stats: Default::default(),
            skins: SkinsConfig::default(),
            looks: LooksConfig::default(),
            remarks: Vec::new(),
            news: Vec::new(),
            left: Left::default(),
        }
    }
}

impl Default for JavaConfig {
    fn default() -> Self {
        Self { enabled: true, bind: "0.0.0.0:25565".into(), compression_threshold: 256, lan_visibility: true, oldest_version: "1.20".into(), quick_join: true, plain_high_air: true, session_server: "https://sessionserver.mojang.com".into(), services_server: "https://api.minecraftservices.com".into() }
    }
}

impl Default for BedrockConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            bind: "0.0.0.0:19132".into(),
            compression_threshold: 256,
            nethernet: true,
            lan_visibility: true,
            split_screen: true,
            display_entity: false,
            whole_hulls: true,
            hulls_on_trial: None,
            client_cache: false,
            quick_join: true,
            public_address: String::new(),
            tls_cert: String::new(),
            tls_key: String::new(),
        }
    }
}

pub const DEFAULT_FILE: &str = r#"# Flint server configuration

motd = "A Flint server"
max_players = 100
# Fit Flint to the machine: the first start on a machine measures for a second or two how fast
# it is, and chooses from that and from its memory what you leave open here: view_distance =
# "auto", and 0 for generation_threads, tick_threads and worker_threads. Values you set stay as
# they are. `flint --measure` measures again (a new processor or more memory is noticed by
# itself). Nothing of it leaves this machine. false: the usual values, whatever the machine is.
fit_to_machine = true
# The longest view distance (chunk radius) any player is sent. Every player gets what
# their own game asks for, up to this: the render distance set in their video settings,
# which the game itself limits to what the device can show (Java goes up to 32, the
# strongest consoles to about 36, Windows PCs further still). Lower it to save memory
# and bandwidth; [tuning] can give weak devices less. "auto": 36, or less (never under 10)
# where the machine is slow or has little memory, and in the overworld as far as
# [far_terrain] reaches, which costs far less.
view_distance = "auto"
# How far around each player the world runs: mobs move and spawn, crops grow, redstone and
# furnaces work (vanilla's simulation-distance). Chunks farther away are only shown.
simulation_distance = 10
# survival | creative | adventure | spectator (/defaultgamemode changes it here)
gamemode = "survival"
# peaceful | easy | normal | hard (/difficulty changes it here)
difficulty = "easy"
# Whether players can hurt each other.
pvp = true
# World folder in vanilla's format: point this at an existing Java world to use it.
world = "world"
# Terrain for a new world: "normal" (vanilla's), "flat" (superflat), "large_biomes",
# "amplified", "single_biome_surface", "debug_all_block_states", or a world preset of a data
# pack ("name:preset") put into the world's datapacks folder before the first start.
level_type = "normal"
# Seed for a new world: a number or any text, like vanilla. Empty picks a random one.
seed = ""
# A new superflat world's layers and biome, as vanilla's generator-settings JSON, e.g.
# '{"layers":[{"block":"minecraft:bedrock","height":1},{"block":"minecraft:stone","height":3}],"biome":"minecraft:desert"}'.
# "{}" (or a setting vanilla cannot read) gives the default: bedrock, dirt, grass, plains.
generator_settings = "{}"
# New worlds get villages, temples, strongholds and the like.
generate_structures = true
# Threads that generate terrain; 0 = as many as fit the machine, at most one fewer than the
# CPU cores.
generation_threads = 0
# Use several CPU cores for each tick of a world: for mobs, redstone, water and lava, for the
# overworld, the Nether and the End side by side, and for parts of one world where players are far
# apart. The world does exactly the same with it on or off. false = one core does it all.
multi_core_ticking = true
# How many threads a tick may use then; 0 = as many as fit the machine, at most one for each
# core and 12.
tick_threads = 0
# Check accounts with Mojang (Java) and Xbox Live (Bedrock) and encrypt traffic, like
# vanilla. Set to false only on a LAN or behind a proxy that authenticates players.
online_mode = true
# Cross-save: players may link their Java and their Bedrock account with /link, and have one
# save on both. Operators switch it in the game with /crosssave on and /crosssave off.
cross_save = true
# Threads for the network; 0 = as many as fit the machine, at most one per CPU core.
worker_threads = 0
# Network compression level, 1 (fastest) .. 9 (smallest).
compression_level = 4
# Send rock that has nothing but rock around it as plain rock: chunks get a third smaller, and
# players are told of the real blocks before they can come into sight. Cheats that look through
# the ground then find no ores there either.
plain_buried_rock = true

# Operators, the whitelist and bans live in vanilla's files next to this one (ops.json,
# whitelist.json, banned-players.json, banned-ips.json). Type commands on the console.
# Permission level /op gives: 1 bypass spawn protection, 2 cheats and command blocks,
# 3 multiplayer management (kick, ban, op), 4 everything (stop, save).
op_permission_level = 4
function_permission_level = 2
# Only players on the whitelist may join (/whitelist on and off change this here);
# enforce_whitelist kicks the rest when it changes.
white_list = false
enforce_whitelist = false
# The console in a terminal: the line you type stays at the bottom, Tab completes commands,
# and the arrow keys bring back earlier ones (.console_history). false: plain lines, for a
# program that shows the console and is confused by this.
console_editing = true
# Show console and RCON commands to online operators.
broadcast_console_to_ops = true
broadcast_rcon_to_ops = true
# /defaultgamemode also switches everyone online.
force_gamemode = false
# With nobody online the game keeps running this many seconds, then pauses until someone
# joins. 0 never pauses (force-loaded farms keep working), like vanilla.
pause_when_empty_seconds = 60
# Players who are not operators can't break or use blocks this many blocks around the
# world spawn. Off while ops.json is empty; 0 turns it off.
spawn_protection = 16
# Kick players who do nothing for this many minutes (/setidletimeout changes it); 0 never.
player_idle_timeout = 0
# Answer server list pings; hide_online_players keeps names out of the list (the count
# stays). A 64x64 server-icon.png next to this file is shown as the server's icon.
enable_status = true
hide_online_players = false
# Also answer the old server list ping that clients before 1.7 and some monitoring tools send.
enable_legacy_status = true
# Let players sent here from another server (/transfer) join.
accepts_transfers = false
# Only answer Java clients and server list pings whose server address ends in "?_id=<id>"
# with one of these comma-separated ids (a proxy or launcher adds it). Empty: everyone.
allowed_connection_ids = ""
# Contact shown with the server status (vanilla status-contact-details).
status_contact_details = ""
# The data packs a new world starts with, as comma-separated ids ("file/<name>" for a pack
# in the world's datapacks folder). Packs not listed as disabled are enabled when found.
# Add one of vanilla's experiments here before the world is first made to play with it:
# minecart_improvements (faster, smoother carts and the max_minecart_speed game rule),
# trade_rebalance (other villager trades) or redstone_experiments (redstone dust that
# updates what it powers from the source outwards).
initial_enabled_packs = "vanilla"
initial_disabled_packs = ""
# Answer status queries (the GameSpy4 protocol server lists and monitoring tools use) on
# this UDP port, at the Java listener's address.
enable_query = false
query_port = 25565
# Kick Java players who send more than this many packets a second on average; 0: no limit.
rate_limit = 0
# If one game tick takes longer than this many milliseconds the server counts itself as
# crashed: it writes a report to crash-reports/ and exits. 0 turns that off.
max_tick_time = 60000
# With online_mode, refuse players whose address differs from the one they signed in from
# (VPNs and proxies).
prevent_proxy_connections = false
# With online_mode, Java players can only chat with messages their game signed with the key
# Mojang gave their account, so that everyone's game can check who said what. Turn it off to
# let players without such a key chat as well.
enforce_secure_profile = true
# A chat filter service: what players write in chat, on signs and in books is sent to it, and
# players who have text filtering on in their Microsoft account do not see what it takes out.
# The settings are vanilla's text-filtering-config, a JSON text, e.g.
# '{"apiServer":"https://filter.example.com","apiKey":"..."}' for version 0, or the settings of
# Microsoft's Player Safety Service for version 1. Empty: no filter.
text_filtering_config = ""
text_filtering_version = 0
# The world border can't reach further than this many blocks from 0 (vanilla max-world-size).
max_world_size = 29999984
# Show players' IP addresses in the log.
log_ips = true
# Let survival players float in the air; otherwise those who do for 4 seconds are kicked.
allow_flight = false
# Make a new world hardcore: the difficulty stays on hard and players who die come back as
# spectators. An existing world keeps the setting it was made with.
hardcore = false
# A resource pack Java players are offered when they join: its URL, its SHA-1 (so clients
# re-download it only when it changes), an optional UUID, whether players who decline are
# disconnected, and a prompt as a JSON text component, e.g. {"text":"Our textures"}.
resource_pack = ""
resource_pack_sha1 = ""
resource_pack_id = ""
require_resource_pack = false
resource_pack_prompt = ""
# A "Report Server Bug" link in the pause menu.
bug_report_link = ""
# Players see codeofconduct/<language>.txt (e.g. en_us.txt) when they join and must accept it.
enable_code_of_conduct = false
# Players (not operators) who send 10 chat messages or commands faster than these many
# seconds are kicked for spamming. 0 turns the check off.
chat_spam_threshold_seconds = 10
command_spam_threshold_seconds = 10
# Block updates one change may set off (redstone, falling sand...) before the rest are
# skipped. Below 0: no limit.
max_chained_neighbor_updates = 1000000
# How far entities are shown to players, in percent of each type's own range (10-1000).
entity_broadcast_range_percentage = 100
# How chunks are compressed in region files: "deflate", "lz4" (faster, bigger files) or
# "none". Chunks saved before are still read.
region_file_compression = "deflate"
# Wait until saved chunks are on the disk before the old ones are given up. (Without it, a
# machine that loses its power may lose chunks. A crash of the server costs none either way.)
sync_chunk_writes = true
# The management server: a JSON-RPC API over WebSocket (the same as vanilla's) that tools use
# to read and change the allowlist, bans, operators, settings and game rules, and to hear
# what happens on the server. Clients send "Authorization: Bearer <secret>".
management_server_enabled = false
management_server_host = "localhost"
# 0: any free port (the log says which).
management_server_port = 0
# 40 letters and digits. Left empty, one is made and written here.
management_server_secret = ""
# Browser origins allowed to connect, comma separated.
management_server_allowed_origins = ""
# TLS needs a PKCS12 keystore holding the certificate and its private key. The environment
# variable MINECRAFT_MANAGEMENT_TLS_KEYSTORE_PASSWORD wins over the password here.
management_server_tls_enabled = true
management_server_tls_keystore = ""
management_server_tls_keystore_password = ""
# Seconds between status notifications to management connections (0: none).
status_heartbeat_interval = 0

[java]
enabled = true
bind = "0.0.0.0:25565"
# Packets at least this many bytes are compressed. -1 disables compression (best on a LAN).
compression_threshold = 256
# Show the server in the multiplayer screen of Java players on the same network, where the
# game scans for LAN games (Flint announces itself there every 1.5 seconds, UDP 4445). Not
# while enable_status is off or allowed_connection_ids is set.
lan_visibility = true
# The oldest Java version whose players may join, with nothing installed. What their game does
# not know (new blocks, items and mobs) they see as the closest thing it has. Versions that
# Flint does not speak yet stay out: this Flint speaks 1.20 and later. "26.4.1" lets only the
# newest version in.
oldest_version = "1.20"
# Players of the newest version are told of the world at once when they join, not after three more
# trips there and back, so who is far away is in sooner. A proxy or bot that cannot take that
# is noticed when it fails to join, and is asked step by step from then on.
quick_join = true
# Where biomes meet high above the land is only told to players who get up there, and in far
# terrain only where grass, leaves or water take their colour from it: land where biomes meet
# is a tenth to a fifth smaller to send, and nobody sees a difference.
plain_high_air = true

[bedrock]
enabled = true
# Forward this port for both UDP and TCP: Bedrock 1.26.60+ connects over NetherNet (WebRTC),
# which first contacts the server over TCP (HTTP) on the same port, then plays over UDP.
bind = "0.0.0.0:19132"
compression_threshold = 256
# NetherNet, the only way Bedrock 1.26.60 and newer join servers. Older clients use RakNet,
# which always stays on.
nethernet = true
# Show the server in the LAN games list of Bedrock players on the same network (UDP 7551).
lan_visibility = true
# Split screen: the extra players of a console (up to three more) join on the first
# player's connection, each as a player of their own. In online mode each one's login must
# be signed by Minecraft's services and name the first player, as the game does since
# 1.26.60; a guest ("sign in as guest") plays as the first player's "Name(2)".
split_screen = true
# To try out: item displays (things that maps and plugins show in the air) by an entity of
# Flint's own. They glide smoothly and can be stretched any way, as on Java. Nobody has seen
# it on a real phone or console yet; without it they move in small steps where they never
# rest. Only for players who have a pack of Flint's (Java's look, or what plugins add).
display_entity = false
# The hulls of ships and airships, and whatever else of blocks plugins move, are drawn in whole
# pieces instead of block by block, so that a ship of 600 blocks is some 120 things to a console
# or a phone, which slows down else while it is in view. Only for players who have the pack with
# what plugins add.
whole_hulls = true
# To try out: a player's own game keeps the land it was sent, and who comes back to it is only
# sent what changed (Bedrock's "client blob cache"). Nobody has seen it with a real phone or
# console yet. Consoles that keep nothing are sent all land as ever.
client_cache = false
# Players who join are sent the land around them at once, not only when their game has asked for
# it: one trip there and back less. A game that cannot take that is noticed when it fails to
# join, and is asked step by step from then on.
quick_join = true
# Behind NAT, clients are told to use the address they connected to. Set the public IP
# here (comma-separated for several) if they reach the server some other way, like a proxy.
public_address = ""
# Optional HTTPS for signaling, so players are not asked to trust the server the first time:
# a certificate for the domain players type (PEM, full chain) and its private key. Consoles
# on other networks need it (docs/consoles.md). A renewed one is used without a restart.
tls_cert = ""
tls_key = ""

# Remote console (the Source RCON protocol vanilla uses). Stays off without a password.
[rcon]
enabled = false
bind = "0.0.0.0:25575"
password = ""

# Behind a proxy that makes one network out of several servers: Velocity for Java players, WaterdogPE
# for Bedrock players. Read docs/proxies.md first: a server behind a proxy believes what the proxy says
# of its players, so nobody else may be able to say it.
[proxy]
# The text of Velocity's file forwarding.secret, with player-info-forwarding-mode = "modern" in
# velocity.toml. Java players can then only join through Velocity. Empty: no Velocity.
velocity_secret = ""
# The addresses or networks WaterdogPE connects from, comma-separated ("10.0.0.5, 10.1.0.0/24"), with
# use_login_extras: true in its config.yml. Bedrock players can then only join from there.
# Empty: no WaterdogPE.
waterdog_addresses = ""
# Where the games of players behind Velocity reach this server's own Java port, to download the
# packs of plugins and looks ("play.example.org:25566"): Velocity passes no downloads on. Empty: only
# players on the same network as this server are offered those packs.
java_pack_address = ""

# Recordings: /replay start records what everybody does, /replay plays it back on Java and
# Bedrock alike (docs/replays.md). Nothing is recorded unless somebody starts it.
[replays]
folder = "replays"
# How far around each recorded player the land is kept, in chunks.
chunks = 8
# Record by itself as long as somebody is online, an hour a file. Old files of these are
# deleted after so many days, or when all of them take more room than this (0: never).
automatic = false
keep_days = 7
max_size_mb = 10240

# Plugins: drop Flint plugins (*.wasm) into the folder and they load at start-up, or with
# /plugins reload changed. They run on the server only and work for Java and Bedrock players alike.
# Flint works out which one starts first; /plugins says when something does not fit together,
# and /plugins check what a changed folder would do.
[plugins]
enabled = true
folder = "plugins"
# Memory each plugin may use, in MB.
max_memory_mb = 64
# A plugin call that runs longer than this many milliseconds is stopped and the plugin
# switched off.
timeout_ms = 1000
# A plugin that was stopped like that, ran out of memory or crashed starts again by itself, after
# 5 seconds, then 30, then 60. So often in ten minutes; then it stays off, and operators hear of
# it. 0: never.
restarts = 3
# Plugins can do long work (drawing a map, searching the world) on other cores while the game
# goes on. How many of these jobs run at once (0: half as many as the machine has cores), and
# how many seconds one may take. The game comes first when the machine is busy.
job_threads = 0
job_seconds = 60
# Plugins can add items of their own. Flint builds a resource pack from them for each
# edition and sends it to players as they join, so nobody installs anything. A player may
# decline the pack and still play (the items then show without their pictures); set this
# to true to make the pack a condition for joining.
require_pack = false
# Java clients download the pack from this server's own Java port (the address they
# joined with). If that cannot work for your setup (a proxy in front that only passes the
# game), host the file plugins/resource.packs/java.zip yourself and put its http(s) address here.
java_pack_url = ""
# Every plugin may keep a SQL database of its own (plugins/sqlite.databases/<id>.sqlite).
# How big one may grow, in MB.
database_max_mb = 256
# For whoever writes a plugin: when a file in the folder changes, start that plugin anew by
# itself, as /plugins reload changed does. (`flint --new-plugin my-plugin` makes a folder to write one in.)
watch = false
# /plugins get <address> installs a plugin from the network, /plugins updates and update look for
# newer versions of the ones you have. Nothing is ever got without somebody asking for it.
# "console": new plugins only from the console and RCON, newer versions operators of level 4 too.
# "operators": operators of level 4 may do both. "nobody": neither.
downloads = "console"

# Plugins have no network access unless you list, for a plugin's id, the hosts it may send
# web requests and open web sockets to ("*" as the id: every plugin). "host" allows the usual port only;
# "host:8080", "host:*" and "*.example.org" work too. A "*" pattern never reaches this
# machine or your local network: write such a host out in full to allow it. For anything but the
# web (a database) the port has to be there. "listen 8192" lets a plugin take calls on that port,
# from everyone who can reach this machine; "listen 127.0.0.1:8192" only from this machine.
[plugins.network]
# webhooks = ["discord.com", "api.example.org:8443"]
# votes = ["listen 8192"]

# Some plugins have a web site (a map of the world, a shop). It is shown only when you give it
# an address here, by the plugin's id. "0.0.0.0:8123" lets everyone in who can reach this
# machine on port 8123; "127.0.0.1:8123" only this machine (a web server in front that adds
# https, for example).
[plugins.web]
# maps = "0.0.0.0:8123"

# Device-aware tuning: Flint fits what each player is sent to their device and connection.
# Bedrock clients say what they run on (platform, model, memory, the view distance the
# device supports); for every player Flint also measures latency and how fast chunks are
# taken in. Nobody ever gets more than their client asks for or supports.
# false: everybody is always sent everything, whatever their device and connection. Players on
# a weak connection then see the world later and later, and may be disconnected.
[tuning]
enabled = true
# Keep adjusting while a player plays: a good connection gets more updates, a client or
# connection that can't keep up gets a smaller view distance, fewer updates for far-away
# mobs and fewer particles, and gets them back once it copes. false: connections don't
# count, only weak devices get less.
adaptive = true
# Optional limits for weak devices (under 2 GB of memory) and mid-range ones (most phones
# and tablets); 0 = no limit of their own, they get what their game asks for like
# everyone else. Strong devices (consoles, PCs, phones with 4 GB or more) and Java clients
# are only ever limited by view_distance.
low_view_distance = 0
mid_view_distance = 0
# Live adjustment never goes below this.
min_view_distance = 4

# Far terrain (worlds with vanilla terrain, overworld only). Near a player the world is
# real: full chunks, top to bottom, where everything ticks. Beyond real_distance chunks a
# player is sent "surface chunks" instead: what the chunk looks like from above (the real
# ground, water, surface blocks and trees, made straight from the seed, with plain stone
# underneath). They cost about a quarter of a real chunk to make, are never saved and never
# tick, so players can see much further for the same work. When a player comes near, the
# real chunk takes the surface chunk's place. Chunks that already exist are shown as they
# are. Works on Java and Bedrock without mods. false: real chunks only, out to view_distance.
[far_terrain]
enabled = true
# Chunks around each player that are real. "auto": simulation_distance, and never under 10.
real_distance = "auto"
# The most a player sees, surface chunks included. With far terrain on, this takes the
# place of view_distance: each player still gets what their own game asks for, up to
# this, and [tuning] still shortens it for a device that falls behind. 96 is the most
# there is: Bedrock on a PC goes that far, consoles to 16 to 36, Java to 32. "auto": the
# number view_distance has at the top of this file; if that is "auto" too, 96, or less
# where the machine is slow or has little memory.
view_distance = "auto"

# Land made ahead (the overworld of a world with vanilla terrain or a plugin's): while the
# server has little to do, it slowly makes the land around the spawn that nobody has been to
# yet, the nearest first, so that players find it ready. It stops at once when somebody needs
# land or the game gets busy, and goes on when it is quiet again, also with nobody online and
# after a restart. Plugins are not told of this land until a player comes there, so a map of
# the world only shows what was explored.
[idle_terrain]
enabled = false
# How far from the spawn, in blocks. The land needs room on the disk: 1000 blocks
# take about 150 MB, twice as far takes four times as much.
radius = 1000
# How much of one CPU core it may use, in percent.
cpu_percent = 20

# Fighting. Java and Bedrock Edition fight by different rules in Mojang's games. Flint
# runs one game for both, so everyone here fights by the same rules, whichever edition
# they play on.
[combat]
# Whose rules:
#   "java"    - Java Edition's: weapons recharge after a swing (a hit before that does
#               less), swords sweep, axes hit hard, critical hits need a recharged weapon.
#   "bedrock" - Bedrock Edition's: no recharge and no sweeping, swords are the strong
#               weapon, falling hits are always critical, hits lift players off the ground.
rules = "java"
# Single rules can be mixed; left out (commented), each follows `rules`.
# attack_cooldown = true
# sweep_attacks = true
# weapon_damage = "java"
# critical_hits = "java"
# knockback = "java"
# How far past a player's own reach an action still counts, to allow for lag. The values
# are Java Edition's: 3 blocks for hits on players and mobs (own reach 3 blocks, 5 in
# creative), 1 block for breaking, placing and using blocks (own reach 4.5 blocks, 5 in
# creative; a Bedrock client reaches 5, and 12 in creative).
entity_reach_buffer = 3.0
block_reach_buffer = 1.0
# Bedrock Edition has no meter for the attack cooldown. With the cooldown on, Bedrock players
# see Java's sword fill up (see [looks]). Without that pack, Flint draws dots: "actionbar"
# (above the hotbar) or "title" (under the crosshair). "off": neither the sword nor the dots.
bedrock_cooldown_indicator = "actionbar"
# What Bedrock players can put into the off hand (the shield slot of the inventory):
#   "bedrock" - what Bedrock Edition lets them: shields, totems, arrows, maps, fireworks.
#   "java"    - anything, as on Java Edition, by moving it into the slot in the inventory. Blocks
#               can be placed and items used from there, and the button that swaps the two hands
#               works (F on a keyboard; on a controller the left face button: X on an Xbox).
# "java" turns on "Off-hand Parity", which Mojang calls an experiment. The change takes a restart.
bedrock_offhand = "bedrock"

# Looks across editions: a small resource pack gives one edition's players the other's look,
# so that what they see fits the rules above. It is made on this server from Mojang's own
# pictures, which are downloaded once. Under Java's rules Bedrock players see Java's attack
# indicator (the sword that fills up), sweeping swords, the hearts and sparkles of strong and
# enchanted hits and more; under Bedrock's rules Java players get Bedrock's buttons, tooltips
# ("+7 Attack Damage") and water.
[looks]
# Whose look: "rules" (the edition whose rules [combat] plays by), "java", "bedrock" or "off".
style = "rules"
# Players have to take the pack to join. false: they may say no, and see the game as it was.
require_pack = true
# Where Bedrock players see the sword fill up: "crosshair" (under it), "hotbar" (beside it) or
# "auto" (under the crosshair, or beside the hotbar on touch controls without a crosshair).
attack_indicator = "auto"

# The built-in anti-cheat. It knows how the game moves players, how far they reach and how long
# digging takes, and undoes what no honest game does: a player who flies or runs too fast is put
# back, a hit through a wall does not count, a block dug too fast stays until its time has come.
# Nobody is kicked or banned for it unless you ask for that below.
[anticheat]
enabled = true
# What happens for each kind of thing: "correct" (undo it), "watch" (only write it to
# the log) or "off".
movement = "correct"
combat = "correct"
blocks = "correct"
# The most that happens to Bedrock players, whatever stands above: "watch" until real phones and
# consoles have played with it for a while, "correct" to treat them like Java players, or "off".
bedrock = "watch"
# Higher: players get away with more before anything happens (2 is twice as much).
tolerance = 1.0
# Tell operators in the chat what was undone, once a minute per player at most. The log always
# has it.
tell_operators = true
# Kick a player after this many corrections within a minute. 0: never.
kick_after = 0

# Live updates: put a new Flint binary in place of the running one and type `upgrade` on
# the console (or over RCON, or send SIGHUP / `systemctl reload`). The new version takes
# over the world and every connection; nobody is disconnected.
[upgrade]
# Update without being asked, a few seconds after the binary on disk changes.
watch = false
# The binary an update starts; empty: the file this server was started from.
binary = ""
# Plugins and data packs that come, go or change with an update may change what a game is told as
# it joins (its list of items, say). Java games are told again without leaving. A Bedrock game
# has to join again, which Flint has it do by itself: the player sees a loading screen and is
# back. false: such an update waits until those players have left.
bedrock_rejoin = true

# Backups of the world: `/backup now` takes one while everybody plays on, `/backup list` shows
# them and `/backup restore <number>` takes the world back to one (docs/backups.md). Each is a
# whole one, but only what has changed since the one before takes room.
[backup]
# Take one by itself this often while somebody plays, in minutes. 0: only when asked.
every_minutes = 0
# Of those taken by themselves, the last ones stay, and one of each of the last days and weeks.
# Backups somebody asked for stay until somebody deletes them.
keep_last = 24
keep_days = 7
keep_weeks = 4
# Where they go: a folder in this one for each world. Another disk is a good place.
folder = "backups"

# A history of who changed what: blocks, things in chests, animals, signs, what TNT and creepers
# blew up. `/history` looks at it, `/rollback` takes back what one player did or what happened in
# an area (docs/rollbacks.md).
[history]
enabled = false
# What is older goes. 0: nothing ever does.
keep_days = 30
# Where it is: a file in this folder for each world.
folder = "history"

# The server's live figures in the game: `/stats` puts them on the screen of whoever types it, on
# Java and on Bedrock, and takes them off again: ticks a second, how long ticks take, processor,
# memory, players, entities and chunks of the whole server.
[live_stats]
# Who may see them: "operators", "everyone" or "nobody".
who = "operators"
# true: they are on the screen of everybody who may see them as soon as they join.
on_join = false

# Skins across editions: Java and Bedrock players see each other's skins.
[skins]
# Bedrock players see Java players' skins and capes (downloaded from Mojang's texture server).
java_to_bedrock = true
# Java players see Bedrock players' skins. A Java client only shows skins that Mojang has
# signed, so a Bedrock skin has to be uploaded once to a signing service; the signed result
# is kept in the cache folder and reused. Skins with their own 3D model (character creator,
# marketplace) are flattened to a standard skin first.
bedrock_to_java = true
# The signing service is MineSkin (https://mineskin.org): make a free account there, create
# an API key at https://account.mineskin.org/keys and put it here. Without a key no Bedrock
# skin is uploaded anywhere.
mineskin_key = ""
# Without a signed skin of our own (no key, or MineSkin failed), ask Geyser's public API
# whether it has one for the player (it does when they have played on a Geyser server; it
# may be an older skin). This sends the player's Xbox id to api.geysermc.org.
geyser_lookup = true
# Offline mode only: look up each Java player's skin by name at Mojang, as they would have
# it on an online server.
offline_lookup = false
# Folder for downloaded and signed skins.
cache = "cache/skins"
"#;

/// A comma-separated list of ids (vanilla's trimming splitter); empty entries are dropped.
pub fn pack_list(s: &str) -> Vec<String> {
    s.split(',').map(str::trim).filter(|p| !p.is_empty()).map(String::from).collect()
}

/// A settings file without its remarks, passwords and keys, and without paths to files that hold some.
fn blank_secrets(text: &str) -> Result<String, String> {
    const SECRETS: [&[&str]; 9] = [&["rcon", "password"], &["proxy", "velocity_secret"], &["link", "secret"], &["management_server_secret"], &["management_server_tls_keystore"], &["management_server_tls_keystore_password"], &["skins", "mineskin_key"], &["text_filtering_config"], &["bedrock", "tls_key"]];
    let mut file: toml::Table = toml::from_str(text).map_err(|e| e.message().to_string())?;
    for path in SECRETS {
        let (key, tables) = path.split_last().expect("none is empty");
        let mut at = Some(&mut file);
        for t in tables {
            at = at.and_then(|f| f.get_mut(*t)).and_then(|v| v.as_table_mut());
        }
        at.map(|f| f.remove(*key));
    }
    // (Remarks go as well: somebody may have left an old password in one.)
    let mut out = toml_edit::DocumentMut::new();
    for (k, v) in &file {
        out.insert(k, item_of(v));
    }
    Ok(out.to_string())
}

fn item_of(v: &toml::Value) -> toml_edit::Item {
    use toml::Value as V;
    match v {
        V::Table(t) => {
            let mut out = toml_edit::Table::new();
            t.iter().for_each(|(k, v)| drop(out.insert(k, item_of(v))));
            toml_edit::Item::Table(out)
        }
        V::Array(a) => toml_edit::value(a.iter().filter_map(|v| item_of(v).into_value().ok()).collect::<toml_edit::Array>()),
        V::String(s) => toml_edit::value(s.as_str()),
        V::Integer(n) => toml_edit::value(*n),
        V::Float(n) => toml_edit::value(*n),
        V::Boolean(b) => toml_edit::value(*b),
        // (No setting is one.)
        V::Datetime(d) => toml_edit::value(d.to_string()),
    }
}

impl Config {
    pub fn gamemode_id(&self) -> u8 {
        GAMEMODES.iter().position(|n| n.eq_ignore_ascii_case(&self.gamemode)).unwrap_or(0) as u8
    }

    pub fn difficulty_id(&self) -> u8 {
        DIFFICULTIES.iter().position(|n| n.eq_ignore_ascii_case(&self.difficulty)).unwrap_or(1) as u8
    }

    /// Whether the settings hold a password or a key.
    pub fn holds_secrets(&self) -> bool {
        [&self.rcon.password, &self.proxy.velocity_secret, &self.link.secret, &self.management_server_secret, &self.management_server_tls_keystore_password, &self.skins.mineskin_key, &self.text_filtering_config].iter().any(|s| !s.is_empty())
    }

    /// The file these were read from, without passwords and keys: for a journal of the game.
    pub fn without_secrets(&self) -> Result<String, String> {
        let text = file::READ.get().map_or_else(|| Ok(String::new()), std::fs::read_to_string).map_err(|e| e.to_string())?;
        blank_secrets(&text)
    }

    /// What is about the machine and not about the world comes from `own`.
    pub fn its_own(&mut self, own: &Config) {
        self.link = own.link.clone();
        self.log = own.log.clone();
        self.console_editing = own.console_editing;
        self.worker_threads = own.worker_threads;
        self.generation_threads = own.generation_threads;
        (self.multi_core_ticking, self.tick_threads) = (own.multi_core_ticking, own.tick_threads);
    }

    /// What a settings file says.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut cfg = check::read(text)?;
        cfg.left = toml::from_str(text).map(|t| Left::of(&t)).unwrap_or_default();
        cfg.combat.rules()?;
        cfg.live_stats.who()?;
        cfg.anticheat.rules()?;
        cfg.looks.read(&cfg.combat)?;
        cfg.proxy.check()?;
        Ok(cfg)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        // (Not in tests: one test's folder would get what the commands of all the others save, and may be gone by then.)
        if cfg!(not(test)) {
            let _ = file::READ.set(path.to_path_buf());
        }
        match std::fs::read_to_string(path) {
            Ok(s) => {
                let mut cfg = Self::parse(&s).map_err(|e| format!("{}: {e}", path.display()))?;
                cfg.remarks.iter_mut().for_each(|r| *r = format!("{}: {r}", path.display()));
                Ok(cfg)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let theirs = path.with_file_name(vanilla::FILE);
                let Ok(bytes) = std::fs::read(&theirs) else {
                    let _ = std::fs::write(path, DEFAULT_FILE);
                    return Self::parse("");
                };
                let mut moved = vanilla::take_over(&bytes);
                if let Some((text, news)) = vanilla::behind_velocity(theirs.parent().unwrap_or(Path::new(".")), &moved.text) {
                    moved.text = text;
                    moved.news.push(news);
                }
                let mut cfg = Self::parse(&moved.text)?;
                (cfg.remarks, cfg.news) = (moved.remarks, moved.news);
                cfg.remarks.extend(vanilla::beside(theirs.parent().unwrap_or(Path::new("."))));
                if theirs.with_file_name("allowlist.json").exists() {
                    cfg.news.extend(vanilla::lists_of_bedrock(theirs.parent().unwrap_or(Path::new("."))));
                }
                if let Err(e) = vanilla::write(path, &theirs, &moved.text) {
                    cfg.remarks.push(format!("Could not write {}, so the settings are read from {} at every start: {e}", path.display(), vanilla::FILE));
                }
                Ok(cfg)
            }
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_lists_are_split_and_trimmed() {
        assert_eq!(pack_list("vanilla, file/extra ,,file/b.zip"), ["vanilla", "file/extra", "file/b.zip"]);
        assert!(pack_list("").is_empty());
    }

    /// Nothing secret goes into a journal, whatever is a secret some day (`holds_secrets`).
    #[test]
    fn a_journal_gets_no_secrets() {
        let text = "motd = \"Hi\" # the old password was oldsecret\nmanagement_server_secret = \"mgmtsecret\"\nmanagement_server_tls_keystore_password = \"keysecret\"\ntext_filtering_config = \"{secret}\"\nview_distance = 7\n[rcon]\nenabled = true\npassword = \"rconsecret\"\n[skins]\nmineskin_key = \"skinsecret\"\n[java]\nbind = \"0.0.0.0:1\"\n";
        assert!(Config::parse(text).unwrap().holds_secrets());
        let without = blank_secrets(text).unwrap();
        assert!(!without.contains("secret"), "{without}");
        let cfg = Config::parse(&without).unwrap();
        assert!(!cfg.holds_secrets());
        assert_eq!((cfg.motd.as_str(), cfg.view_distance, cfg.java.bind.as_str(), cfg.rcon.enabled), ("Hi", 7, "0.0.0.0:1", true));
    }

    /// The commented settings file written on first run must parse to the defaults.
    #[test]
    fn default_file_matches_the_defaults() {
        let parsed: Config = toml::from_str(DEFAULT_FILE).expect("DEFAULT_FILE parses");
        let d = Config::default();
        assert_eq!(parsed.initial_enabled_packs, d.initial_enabled_packs);
        assert_eq!(parsed.allowed_connection_ids, d.allowed_connection_ids);
        assert_eq!(parsed.max_tick_time, d.max_tick_time);
        assert_eq!(parsed.query_port, d.query_port);
        assert_eq!(parsed.rate_limit, d.rate_limit);
        assert_eq!(parsed.spawn_protection, d.spawn_protection);
        assert_eq!(parsed.management_server_host, d.management_server_host);
        assert_eq!(parsed.management_server_tls_enabled, d.management_server_tls_enabled);
        assert_eq!(parsed.generator_settings, d.generator_settings);
        assert_eq!(parsed.java.lan_visibility, d.java.lan_visibility);
        assert_eq!(parsed.idle_terrain, d.idle_terrain);
        assert_eq!(format!("{:?}", parsed.far_terrain), format!("{:?}", d.far_terrain));
    }

    /// Files from when whole hulls were to be tried out say `false`, because that was the default
    /// written there: nobody chose it.
    #[test]
    fn whole_hulls_are_on_unless_switched_off() {
        let read = |text: &str| Config::parse(text).unwrap();
        let old = read("[bedrock]\nhull_entity = false\n");
        assert!(old.bedrock.whole_hulls && old.remarks.is_empty());
        assert!(!read("[bedrock]\nwhole_hulls = false\n").bedrock.whole_hulls);
    }

    /// Far terrain is on by itself, and never shows more than the owner allows or runs less of
    /// the world than they ask for.
    #[test]
    fn far_terrain_keeps_to_the_other_distances() {
        let far = |text: &str| Config::parse(text).unwrap().far().map(|o| (o.real_distance, o.view_distance));
        assert_eq!((far(""), far(DEFAULT_FILE)), (Some((10, 96)), Some((10, 96))));
        assert_eq!(far("view_distance = 24"), Some((10, 24)));
        assert_eq!(far("view_distance = 10"), None);
        assert_eq!(far("view_distance = 10\n[far_terrain]\nview_distance = 48"), Some((10, 48)));
        assert_eq!(far("simulation_distance = 16"), Some((16, 96)));
        assert_eq!(far("simulation_distance = 4"), Some((10, 96)));
        assert_eq!(far("[far_terrain]\nreal_distance = 4\nview_distance = 16"), Some((4, 16)));
        assert_eq!(far("[far_terrain]\nreal_distance = 12\nview_distance = 12"), Some((12, 12)));
        assert_eq!(far("[far_terrain]\nenabled = false"), None);
        // A file from before it was on by itself.
        assert_eq!(far("[far_terrain]\nenabled = false\nreal_distance = 8\nview_distance = 96"), None);
        let cfg = Config::parse("view_distance = 10").unwrap();
        assert_eq!((cfg.max_view(), cfg.real_view()), (10, 10));
        assert!(Config::parse("[far_terrain]\nview_distance = \"far\"").is_err());
    }

    #[test]
    fn a_seed_may_be_a_number() {
        let read = |text: &str| toml::from_str::<Config>(text).map(|cfg| cfg.seed);
        for (text, seed) in [("seed = -4242", "-4242"), ("seed = \"4242\"", "4242"), ("seed = \"glacier\"", "glacier"), ("", "")] {
            assert_eq!(read(text).unwrap(), seed);
        }
        assert!(read("seed = true").is_err());
    }

    #[test]
    fn the_look_follows_the_rules_unless_told_otherwise() {
        use crate::looks::{Style, SwordPlace};
        let read = |text: &str| {
            let cfg: Config = toml::from_str(text).unwrap();
            cfg.looks.read(&cfg.combat)
        };
        assert_eq!(read(""), Ok((Some(Style::Java), SwordPlace::Auto)));
        assert_eq!(read(DEFAULT_FILE), read(""));
        assert_eq!(read("[combat]\nrules = \"Bedrock\"").unwrap().0, Some(Style::Bedrock));
        assert_eq!(read("[combat]\nrules = \"bedrock\"\n[looks]\nstyle = \"java\"\nattack_indicator = \"hotbar\""), Ok((Some(Style::Java), SwordPlace::Hotbar)));
        assert_eq!(read("[looks]\nstyle = \"off\"").unwrap().0, None);
        assert!(read("[looks]\nstyle = \"pocket\"").is_err() && read("[looks]\nattack_indicator = \"left\"").is_err());
    }

    #[test]
    fn anything_goes_into_the_off_hand_only_when_asked_for() {
        let read = |text: &str| toml::from_str::<Config>(text).unwrap().combat.rules().map(|r| r.any_offhand);
        for text in ["", DEFAULT_FILE, "[combat]\nrules = \"java\"", "[combat]\nbedrock_offhand = \"bedrock\""] {
            assert_eq!(read(text), Ok(false));
        }
        assert_eq!(read("[combat]\nrules = \"bedrock\"\nbedrock_offhand = \"Java\""), Ok(true));
        assert!(read("[combat]\nbedrock_offhand = \"any\"").is_err());
    }

    /// A mistake in what says whom to believe stops the start.
    #[test]
    fn the_proxy_section_is_read() {
        let read = |line: &str| Config::parse(&format!("[proxy]\n{line}")).map(|c| c.proxy);
        let none = Config::parse(DEFAULT_FILE).unwrap();
        assert!(!none.proxy.velocity() && none.proxy.waterdog_addresses.is_empty() && !none.holds_secrets());
        assert!(read("velocity_secret = \"x\"").unwrap().velocity() && Config::parse("[proxy]\nvelocity_secret = \"x\"").unwrap().holds_secrets());
        assert!(read("velocity_secret = \"x\\n\"").is_err());
        assert!(read("waterdog_addresses = \"10.0.0.5, 10.1.0.0/24\"").is_ok() && read("waterdog_addresses = \"everybody\"").is_err());
        let packs = |at: &str| read(&format!("java_pack_address = \"{at}\"")).map(|p| p.packs().unwrap());
        let at = |host: &str, port| Ok(Some((host.to_string(), port)));
        assert_eq!(packs(""), Ok(None));
        assert_eq!((packs("play.example.org:25566"), packs("play.example.org")), (at("play.example.org", 25566), at("play.example.org", 25565)));
        assert_eq!((packs("[2001:db8::1]:25566"), packs("[2001:db8::1]")), (at("2001:db8::1", 25566), at("2001:db8::1", 25565)));
        for bad in ["play.example.org:", "play.example.org:0", "http://play.example.org", ":25565"] {
            assert!(packs(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_live_stats_are_for_operators_unless_it_says_otherwise() {
        let read = |text: &str| Config::parse(text).map(|cfg| (cfg.live_stats.who().unwrap(), cfg.live_stats.on_join));
        assert_eq!((read(""), read(DEFAULT_FILE)), (Ok((StatsFor::Operators, false)), Ok((StatsFor::Operators, false))));
        assert_eq!(read("[live_stats]\nwho = \"Everyone\"\non_join = true"), Ok((StatsFor::Everyone, true)));
        assert!(read("[live_stats]\nwho = \"all\"").is_err_and(|e| e.contains("everyone")));
    }

    #[test]
    fn the_anticheat_section_is_read() {
        use crate::game::guard::{Act, Rules};
        let read = |text: &str| toml::from_str::<Config>(text).unwrap().anticheat.rules();
        let (none, file) = (read("").unwrap(), read(DEFAULT_FILE).unwrap());
        assert_eq!(format!("{none:?}"), format!("{file:?}"));
        assert_eq!(format!("{none:?}"), format!("{:?}", Rules::ON));
        assert!(!read("[anticheat]\nenabled = false").unwrap().any());
        assert_eq!(read("[anticheat]\nmovement = \"Watch\"").unwrap().movement, Act::Watch);
        assert!(read("[anticheat]\ncombat = \"ban\"").is_err() && read("[anticheat]\ntolerance = 0").is_err());
    }
}
