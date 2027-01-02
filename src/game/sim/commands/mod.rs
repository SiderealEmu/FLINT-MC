//! Running vanilla commands inside the simulation: who runs them (`Source`), feedback the
//! way vanilla's `CommandSourceStack` sends it, entity selection, and the commands
//! themselves (one file per group).

/// Feedback (`Sim::ok`) that is only worded where somebody hears it: the commands of functions
/// are silent, and packs run thousands of them a tick.
macro_rules! ok {
    ($sim:expr, $src:expr, $msg:expr, $all:expr) => {
        if !$src.silent {
            let msg = $msg;
            $sim.ok($src, msg, $all);
        }
    };
}

/// Whoever types on the console, where a player's id is asked for.
pub(super) const CONSOLE: i32 = i32::MIN;

pub(super) mod admin;
pub(super) mod advcmd;
mod stopwatch;
pub(in crate::game::sim) mod waypoint;
mod attrcmd;
mod basic;
mod bedrock_land;
mod bedrock_event;
pub(in crate::game::sim) mod bedrock_own;
pub(super) mod border;
pub(in crate::game::sim) mod bossbar;
pub(crate) mod board_told;
mod chain;
mod client_asks;
mod clock;
pub(in crate::game::sim) mod cmdblock;
pub(in crate::game::sim) mod structblock;
mod suggest;
mod compute;
pub(in crate::game::sim) mod data;
mod deaths;
mod hashorder;
mod entity;
mod entstate;
mod execute;
mod fillbiome;
pub(in crate::game::sim) mod forceload;
mod functions;
mod made;
pub(in crate::game::sim) mod gametest;
pub(super) mod itemcmd;
mod living;
pub(super) mod locate;
pub(super) mod management;
mod lootcmd;
mod lootworld;
#[cfg(test)]
mod modifier_tests;
mod mobcmd;
mod mobslots;
mod packcheck;
mod packdata;
pub(crate) mod packmeta;
pub(crate) mod packs;
mod packtags;
pub mod start_packs;
mod place;
pub(super) mod props;
pub(super) use props::face_step;
pub(in crate::game::sim) use suggest::quoted;
pub(super) mod predicate;
pub(super) mod profiling;
mod quick;
mod recipecmd;
mod respawn;
mod ride;
mod rules;
mod score_map;
pub(super) mod scoreboard;
mod scores;
mod share;
pub(in crate::game::sim) use crate::command::holder::{self, Holder, Holders};
pub(in crate::game::sim) use scoreboard::{Objective, Team};
pub(in crate::game::sim) use score_map::begins_with_sign;
pub(in crate::game::sim) use scores::{READ_ONLY, valid_criteria};
pub(super) mod select;
pub(in crate::game) use functions::template as macro_template;
pub(in crate::game) use lootworld::{copy_data, loot_float, loot_int};
pub(crate) use select::item_name;
pub(in crate::game) use select::{item_key, nbt_matches};
mod spectate;
pub(super) mod tick;
pub(in crate::game::sim) mod triggers;
mod visual;
mod roster;
pub(in crate::game::sim) mod whois;
pub(in crate::game::sim) mod world;

pub(super) use admin::Admin;

use super::*;
pub(in crate::game::sim) use entity::{KEEP_MOTION, KEEP_TURN, item_matches};
pub(in crate::game::sim) use forceload::Ticket;
#[cfg(test)]
pub(in crate::game::sim) use forceload::ForcedLevels;
use crate::command::args::{Arg, Coords, ParseCtx};
use crate::command::dispatch::{self, Custom, Pool, SharedPool, Stage, Step};
use crate::command::reader::{CResult, CmdError, jd, jf, t};
use crate::command::selector::Selector;
use crate::command::tree::{Tree, tree};
use crate::text::Text;

/// Where a command's feedback goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Origin {
    Player(i32),
    Console,
    Rcon,
    /// A function or the server itself: feedback is dropped.
    Quiet,
    /// `/debug function`: feedback goes to the trace file.
    Trace,
    /// The command block being run (`CmdState.block`): it keeps the last message.
    Block,
}

/// Vanilla `CommandSourceStack`: who runs the command, where and as what.
#[derive(Clone, Debug)]
pub(super) struct Source {
    pub origin: Origin,
    pub level: u8,
    /// The executing entity (`@s`), if any.
    pub entity: Option<i32>,
    pub pos: [f64; 3],
    /// Yaw then pitch, in degrees.
    pub rot: [f32; 2],
    /// `anchored eyes`: local coordinates start at the eyes.
    pub eyes: bool,
    pub silent: bool,
    /// Who hears how its commands end (`execute store` and who called).
    pub told: chain::Hearers,
    /// The dimension the command runs in (`execute in`).
    pub dim: crate::world::dim::Dim,
}

/// Settings the command system reads (vanilla `server.properties` keys).
#[derive(Clone, Debug)]
pub struct CmdSettings {
    pub op_permission_level: u8,
    pub function_permission_level: u8,
    pub broadcast_console_to_ops: bool,
    pub broadcast_rcon_to_ops: bool,
    pub white_list: bool,
    pub enforce_whitelist: bool,
    pub spawn_protection: i32,
    pub player_idle_timeout: i32,
    pub force_gamemode: bool,
    pub hardcore: bool,
    /// The world's difficulty was locked in the world options (level.dat).
    pub difficulty_locked: bool,
    pub online_mode: bool,
    /// Where Mojang's names are asked for (`[java] services_server`); empty: nowhere.
    pub services_server: String,
    /// Where players tell of mistakes (vanilla's `bug-report-link`); empty: nowhere.
    pub bug_report_link: String,
    /// Players may link their Java and Bedrock accounts to have one save (`game/links.rs`).
    pub cross_save: bool,
    pub log_ips: bool,
    /// Vanilla `pause-when-empty-seconds` (0: never pause).
    pub pause_when_empty_seconds: i32,
    /// Vanilla `max-world-size`: the world border's edges stay this close to 0.
    pub max_world_size: i32,
    /// Vanilla `allow-flight`: survival players may float without being kicked.
    pub allow_flight: bool,
    /// Vanilla `chat-spam-threshold-seconds` and `command-spam-threshold-seconds`.
    pub chat_spam_threshold_seconds: i32,
    pub command_spam_threshold_seconds: i32,
    /// Vanilla `initial-enabled-packs` and `initial-disabled-packs`: the enabled and disabled
    /// data pack lists of a world created by this start (None for an existing world).
    pub initial_packs: Option<(Vec<String>, Vec<String>)>,
    /// Vanilla `max-chained-neighbor-updates`: block updates one change may set off before
    /// the rest are skipped; below 0, no limit.
    pub max_chained_neighbor_updates: i32,
    /// Vanilla `entity-broadcast-range-percentage` (10-1000): how far entities are shown to
    /// players, as a share of each type's own range.
    pub entity_broadcast_range_percentage: i32,
    /// Vanilla's `--demo`: five days to play.
    pub demo: bool,
    /// The world is new and gets a chest near its spawn (`--bonusChest`).
    pub bonus_chest: bool,
}

impl Default for CmdSettings {
    fn default() -> Self {
        CmdSettings {
            op_permission_level: 4,
            function_permission_level: 2,
            broadcast_console_to_ops: true,
            broadcast_rcon_to_ops: true,
            white_list: false,
            enforce_whitelist: false,
            spawn_protection: 16,
            player_idle_timeout: 0,
            force_gamemode: false,
            hardcore: false,
            difficulty_locked: false,
            online_mode: true,
            services_server: String::new(),
            bug_report_link: String::new(),
            cross_save: true,
            log_ips: true,
            pause_when_empty_seconds: 60,
            max_world_size: border::ABSOLUTE_MAX,
            allow_flight: false,
            chat_spam_threshold_seconds: 10,
            command_spam_threshold_seconds: 10,
            initial_packs: None,
            max_chained_neighbor_updates: 1_000_000,
            entity_broadcast_range_percentage: 100,
            demo: false,
            bonus_chest: false,
        }
    }
}

/// The command system's part of the simulation.
pub(super) struct CmdState {
    pub admin: Admin,
    pub control: Arc<Control>,
    /// The view and simulation distances set since the start, as they were asked for.
    pub distances: Option<[i32; 2]>,
    /// The view distance of the two, if that was among what was set.
    pub view_set: Option<i32>,
    /// Feedback for the console or RCON command being run.
    pub out: Vec<String>,
    /// That command was typed on the console: its feedback goes to the log at once, so that it
    /// stands between what else the command tells there (`/say`), as in vanilla.
    pub typed: bool,
    /// Whether that command failed.
    pub failed: bool,
    /// A plugin runs that command quietly: whether it worked.
    pub asked: Option<bool>,
    /// How many `nbt` parts the text being resolved has had filled in so far.
    pub nbt_parts: u32,
    pub scores: scoreboard::Scoreboard,
    pub storage: data::Storage,
    /// Each online player's address (for `ban-ip <player>`).
    pub ips: HashMap<i32, std::net::IpAddr>,
    /// The world seed (`/seed`).
    pub seed: i64,
    pub bars: bossbar::Bars,
    pub borders: border::Borders,
    pub tick: tick::TickRate,
    /// Who has the server's figures before them (`/stats`).
    pub live: super::live_stats::LiveStats,
    /// Spectators looking through another entity (`/spectate`): player -> target.
    pub cameras: HashMap<i32, i32>,
    /// Structures that are being built bit by bit (`/structure load`).
    pub rising: Vec<bedrock_land::Rising>,
    /// Those of them whose clients do not know their target yet: they are told once they do.
    pub cameras_due: Vec<i32>,
    /// Data packs, functions, function tags and scheduled calls.
    pub fns: functions::Functions,
    /// Advancements and online players' progress.
    pub adv: advcmd::Advancements,
    /// `/stopwatch` timers.
    pub stopwatches: stopwatch::Stopwatches,
    /// Locator bar connections and `/waypoint` icons.
    pub waypoints: waypoint::Waypoints,
    /// The commands and functions that are running, and what waits behind them.
    pub chain: chain::Chain,
    /// Whom selectors mean, kept while they are asked again and again.
    pub rosters: roster::Rosters,
    /// `/debug`, `/perf`, `/jfr` and background replies (`/fetchprofile`).
    pub prof: profiling::Profiling,
    /// `/debug function` is tracing the chain that runs.
    pub trace: Option<Box<profiling::Tracer>>,
    /// `/test`: the GameTest runner, its ticking tests and the test blocks.
    pub gametest: gametest::GameTests,
    /// The signed messages in the command a player is running (`CommandSigningContext`);
    /// set before `player_command`.
    pub signed: crate::game::chat::SignedArgs,
    /// Commands that wait for Mojang to say who is meant.
    pub waiting: whois::Waiting,
    /// The player who typed that command.
    pub typist: Option<i32>,
    /// A command of RCON runs: vanilla does it as a task, and what a task hands to
    /// `server.execute` waits until it is over.
    pub task: bool,
    /// The entity dealing the next damage to a player when nothing is behind it
    /// (deaths.rs `note_direct`): read and cleared by `Sim::hurt`.
    pub damage_direct: Option<crate::text::Text>,
    /// The damage named and tamed mobs took (their death messages), by mob id.
    pub mob_combat: HashMap<i32, crate::game::combat_log::CombatLog>,
    /// Ticks in a row with nobody online (vanilla `MinecraftServer.emptyTicks`).
    pub empty_ticks: u32,
    /// Per-connection state vanilla keeps in the packet listener (idle timer, spam
    /// throttles, floating): props.rs.
    pub conns: HashMap<i32, props::ConnState>,
    /// The command block whose command is running (cmdblock.rs).
    pub block: Option<cmdblock::Run>,
    /// The plugin's command that is being done, and those that wait until no plugin is at work.
    pub given: Option<plugin_commands::Given>,
    pub for_plugins: std::collections::VecDeque<(Stage, Source)>,
}

/// What runs a command for one source.
pub(super) type Runner = fn(&mut Sim, &Args, &Source) -> CResult<i32>;

/// The command of a stage that ends one (`function`, `return` and `debug function` run in
/// chain.rs).
fn runner(name: &str) -> Runner {
    match name {
        "execute" => Sim::execute_final,
        "help" => Sim::cmd_help,
        "list" => Sim::cmd_list,
        "say" => Sim::cmd_say,
        "me" => Sim::cmd_me,
        "msg" | "tell" | "w" => Sim::cmd_msg,
        "teammsg" | "tm" => Sim::cmd_teammsg,
        "tellraw" => Sim::cmd_tellraw,
        "seed" => |s, _, src| s.cmd_seed(src),
        "version" => |s, _, src| s.cmd_version(src),
        "stop" => |s, _, src| s.cmd_stop(src),
        "save-all" => Sim::cmd_save_all,
        "save-off" => |s, _, src| s.cmd_save_toggle(src, false),
        "save-on" => |s, _, src| s.cmd_save_toggle(src, true),
        "setidletimeout" => Sim::cmd_setidletimeout,
        "random" => Sim::cmd_random,
        "title" => Sim::cmd_title,
        "playsound" => Sim::cmd_playsound,
        "stopsound" => Sim::cmd_stopsound,
        "transfer" => Sim::cmd_transfer,
        "op" => Sim::cmd_op,
        "deop" => Sim::cmd_deop,
        "kick" => Sim::cmd_kick,
        "ban" => Sim::cmd_ban,
        "ban-ip" => Sim::cmd_ban_ip,
        "banlist" => Sim::cmd_banlist,
        "pardon" => Sim::cmd_pardon,
        "pardon-ip" => Sim::cmd_pardon_ip,
        "whitelist" => Sim::cmd_whitelist,
        "gamerule" => Sim::cmd_gamerule,
        "difficulty" => Sim::cmd_difficulty,
        "gamemode" => Sim::cmd_gamemode,
        "defaultgamemode" => Sim::cmd_defaultgamemode,
        "teleport" | "tp" => Sim::cmd_teleport,
        "give" => Sim::cmd_give,
        "clear" => Sim::cmd_clear,
        "kill" => Sim::cmd_kill,
        "summon" => Sim::cmd_summon,
        "particle" => Sim::cmd_particle,
        "tick" => Sim::cmd_tick,
        "attribute" => Sim::cmd_attribute,
        "item" => Sim::cmd_item,
        "recipe" => Sim::cmd_recipe,
        "forceload" => Sim::cmd_forceload,
        "loot" => Sim::cmd_loot,
        "spectate" => Sim::cmd_spectate,
        "ride" => Sim::cmd_ride,
        "place" => Sim::cmd_place,
        "test" => Sim::cmd_test,
        "locate" => Sim::cmd_locate,
        "fillbiome" => Sim::cmd_fillbiome,
        "advancement" => Sim::cmd_advancement,
        "stopwatch" => Sim::cmd_stopwatch,
        "swing" => Sim::cmd_swing,
        "dialog" => Sim::cmd_dialog,
        "posteffect" => Sim::cmd_posteffect,
        "compute" => Sim::cmd_compute,
        "debug" => Sim::cmd_debug,
        "perf" => Sim::cmd_perf,
        "jfr" => Sim::cmd_jfr,
        "fetchprofile" => Sim::cmd_fetchprofile,
        "waypoint" => Sim::cmd_waypoint,
        "experience" | "xp" => Sim::cmd_experience,
        "effect" => Sim::cmd_effect,
        "tag" => Sim::cmd_tag,
        "setblock" => Sim::cmd_setblock,
        "fill" => Sim::cmd_fill,
        "clone" => Sim::cmd_clone,
        "setworldspawn" => Sim::cmd_setworldspawn,
        "worldborder" => Sim::cmd_worldborder,
        "time" => Sim::cmd_time,
        "weather" => Sim::cmd_weather,
        "damage" => Sim::cmd_damage,
        "enchant" => Sim::cmd_enchant,
        "rotate" => Sim::cmd_rotate,
        "spreadplayers" => Sim::cmd_spreadplayers,
        "spawnpoint" => Sim::cmd_spawnpoint,
        "schedule" => Sim::cmd_schedule,
        "reload" => Sim::cmd_reload,
        "datapack" => Sim::cmd_datapack,
        "data" => Sim::cmd_data,
        "scoreboard" => Sim::cmd_scoreboard,
        "team" => Sim::cmd_team,
        "trigger" => Sim::cmd_trigger,
        "bossbar" => Sim::cmd_bossbar,
        _ => |_, a, _| Err(CmdError::new(Text::plain(format!("/{} is not available on Flint yet", a.st.command())))),
    }
}

impl CmdState {
    pub fn new(dir: &std::path::Path, settings: CmdSettings, features: crate::game::features::Features, control: Arc<Control>) -> Self {
        let function_level = settings.function_permission_level;
        if let Some((enabled, disabled)) = &settings.initial_packs {
            packs::init_selection(dir, enabled, disabled);
        }
        let borders = border::Borders::load(dir, settings.max_world_size);
        Self::with(dir, Admin::load(dir, settings), functions::Functions::load(dir, function_level, features), borders, control)
    }

    /// That of a simulation which never runs a command (`Sim::helper`): it reads no files and
    /// writes none.
    pub fn blank(settings: CmdSettings, features: crate::game::features::Features) -> Self {
        // (No file has such a name anywhere.)
        let nowhere = std::path::Path::new("\0");
        let borders = border::Borders::load(nowhere, settings.max_world_size);
        Self::with(nowhere, Admin::blank(settings), functions::Functions::blank(nowhere, 0, features), borders, Arc::new(Control::default()))
    }

    fn with(dir: &std::path::Path, admin: Admin, fns: functions::Functions, borders: border::Borders, control: Arc<Control>) -> Self {
        CmdState {
            admin,
            control,
            distances: None,
            view_set: None,
            out: Vec::new(),
            typed: false,
            failed: false,
            asked: None,
            nbt_parts: 0,
            scores: scoreboard::Scoreboard::load(dir),
            storage: data::Storage::load(dir),
            ips: HashMap::new(),
            seed: read_seed(dir),
            bars: bossbar::Bars::load(dir),
            borders,
            tick: tick::TickRate::default(),
            live: Default::default(),
            cameras: HashMap::new(),
            rising: Vec::new(),
            cameras_due: Vec::new(),
            fns,
            adv: advcmd::Advancements::new(),
            stopwatches: stopwatch::Stopwatches::load(dir),
            waypoints: waypoint::Waypoints::default(),
            chain: chain::Chain::default(),
            rosters: Default::default(),
            prof: profiling::Profiling::default(),
            trace: None,
            gametest: gametest::GameTests::load(dir),
            signed: None,
            waiting: Default::default(),
            typist: None,
            task: false,
            damage_direct: None,
            mob_combat: HashMap::new(),
            empty_ticks: 0,
            conns: HashMap::new(),
            block: None,
            given: None,
            for_plugins: Default::default(),
        }
    }

    /// Write the scoreboard, command storage and boss bars if they changed.
    pub fn save(&mut self) {
        self.scores.save();
        self.storage.save();
        self.bars.save();
        self.borders.save();
        self.fns.save();
        self.stopwatches.save();
        self.gametest.save();
    }
}

/// The seed in `world_gen_settings.dat` (or an old level.dat's `WorldGenSettings`), else 0.
fn read_seed(dir: &std::path::Path) -> i64 {
    use crate::world::read_gzip_nbt;
    if let Ok(c) = read_gzip_nbt(&dir.join("data/minecraft/world_gen_settings.dat")) {
        if let Some(s) = c.compound("data").and_then(|d| d.long("seed")) {
            return s;
        }
    }
    read_gzip_nbt(&dir.join("level.dat")).ok().and_then(|c| c.compound("Data")?.compound("WorldGenSettings")?.long("seed")).unwrap_or(0)
}

/// A command's arguments for one source: the parsed stage and the tree to name them.
pub(super) struct Args<'a> {
    pub st: &'a Stage,
}

impl<'a> Args<'a> {
    pub fn get(&self, name: &str) -> Option<&'a Arg> {
        self.st.arg(name)
    }
    pub fn has(&self, name: &str) -> bool {
        self.st.has(name)
    }
    /// Node names, starting with the command's own name (`["gamemode", "creative"]`), also
    /// when the stage began at a redirect (`/xp add` gives `["experience", "add", ...]`).
    pub fn path(&self) -> &'a [&'static str] {
        &self.st.words
    }
    pub fn int(&self, name: &str) -> Option<i32> {
        match self.get(name)? {
            Arg::Int(v) | Arg::Time(v) => Some(*v),
            _ => None,
        }
    }
    pub fn float(&self, name: &str) -> Option<f32> {
        match self.get(name)? {
            Arg::Float(v) => Some(*v),
            _ => None,
        }
    }
    pub fn double(&self, name: &str) -> Option<f64> {
        match self.get(name)? {
            Arg::Double(v) => Some(*v),
            _ => None,
        }
    }
    pub fn bool(&self, name: &str) -> Option<bool> {
        match self.get(name)? {
            Arg::Bool(v) => Some(*v),
            _ => None,
        }
    }
    pub fn str(&self, name: &str) -> Option<&'a str> {
        match self.get(name)? {
            Arg::Str(s) | Arg::TagId(s) => Some(s),
            Arg::Id(s) => Some(s),
            _ => None,
        }
    }
    pub fn sel(&self, name: &str) -> Option<&'a Selector> {
        match self.get(name)? {
            Arg::Entity(s) | Arg::Profiles(s) => Some(s),
            _ => None,
        }
    }
    pub fn text(&self, name: &str) -> Option<&'a Text> {
        match self.get(name)? {
            Arg::Text(t) => Some(t),
            _ => None,
        }
    }
}

pub(super) fn gamemode_key(g: u8) -> &'static str {
    match g {
        1 => "creative",
        2 => "adventure",
        3 => "spectator",
        _ => "survival",
    }
}

pub(super) fn gamemode_text(g: u8) -> Text {
    Text::key(&format!("gameMode.{}", gamemode_key(g)))
}

/// Vanilla `Mth.wrapDegrees`.
pub(super) fn wrap_degrees(d: f32) -> f32 {
    let mut d = d % 360.0;
    if d >= 180.0 {
        d -= 360.0;
    }
    if d < -180.0 {
        d += 360.0;
    }
    d
}

impl Sim {
    // ---------- sources ----------

    /// The permission level of a player (op level, or 0), or of whoever types on the console.
    pub(super) fn level_of(&self, id: i32) -> u8 {
        if id == CONSOLE {
            return 4;
        }
        self.players.get(&id).map(|p| self.cmd.admin.level(p.snap.uuid, &p.snap.name)).unwrap_or(0)
    }

    pub(super) fn player_source(&self, id: i32) -> Option<Source> {
        let p = self.players.get(&id)?;
        Some(Source {
            origin: Origin::Player(id),
            level: self.cmd.admin.level(p.snap.uuid, &p.snap.name),
            entity: Some(id),
            pos: [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z],
            rot: [p.snap.pos.yaw, p.snap.pos.pitch],
            eyes: false,
            silent: false,
            told: Default::default(),
            dim: p.snap.dim,
        })
    }

    pub(super) fn server_source(&self, origin: Origin) -> Source {
        let at = self.world.spawn_point();
        // (RCON's commands run in the overworld, also if players come to another dimension.)
        let dim = if matches!(origin, Origin::Rcon) { Dim::Overworld } else { at.dim };
        Source { origin, level: 4, entity: None, pos: at.pos.map(f64::from), rot: [0.0, 0.0], eyes: false, silent: false, told: Default::default(), dim }
    }

    // ---------- running ----------

    /// A player typed a command.
    pub(super) fn player_command(&mut self, id: i32, line: &str) {
        if let Some(p) = self.players.get(&id) {
            log::info!("{} issued server command: /{}", p.snap.name, self.config_unseen(line));
        }
        if !self.is_done_elsewhere(id, line) {
            self.logged_command(id, line);
        }
    }

    /// The same of a command the log has already: one that had to wait until a plugin was through.
    pub(super) fn logged_command(&mut self, id: i32, line: &str) {
        // Only for this command, not for ones that plugins run on the way.
        let signed = self.cmd.signed.take();
        let Some(src) = self.player_source(id) else { return };
        if !self.plugin_player_command(id, line) {
            return;
        }
        if self.try_plugin_command(Some(id), line) || self.try_cross_save(Origin::Player(id), line) || self.try_backup(Origin::Player(id), line) || self.try_history(Origin::Player(id), line) || self.try_source(Origin::Player(id), line) || self.try_live_stats(Origin::Player(id), line) || self.try_replays(Origin::Player(id), line) || self.try_own_of_bedrock(Origin::Player(id), line) {
            return;
        }
        if self.try_progress_screen(id, line) {
            return;
        }
        self.settle_tickets();
        (self.cmd.signed, self.cmd.typist) = (signed, Some(id));
        self.own_chain(|s| s.run_command(src, line));
        (self.cmd.signed, self.cmd.typist) = (None, None);
    }

    /// The console or RCON ran a command: returns the feedback lines.
    pub(super) fn console_command(&mut self, line: &str, rcon: bool) -> Vec<String> {
        let mut src = self.server_source(if rcon { Origin::Rcon } else { Origin::Console });
        if self.cmd.asked.is_some() {
            src.told = chain::asked();
        }
        self.cmd.out.clear();
        self.cmd.failed = false;
        if !self.plugin_console_command(line, rcon) {
            return Vec::new();
        }
        if self.is_done_elsewhere(CONSOLE, line) {
            return Vec::new();
        }
        if self.try_plugin_command(None, line) || self.try_cross_save(src.origin, line) || self.try_backup(src.origin, line) || self.try_history(src.origin, line) || self.try_source(src.origin, line) || self.try_live_stats(src.origin, line) || self.try_replays(src.origin, line) || self.try_own_of_bedrock(src.origin, line) {
            self.cmd.asked = self.cmd.asked.map(|_| !self.cmd.failed);
            return std::mem::take(&mut self.cmd.out);
        }
        self.settle_tickets();
        // (`RconConsoleSource`: a task of the server's. What it hands to `server.execute` comes after it.)
        self.cmd.task = rcon;
        self.own_chain(|s| s.run_command(src, line));
        if std::mem::take(&mut self.cmd.task) {
            Dim::all().for_each(|d| if let Some(p) = self.poi_of(d) { p.apply_changes() });
        }
        std::mem::take(&mut self.cmd.out)
    }

    /// Parse and run one command line (a leading `/` is allowed).
    pub(super) fn run_command(&mut self, src: Source, line: &str) {
        let line = line.strip_prefix('/').unwrap_or(line);
        let own = self.reading_tree(&src);
        let tree = own.as_deref().unwrap_or_else(|| tree());
        let ctx = ParseCtx::new(src.level).with_selectors(self.may_select(&src)).with_games_own(self.may_ask_the_game(&src));
        match dispatch::parse(tree, line, &ctx) {
            Err(e) => {
                for l in dispatch::error_lines(&e, line) {
                    self.fail(&src, l);
                }
            }
            Ok(stages) => self.chain_command(functions::Line::new(line, stages), src),
        }
    }

    // ---------- feedback ----------

    /// Send a line to wherever this origin's feedback goes.
    pub(super) fn send_to(&mut self, origin: Origin, msg: Text) {
        match origin {
            Origin::Player(id) => {
                self.tell_one(id, Arc::new(Event::Message { text: Arc::new(msg), overlay: false }));
            }
            Origin::Console if self.cmd.typed && self.cmd.asked.is_none() => log::info!("{}", msg.to_plain()),
            Origin::Console | Origin::Rcon => self.cmd.out.push(msg.to_plain()),
            Origin::Quiet => {}
            Origin::Trace => {
                if let Some(tr) = self.cmd.trace.as_mut() {
                    tr.message(&msg.to_plain());
                }
            }
            Origin::Block => self.cb_message(msg),
        }
    }

    /// Vanilla `sendSystemMessage`: feedback that ignores `send_command_feedback`.
    pub(super) fn tell(&mut self, src: &Source, msg: Text) {
        if !src.silent {
            self.send_to(src.origin, msg);
        }
    }

    /// Vanilla `sendSuccess`: feedback to the source (players only with
    /// `send_command_feedback`), and with `broadcast` to the other operators and the log.
    pub(super) fn ok(&mut self, src: &Source, msg: Text, broadcast: bool) {
        if src.silent {
            return;
        }
        let feedback = self.rules.bool("send_command_feedback");
        let accepts = match src.origin {
            Origin::Player(_) => feedback,
            Origin::Console | Origin::Rcon | Origin::Trace => true,
            Origin::Quiet => false,
            Origin::Block => feedback && self.cb_tracks(),
        };
        let inform = match src.origin {
            Origin::Player(_) => true,
            Origin::Console => self.cmd.asked.is_none() && self.cmd.admin.settings.broadcast_console_to_ops,
            Origin::Rcon => self.cmd.admin.settings.broadcast_rcon_to_ops,
            Origin::Quiet | Origin::Trace => false,
            Origin::Block => self.cb_tracks() && self.rules.bool("command_block_output"),
        };
        if broadcast && inform {
            let name = self.source_name(src);
            let line = Text::tr("chat.type.admin", vec![name, msg.clone()]).color("gray").italic();
            if feedback {
                let me = match src.origin {
                    Origin::Player(id) => Some(id),
                    _ => None,
                };
                let ops: Vec<i32> = self.players.all().filter(|p| Some(p.snap.id) != me && self.cmd.admin.is_op(p.snap.uuid, &p.snap.name)).map(|p| p.snap.id).collect();
                let line = Arc::new(line.clone());
                for id in ops {
                    if let Some(p) = self.players.get(&id) {
                        p.send(Event::Message { text: line.clone(), overlay: false });
                    }
                }
            }
            if src.origin != Origin::Console && self.rules.bool("log_admin_commands") {
                // `MinecraftServer.sendSystemMessage`.
                log::info!("System chat: {}", line.to_plain());
            }
        }
        if accepts {
            self.ask_went(src);
            self.send_to(src.origin, msg);
        }
    }

    /// Something a plugin wants to know the end of worked (`run_quietly`).
    pub(super) fn ask_went(&mut self, src: &Source) {
        if let (Origin::Console, Some(worked)) = (src.origin, self.cmd.asked.as_mut()) {
            *worked = true;
        }
    }

    /// Whether nobody hears what a command with this source answers, and no `/debug function`
    /// writes it down.
    pub(super) fn unheard(&self, src: &Source) -> bool {
        src.silent && self.cmd.trace.is_none()
    }

    /// Vanilla `sendFailure`: the message in red.
    pub(super) fn fail(&mut self, src: &Source, msg: Text) {
        if !src.silent {
            self.cmd.failed |= src.origin == Origin::Console;
            self.send_to(src.origin, Text::empty().append(msg).color("red"));
        }
    }

    /// How the source is named in admin broadcasts and /say.
    pub(super) fn source_name(&self, src: &Source) -> Text {
        match src.entity {
            Some(id) => self.display_name(id),
            None => match src.origin {
                Origin::Rcon => Text::plain("Rcon"),
                // (On another machine.)
                Origin::Player(CONSOLE) => Text::plain("Server"),
                Origin::Player(id) => Text::plain(self.other(id).map_or("Somebody".into(), |p| p.name.to_string())),
                Origin::Block => self.cb_name(),
                _ => Text::plain("Server"),
            },
        }
    }

    /// A message to every player and the log (vanilla `broadcastSystemMessage`).
    /// A system message to everyone (`broadcastSystemMessage`), logged as vanilla does.
    pub(super) fn broadcast_message(&mut self, msg: Text) {
        log::info!("System chat: {}", msg.to_plain());
        self.broadcast(Event::Message { text: Arc::new(msg), overlay: false });
    }

    /// `broadcast_message` that leaves one player out.
    pub(super) fn message_except(&mut self, except: Option<i32>, msg: Text) {
        log::info!("System chat: {}", msg.to_plain());
        let ev = Arc::new(Event::Message { text: Arc::new(msg), overlay: false });
        self.players.overhear_all(&ev);
        for p in self.players.all().filter(|p| Some(p.snap.id) != except) {
            let _ = p.tx.send(ev.clone());
        }
        self.tell_machines(&ev);
    }

    /// `PlayerList.broadcastChatMessage`: a chat message from a command (`/say`, `/me`), at once.
    pub(super) fn broadcast_chat(&mut self, line: crate::game::chat::Line) {
        line.log();
        self.broadcast(Event::ChatLine(Arc::new(line)));
    }

    /// A player's chat message (`handleChat`): a player chat packet to every Java player.
    /// `msg` is what plugins made of it; a signed message keeps what was signed next to it.
    /// `format`: the line it stands in, if a plugin has one.
    pub(in crate::game::sim) fn player_chat(&mut self, id: i32, msg: String, format: Option<String>, signed: Option<Box<crate::game::chat::Signed>>) {
        use crate::game::chat;
        let Some(uuid) = self.players.get(&id).map(|p| p.snap.uuid) else { return };
        let mut line = chat::Line::new(chat::Kind::Chat, self.display_name(id), None, Text::plain(msg.clone()));
        line.format = format;
        line.player = Some(match signed {
            Some(s) if s.signature.is_some() => *s,
            _ => chat::Signed::unsigned(uuid, msg, crate::java::signed::now_ms()),
        });
        if self.s.text_filter.is_some() {
            return self.hold_chat(id, Some(id), true, vec![(None, line)]);
        }
        line.log();
        self.broadcast(Event::ChatLine(Arc::new(line)));
    }

    /// Command-side work each tick: the world borders.
    pub(in crate::game::sim) fn tick_commands(&mut self) {
        self.tick_borders();
        self.adjust_world_spawn();
    }

    /// Tell a player's connection which commands it may use (join, /op, /deop).
    pub(super) fn send_commands(&mut self, id: i32) {
        // Plugin commands a player's permissions allow or forbid change their tree.
        let tree = self.command_tree_for(id);
        let lists = self.command_lists(id, None);
        self.cmd.conns.entry(id).or_default().lists = lists.clone();
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Commands { level: self.cmd.admin.level(p.snap.uuid, &p.snap.name), tree, lists });
        }
        self.tell_server_menu(id);
    }

    // ---------- arguments ----------

    /// A position argument for this source (world or local coordinates).
    pub(super) fn arg_pos(&self, a: &Args, name: &str, src: &Source) -> CResult<[f64; 3]> {
        match a.get(name) {
            Some(Arg::Pos(c)) => Ok(self.resolve_pos(c, src)),
            _ => Err(CmdError::key("argument.pos.missing.double")),
        }
    }

    pub(super) fn resolve_pos(&self, c: &Coords, src: &Source) -> [f64; 3] {
        match c {
            Coords::World([x, y, z]) => [x.resolve(src.pos[0]), y.resolve(src.pos[1]), z.resolve(src.pos[2])],
            Coords::Flat([l, f]) => {
                // `LocalCoordinates.XZ`: along the ground, whatever the pitch.
                use crate::world::worldgen::mth;
                let base = if src.eyes { self.eye_pos(src) } else { src.pos };
                let turn = ((src.rot[0] + 90.0) * 0.017453292) as f64;
                let (x, z) = (mth::cos(turn) as f64, mth::sin(turn) as f64);
                [base[0] + x * f + z * l, base[1], base[2] + z * f - x * l]
            }
            Coords::Local([l, u, f]) => {
                // Vanilla LocalCoordinates.getPosition.
                let base = if src.eyes { self.eye_pos(src) } else { src.pos };
                let (yaw, pitch) = (src.rot[0], src.rot[1]);
                // Vanilla's sine table (`Mth.sin`), so right angles give exact axes.
                use crate::world::worldgen::mth;
                const RAD: f32 = 0.017453292;
                let f1 = mth::cos(((yaw + 90.0) * RAD) as f64);
                let f2 = mth::sin(((yaw + 90.0) * RAD) as f64);
                let f3 = mth::cos((-pitch * RAD) as f64);
                let f4 = mth::sin((-pitch * RAD) as f64);
                let f5 = mth::cos(((-pitch + 90.0) * RAD) as f64);
                let f6 = mth::sin(((-pitch + 90.0) * RAD) as f64);
                let fwd = [(f1 * f3) as f64, f4 as f64, (f2 * f3) as f64];
                let up = [(f1 * f5) as f64, f6 as f64, (f2 * f5) as f64];
                let left = [fwd[1] * up[2] - fwd[2] * up[1], fwd[2] * up[0] - fwd[0] * up[2], fwd[0] * up[1] - fwd[1] * up[0]];
                let left = [-left[0], -left[1], -left[2]];
                [
                    base[0] + fwd[0] * f + up[0] * u + left[0] * l,
                    base[1] + fwd[1] * f + up[1] * u + left[1] * l,
                    base[2] + fwd[2] * f + up[2] * u + left[2] * l,
                ]
            }
        }
    }

    /// The source's eye position (its entity's eyes, or its position).
    fn eye_pos(&self, src: &Source) -> [f64; 3] {
        let h = src.entity.and_then(|id| self.ent_anywhere(id)).map(|e| e.eye).unwrap_or(0.0);
        [src.pos[0], src.pos[1] + h, src.pos[2]]
    }

    /// A block position argument, wherever it is (`BlockPosArgument.getBlockPos`).
    pub(super) fn arg_block_pos(&self, a: &Args, name: &str, src: &Source) -> CResult<[i32; 3]> {
        Ok(self.arg_pos(a, name, src)?.map(|v| v.floor() as i32))
    }

    /// One where something can be summoned or someone can appear (`getSpawnablePos`).
    pub(super) fn arg_spawnable_pos(&self, a: &Args, name: &str, src: &Source) -> CResult<[i32; 3]> {
        let b = self.arg_block_pos(a, name, src)?;
        if living::spawnable(b) { Ok(b) } else { Err(CmdError::key("argument.pos.outofbounds")) }
    }

    /// A block position argument that must be loaded (setblock, fill...).
    pub(super) fn arg_loaded_pos(&self, a: &Args, name: &str, src: &Source) -> CResult<[i32; 3]> {
        // Vanilla `getLoadedBlockPos`: `hasChunkAt` (the chunk column only) first, then
        // `isInWorldBounds` (build height, and -30M <= x, z < 30M).
        let p = self.arg_pos(a, name, src)?;
        let b = p.map(crate::world::worldgen::mth::floor);
        if !self.chunk_there(ChunkPos::of_block(b[0], b[2])) {
            return Err(CmdError::key("argument.pos.unloaded"));
        }
        let horizontal = |v: i32| (-30_000_000..30_000_000).contains(&v);
        if !self.dim().contains_y(b[1]) || !horizontal(b[0]) || !horizontal(b[2]) {
            return Err(CmdError::key("argument.pos.outofworld"));
        }
        Ok(b)
    }

    /// A `vec2` argument (x, z) against the source's position.
    pub(super) fn arg_vec2(&self, a: &Args, name: &str, src: &Source) -> CResult<[f64; 2]> {
        let [x, _, z] = self.arg_pos(a, name, src)?;
        Ok([x, z])
    }

    /// A rotation argument (yaw, pitch) for this source.
    pub(super) fn arg_rot(&self, a: &Args, name: &str, src: &Source) -> Option<[f32; 2]> {
        match a.get(name)? {
            Arg::Rotation([y, p]) => Some([y.resolve(src.rot[0] as f64) as f32, p.resolve(src.rot[1] as f64) as f32]),
            _ => None,
        }
    }

    /// A message argument: its text, with selectors replaced by entity names (players with
    /// level 2 only).
    pub(super) fn arg_message(&mut self, a: &Args, name: &str, src: &Source) -> CResult<Text> {
        use crate::command::args::MessagePart;
        let Some(Arg::Message(parts)) = a.get(name) else { return Ok(Text::empty()) };
        // `MessageArgument.Message.toComponent`: the text before the first selector, with
        // the rest after it; without selectors, the text itself.
        let mut out = match parts.first() {
            Some(MessagePart::Text(s)) => Text::plain(s.clone()),
            _ => Text::empty(),
        };
        for (i, p) in parts.iter().enumerate() {
            match p {
                MessagePart::Text(s) if i > 0 => out = out.append(Text::plain(s.clone())),
                MessagePart::Text(_) => {}
                MessagePart::Selector(sel) => {
                    let ids = self.select(sel, src)?;
                    let names: Vec<Text> = ids.iter().map(|&id| self.in_ent_level(id, |s| s.display_name(id))).collect();
                    out = out.append(Text::list(names));
                }
            }
        }
        Ok(out)
    }

    /// A message argument that goes out as chat (`MessageArgument.resolveChatMessage`): its
    /// text, and the player's own words when their client sent them signed.
    pub(super) fn arg_chat(&mut self, a: &Args, name: &str, src: &Source) -> CResult<(Text, Option<crate::game::chat::Signed>)> {
        let text = self.arg_message(a, name, src)?;
        let signed = self.cmd.signed.as_ref().and_then(|s| s.iter().find(|(n, _)| **n == *name)).map(|(_, s)| s.clone());
        Ok((text, signed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wraps_degrees() {
        assert_eq!(wrap_degrees(190.0), -170.0);
        assert_eq!(wrap_degrees(-190.0), 170.0);
        assert_eq!(wrap_degrees(540.0), -180.0);
    }
}
