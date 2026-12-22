//! Running vanilla commands inside the simulation: who runs them (`Source`), feedback the
//! way vanilla's `CommandSourceStack` sends it, entity selection, and the commands
//! themselves (one file per group).

pub(super) mod admin;
mod advcmd;
mod stopwatch;
pub(in crate::game::sim) mod waypoint;
mod attrcmd;
mod basic;
mod border;
mod bossbar;
mod clock;
pub(in crate::game::sim) mod cmdblock;
pub(in crate::game::sim) mod structblock;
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
pub(in crate::game::sim) mod gametest;
pub(super) mod itemcmd;
mod living;
mod locate;
mod management;
mod lootcmd;
mod lootworld;
#[cfg(test)]
mod modifier_tests;
mod mobcmd;
mod mobslots;
mod packcheck;
mod packs;
mod packtags;
pub mod start_packs;
mod place;
mod props;
pub(super) use props::face_step;
pub(super) mod predicate;
pub(super) mod profiling;
mod recipecmd;
mod respawn;
mod ride;
mod rules;
mod scoreboard;
mod scores;
pub(in crate::game::sim) use scoreboard::{Objective, Team};
pub(in crate::game::sim) use scores::{READ_ONLY, valid_criteria};
mod select;
pub(in crate::game::sim) use select::mob_name;
pub(in crate::game) use functions::template as macro_template;
pub(in crate::game) use lootworld::{copy_data, loot_float, loot_int};
pub(in crate::game) use select::{item_key, item_name, nbt_matches};
mod spectate;
mod tick;
pub(in crate::game::sim) mod triggers;
mod visual;
pub(in crate::game::sim) mod world;

pub(super) use admin::Admin;

use super::*;
pub(in crate::game::sim) use entity::{KEEP_MOTION, KEEP_TURN};
pub(in crate::game::sim) use forceload::Ticket;
#[cfg(test)]
pub(in crate::game::sim) use forceload::ForcedLevels;
use crate::command::args::{Arg, Coords, ParseCtx};
use crate::command::dispatch::{self, Stage};
use crate::command::reader::{CResult, CmdError, jd, jf, t};
use crate::command::selector::Selector;
use crate::command::tree::{ROOT, Tree, tree};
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
    /// Where `execute store` puts each result.
    pub stores: Vec<execute::Store>,
    /// Ran under `execute` with more than one branch: failures are not reported.
    pub forked: bool,
    /// Under `return run`: the command's result ends the function.
    pub returning: bool,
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
    pub online_mode: bool,
    pub log_ips: bool,
    pub accepts_transfers: bool,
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
            online_mode: true,
            log_ips: true,
            accepts_transfers: false,
            pause_when_empty_seconds: 60,
            max_world_size: border::ABSOLUTE_MAX,
            allow_flight: false,
            chat_spam_threshold_seconds: 10,
            command_spam_threshold_seconds: 10,
            initial_packs: None,
            max_chained_neighbor_updates: 1_000_000,
            entity_broadcast_range_percentage: 100,
        }
    }
}

/// The command system's part of the simulation.
pub(super) struct CmdState {
    pub admin: Admin,
    pub control: Arc<Control>,
    /// The view and simulation distances set since the start, as they were asked for.
    pub distances: Option<[i32; 2]>,
    /// Feedback for the console or RCON command being run.
    pub out: Vec<String>,
    /// Commands run so far in this tick (vanilla's `max_command_sequence_length`).
    pub forks: usize,
    pub scores: scoreboard::Scoreboard,
    pub storage: data::Storage,
    /// Each online player's address (for `ban-ip <player>`).
    pub ips: HashMap<i32, std::net::IpAddr>,
    /// The world seed (`/seed`).
    pub seed: i64,
    pub bars: bossbar::Bars,
    pub borders: border::Borders,
    pub tick: tick::TickRate,
    /// Spectators looking through another entity (`/spectate`): player -> target.
    pub cameras: HashMap<i32, i32>,
    /// Force-loaded chunks (`/forceload`).
    pub forced: forceload::ForcedLevels,
    /// Data packs, functions, function tags and scheduled calls.
    pub fns: functions::Functions,
    /// Advancements and online players' progress.
    pub adv: advcmd::Advancements,
    /// `/stopwatch` timers.
    pub stopwatches: stopwatch::Stopwatches,
    /// Locator bar connections and `/waypoint` icons.
    pub waypoints: waypoint::Waypoints,
    /// Commands the current call chain may still run (`max_command_sequence_length`).
    pub quota: i64,
    /// The chain ran out of commands: stop everything.
    pub aborted: bool,
    /// Set by `return`: (success, value) for the innermost function.
    pub ret: Option<(bool, i32)>,
    /// The last command had no result (a function without `return`): store nothing.
    pub no_result: bool,
    /// The last command failed without a message (`return fail`).
    pub silent_fail: bool,
    /// `/debug`, `/perf`, `/jfr` and background replies (`/fetchprofile`).
    pub prof: profiling::Profiling,
    /// `/debug function` is tracing: the trace, how deep in functions we are, and the
    /// function line being run.
    pub trace: Option<profiling::Tracer>,
    pub depth: i32,
    pub trace_line: Option<Arc<str>>,
    /// `/test`: the GameTest runner, its ticking tests and the test blocks.
    pub gametest: gametest::GameTests,
    /// `/say` and `/me` messages waiting for the end of the command or tick.
    pub pending_chat: Vec<crate::game::chat::Line>,
    /// The signed messages in the command a player is running (`CommandSigningContext`);
    /// set before `player_command`.
    pub signed: crate::game::chat::SignedArgs,
    /// The player who typed that command.
    pub typist: Option<i32>,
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
    /// Mobs taken out of the world to be saved (a chunk unloading, a mount leaving with its
    /// rider), until the sweep of removed mobs has seen them: they keep their scores.
    pub saved_away: std::collections::HashSet<i32>,
}

impl CmdState {
    pub fn new(dir: &std::path::Path, settings: CmdSettings, features: crate::game::features::Features, control: Arc<Control>) -> Self {
        let function_level = settings.function_permission_level;
        let borders = border::Borders::load(dir, settings.max_world_size);
        if let Some((enabled, disabled)) = &settings.initial_packs {
            packs::init_selection(dir, enabled, disabled);
        }
        CmdState {
            admin: Admin::load(dir, settings),
            control,
            distances: None,
            out: Vec::new(),
            forks: 0,
            scores: scoreboard::Scoreboard::load(dir),
            storage: data::Storage::load(dir),
            ips: HashMap::new(),
            seed: read_seed(dir),
            bars: bossbar::Bars::load(dir),
            borders,
            tick: tick::TickRate::default(),
            cameras: HashMap::new(),
            forced: forceload::ForcedLevels::load(dir),
            fns: functions::Functions::load(dir, function_level, features),
            adv: advcmd::Advancements::new(),
            stopwatches: stopwatch::Stopwatches::load(dir),
            waypoints: waypoint::Waypoints::default(),
            quota: 0,
            aborted: false,
            ret: None,
            no_result: false,
            silent_fail: false,
            prof: profiling::Profiling::default(),
            trace: None,
            depth: 0,
            trace_line: None,
            gametest: gametest::GameTests::load(dir),
            pending_chat: Vec::new(),
            signed: None,
            typist: None,
            damage_direct: None,
            mob_combat: HashMap::new(),
            empty_ticks: 0,
            conns: HashMap::new(),
            saved_away: Default::default(),
            block: None,
        }
    }

    /// Write the scoreboard, command storage and boss bars if they changed.
    pub fn save(&mut self) {
        self.scores.save();
        self.storage.save();
        self.bars.save();
        self.borders.save();
        self.forced.save();
        self.fns.save();
        self.stopwatches.save();
        self.gametest.save();
    }
}

/// The seed in `world_gen_settings.dat` (or an old level.dat's `WorldGenSettings`), else 0.
fn read_seed(dir: &std::path::Path) -> i64 {
    use crate::world::read_gzip_nbt;
    if let Ok(c) = read_gzip_nbt(&dir.join("data/minecraft/world_gen_settings.dat")) {
        if let Some(s) = c.compound("data").and_then(|d| d.int("seed")) {
            return s;
        }
    }
    read_gzip_nbt(&dir.join("level.dat")).ok().and_then(|c| c.compound("Data")?.compound("WorldGenSettings")?.int("seed")).unwrap_or(0)
}

/// A command's arguments for one source: the parsed stage and the tree to name them.
pub(super) struct Args<'a> {
    pub st: &'a Stage,
    pub tree: &'a Tree,
}

impl<'a> Args<'a> {
    pub fn get(&self, name: &str) -> Option<&'a Arg> {
        self.st.arg(self.tree, name)
    }
    pub fn has(&self, name: &str) -> bool {
        self.st.has(self.tree, name)
    }
    /// Node names, starting with the command's own name (`["gamemode", "creative"]`), also
    /// when the stage began at a redirect (`/xp add` gives `["experience", "add", ...]`).
    pub fn path(&self) -> Vec<&'a str> {
        let mut p = self.st.path(self.tree);
        if self.st.root != ROOT {
            p.insert(0, &self.tree.node(self.st.root).name);
        }
        p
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
            Arg::Str(s) | Arg::Id(s) | Arg::TagId(s) => Some(s),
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

    /// The permission level of a player (op level, or 0).
    pub(super) fn level_of(&self, id: i32) -> u8 {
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
            stores: Vec::new(),
            forked: false,
            returning: false,
            dim: p.snap.dim,
        })
    }

    pub(super) fn server_source(&self, origin: Origin) -> Source {
        let at = self.world.spawn_point();
        Source { origin, level: 4, entity: None, pos: at.pos.map(f64::from), rot: [0.0, 0.0], eyes: false, silent: false, stores: Vec::new(), forked: false, returning: false, dim: at.dim }
    }

    // ---------- running ----------

    /// A player typed a command.
    pub(super) fn player_command(&mut self, id: i32, line: &str) {
        // Only for this command, not for ones that plugins run on the way.
        let signed = self.cmd.signed.take();
        let Some(src) = self.player_source(id) else { return };
        if let Some(p) = self.players.get(&id) {
            log::info!("{} issued server command: /{line}", p.snap.name);
        }
        if !self.plugin_player_command(id, line) {
            return;
        }
        if self.try_plugin_command(Some(id), line) {
            return;
        }
        self.cmd.forks = 0;
        self.begin_chain();
        (self.cmd.signed, self.cmd.typist) = (signed, Some(id));
        self.run_command(src, line);
        (self.cmd.signed, self.cmd.typist) = (None, None);
        self.cmd.ret = None;
    }

    /// The console or RCON ran a command: returns the feedback lines.
    pub(super) fn console_command(&mut self, line: &str, rcon: bool) -> Vec<String> {
        let src = self.server_source(if rcon { Origin::Rcon } else { Origin::Console });
        self.cmd.out.clear();
        if self.try_plugin_command(None, line) {
            return std::mem::take(&mut self.cmd.out);
        }
        self.cmd.forks = 0;
        self.begin_chain();
        self.run_command(src, line);
        self.cmd.ret = None;
        std::mem::take(&mut self.cmd.out)
    }

    /// Parse and run one command line (a leading `/` is allowed). Returns the result.
    pub(super) fn run_command(&mut self, src: Source, line: &str) -> i32 {
        let line = line.strip_prefix('/').unwrap_or(line);
        // A player's permissions may give or take vanilla commands (`minecraft.command.*`).
        let own = self.own_command_tree(&src);
        let tree = own.as_deref().unwrap_or_else(|| tree());
        let ctx = ParseCtx::new(src.level).with_selectors(self.may_select(&src));
        match dispatch::parse(tree, line, &ctx) {
            Err(e) => {
                for l in dispatch::error_lines(&e, line) {
                    self.fail(&src, l);
                }
                0
            }
            Ok(stages) => self.execute_stages(tree, &stages, src),
        }
    }

    /// Run a parsed command: the `execute` stages (and aliases) shape the sources, then the
    /// last stage runs once for each.
    fn execute_stages(&mut self, tree: &Tree, stages: &[Stage], src: Source) -> i32 {
        // Each command counts its own forks.
        let outer_forks = std::mem::replace(&mut self.cmd.forks, 0);
        let r = self.execute_stages_inner(tree, stages, src);
        self.cmd.forks = outer_forks;
        r
    }

    fn execute_stages_inner(&mut self, tree: &Tree, stages: &[Stage], src: Source) -> i32 {
        let (last, mods) = stages.split_last().expect("a parse has a stage");
        let mut sources = vec![src];
        for st in mods {
            let mut next = Vec::new();
            let fork = execute::is_fork(tree, st);
            let forked = fork || sources.len() > 1 || sources.iter().any(|s| s.forked);
            for s in sources {
                match self.modify(tree, st, s.clone()) {
                    Ok(list) => next.extend(list),
                    Err(e) => {
                        self.trace_error(&e.msg);
                        if !forked {
                            self.fail(&s, e.msg);
                            return 0;
                        }
                    }
                }
            }
            sources = next;
            if fork || sources.len() > 1 {
                for s in &mut sources {
                    s.forked = true;
                }
            }
            if sources.is_empty() {
                return 0;
            }
        }
        let mut total = 0i32;
        let single = sources.len() == 1;
        for s in sources {
            self.cmd.forks += 1;
            let max = self.rules.int("max_command_forks").max(1) as usize;
            if self.cmd.forks > max || self.spend() {
                break;
            }
            self.cmd.no_result = false;
            self.cmd.silent_fail = false;
            let res = self.run_stage(tree, last, &s);
            let (mut ok, mut value) = match res {
                Ok(v) => {
                    // Vanilla traces the result of ordinary commands (not `function` or
                    // `return`, which run as custom executors).
                    if self.cmd.trace.is_some() && !matches!(last.command(tree), "function" | "return") {
                        if let (Some(line), Some(tr)) = (self.cmd.trace_line.clone(), self.cmd.trace.as_mut()) {
                            tr.on_return(self.cmd.depth, &line, v);
                        }
                    }
                    (true, v)
                }
                Err(e) => {
                    self.trace_error(&e.msg);
                    if !s.forked {
                        self.fail(&s, e.msg);
                    }
                    (false, 0)
                }
            };
            if std::mem::take(&mut self.cmd.silent_fail) {
                (ok, value) = (false, 0);
            }
            let no_result = std::mem::take(&mut self.cmd.no_result);
            if s.returning {
                // `return run`: the first branch's result ends the function.
                self.cmd.ret = Some(if no_result { (false, 0) } else { (ok, value) });
                return value;
            }
            if !no_result {
                self.apply_stores(&s, ok, value);
            }
            if self.cmd.ret.is_some() || self.cmd.aborted {
                return value;
            }
            if ok {
                // One source: the command's own result; forks: how many succeeded.
                total = if single { value } else { total + 1 };
            }
        }
        total
    }

    /// Run the executable stage of a command for one source.
    fn run_stage(&mut self, tree: &Tree, st: &Stage, src: &Source) -> CResult<i32> {
        // The command acts on the source's dimension.
        self.enter(src.dim);
        let a = Args { st, tree };
        let name = st.command(tree);
        match name {
            "execute" => self.execute_final(&a, src),
            "help" => self.cmd_help(&a, src),
            "list" => self.cmd_list(&a, src),
            "say" => self.cmd_say(&a, src),
            "me" => self.cmd_me(&a, src),
            "msg" | "tell" | "w" => self.cmd_msg(&a, src),
            "teammsg" | "tm" => self.cmd_teammsg(&a, src),
            "tellraw" => self.cmd_tellraw(&a, src),
            "seed" => self.cmd_seed(src),
            "version" => self.cmd_version(src),
            "stop" => self.cmd_stop(src),
            "save-all" => self.cmd_save_all(&a, src),
            "save-off" => self.cmd_save_toggle(src, false),
            "save-on" => self.cmd_save_toggle(src, true),
            "setidletimeout" => self.cmd_setidletimeout(&a, src),
            "random" => self.cmd_random(&a, src),
            "title" => self.cmd_title(&a, src),
            "playsound" => self.cmd_playsound(&a, src),
            "stopsound" => self.cmd_stopsound(&a, src),
            "transfer" => self.cmd_transfer(&a, src),
            "op" => self.cmd_op(&a, src),
            "deop" => self.cmd_deop(&a, src),
            "kick" => self.cmd_kick(&a, src),
            "ban" => self.cmd_ban(&a, src),
            "ban-ip" => self.cmd_ban_ip(&a, src),
            "banlist" => self.cmd_banlist(&a, src),
            "pardon" => self.cmd_pardon(&a, src),
            "pardon-ip" => self.cmd_pardon_ip(&a, src),
            "whitelist" => self.cmd_whitelist(&a, src),
            "gamerule" => self.cmd_gamerule(&a, src),
            "difficulty" => self.cmd_difficulty(&a, src),
            "gamemode" => self.cmd_gamemode(&a, src),
            "defaultgamemode" => self.cmd_defaultgamemode(&a, src),
            "teleport" | "tp" => self.cmd_teleport(&a, src),
            "give" => self.cmd_give(&a, src),
            "clear" => self.cmd_clear(&a, src),
            "kill" => self.cmd_kill(&a, src),
            "summon" => self.cmd_summon(&a, src),
            "particle" => self.cmd_particle(&a, src),
            "tick" => self.cmd_tick(&a, src),
            "attribute" => self.cmd_attribute(&a, src),
            "item" => self.cmd_item(&a, src),
            "recipe" => self.cmd_recipe(&a, src),
            "forceload" => self.cmd_forceload(&a, src),
            "loot" => self.cmd_loot(&a, src),
            "spectate" => self.cmd_spectate(&a, src),
            "ride" => self.cmd_ride(&a, src),
            "place" => self.cmd_place(&a, src),
            "test" => self.cmd_test(&a, src),
            "locate" => self.cmd_locate(&a, src),
            "fillbiome" => self.cmd_fillbiome(&a, src),
            "advancement" => self.cmd_advancement(&a, src),
            "stopwatch" => self.cmd_stopwatch(&a, src),
            "swing" => self.cmd_swing(&a, src),
            "dialog" => self.cmd_dialog(&a, src),
            "posteffect" => self.cmd_posteffect(&a, src),
            "compute" => self.cmd_compute(&a, src),
            "debug" => self.cmd_debug(&a, src),
            "perf" => self.cmd_perf(&a, src),
            "jfr" => self.cmd_jfr(&a, src),
            "fetchprofile" => self.cmd_fetchprofile(&a, src),
            "waypoint" => self.cmd_waypoint(&a, src),
            "experience" | "xp" => self.cmd_experience(&a, src),
            "effect" => self.cmd_effect(&a, src),
            "tag" => self.cmd_tag(&a, src),
            "setblock" => self.cmd_setblock(&a, src),
            "fill" => self.cmd_fill(&a, src),
            "clone" => self.cmd_clone(&a, src),
            "setworldspawn" => self.cmd_setworldspawn(&a, src),
            "worldborder" => self.cmd_worldborder(&a, src),
            "time" => self.cmd_time(&a, src),
            "weather" => self.cmd_weather(&a, src),
            "damage" => self.cmd_damage(&a, src),
            "enchant" => self.cmd_enchant(&a, src),
            "rotate" => self.cmd_rotate(&a, src),
            "spreadplayers" => self.cmd_spreadplayers(&a, src),
            "spawnpoint" => self.cmd_spawnpoint(&a, src),
            "function" => self.cmd_function(&a, src),
            "return" => self.cmd_return(&a, src),
            "schedule" => self.cmd_schedule(&a, src),
            "reload" => self.cmd_reload(&a, src),
            "datapack" => self.cmd_datapack(&a, src),
            "data" => self.cmd_data(&a, src),
            "scoreboard" => self.cmd_scoreboard(&a, src),
            "team" => self.cmd_team(&a, src),
            "trigger" => self.cmd_trigger(&a, src),
            "bossbar" => self.cmd_bossbar(&a, src),
            _ => Err(CmdError::new(Text::plain(format!("/{name} is not available on Flint yet")))),
        }
    }

    // ---------- feedback ----------

    /// Send a line to wherever this origin's feedback goes.
    pub(super) fn send_to(&mut self, origin: Origin, msg: Text) {
        match origin {
            Origin::Player(id) => {
                if let Some(p) = self.players.get(&id) {
                    p.send(Event::Message { text: Arc::new(msg), overlay: false });
                }
            }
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
            Origin::Console => self.cmd.admin.settings.broadcast_console_to_ops,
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
            self.send_to(src.origin, msg);
        }
    }

    /// Vanilla `sendFailure`: the message in red.
    pub(super) fn fail(&mut self, src: &Source, msg: Text) {
        if !src.silent {
            self.send_to(src.origin, Text::empty().append(msg).color("red"));
        }
    }

    /// How the source is named in admin broadcasts and /say.
    pub(super) fn source_name(&self, src: &Source) -> Text {
        match src.entity {
            Some(id) => self.display_name(id),
            None => match src.origin {
                Origin::Rcon => Text::plain("Rcon"),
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
        for p in self.players.all().filter(|p| Some(p.snap.id) != except) {
            let _ = p.tx.send(ev.clone());
        }
    }

    /// A chat message from a command (`/say`, `/me`). Vanilla resolves it on a future and
    /// sends it from the next server task, after the command (or tick) that ran it.
    pub(super) fn broadcast_chat(&mut self, line: crate::game::chat::Line) {
        self.cmd.pending_chat.push(line);
    }

    /// Send the chat messages commands queued (`PlayerList.broadcastChatMessage`).
    pub(in crate::game::sim) fn flush_chat(&mut self) {
        for line in std::mem::take(&mut self.cmd.pending_chat) {
            line.log();
            self.broadcast(Event::ChatLine(Arc::new(line)));
        }
    }

    /// A player's chat message (`handleChat`): a player chat packet to every Java player.
    /// `msg` is what plugins made of it; a signed message keeps what was signed next to it.
    pub(in crate::game::sim) fn player_chat(&mut self, id: i32, msg: String, signed: Option<Box<crate::game::chat::Signed>>) {
        use crate::game::chat;
        let Some(uuid) = self.players.get(&id).map(|p| p.snap.uuid) else { return };
        let mut line = chat::Line::new(chat::Kind::Chat, self.display_name(id), None, Text::plain(msg.clone()));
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

    /// A player's client asks how to complete a command (Java tab completion).
    pub(super) fn suggest(&mut self, id: i32, transaction: i32, text: &str) {
        let level = self.level_of(id);
        let line = text.strip_prefix('/').unwrap_or(text);
        let offset = (text.len() - line.len()) as u32;
        let (start, list) = match self.plugin_suggestions(id, line) {
            Some(r) => r,
            None => {
                let src = self.player_source(id);
                let own = src.as_ref().and_then(|src| self.own_command_tree(src));
                self.suggestions(line, level, own.as_deref().unwrap_or_else(|| tree()), src.map_or(Dim::Overworld, |s| s.dim))
            }
        };
        if let Some(p) = self.players.get(&id) {
            let len = line.chars().count() as u32 - start;
            p.send(Event::Suggestions { transaction, start: start + offset, len, list });
        }
    }

    /// Completions for the word being typed at the end of `line`: where it starts (in chars)
    /// and the candidates.
    fn suggestions(&self, line: &str, level: u8, tree: &Tree, dim: Dim) -> (u32, Vec<(String, Option<Text>)>) {
        let chars: Vec<char> = line.chars().collect();
        let start = chars.iter().rposition(|&c| c == ' ').map_or(0, |i| i + 1);
        let word: String = chars[start..].iter().collect();
        // The node the words before this one end at (a redirect continues at its target).
        let prefix: String = chars[..start].iter().collect();
        let last = if start == 0 { ROOT } else { dispatch::parse_prefix(tree, prefix.trim_end(), &ParseCtx::new(level)).last().copied().unwrap_or(ROOT) };
        let last = tree.node(last).redirect.unwrap_or(last);
        // The clock `/time` is about.
        let clock = || match prefix.split(' ').collect::<Vec<_>>()[..] {
            ["time", "of", clock, ..] => envattr::clock_by_id(clock),
            _ => crate::world::dimtype::get(dim).clock,
        };
        let mut out: Vec<String> = Vec::new();
        {
            for &c in &tree.node(last).children {
                let child = tree.node(c);
                if child.level > level {
                    continue;
                }
                match &child.kind {
                    crate::command::tree::Kind::Literal => out.push(child.name.to_string()),
                    crate::command::tree::Kind::Argument(_) if &*child.name == "timemarker" => out.extend(clock().into_iter().flat_map(Self::time_markers)),
                    crate::command::tree::Kind::Argument(_) if &*child.name == "timeline" => out.extend(clock().into_iter().flat_map(Self::timelines_of)),
                    crate::command::tree::Kind::Argument(parser) => out.extend(self.suggest_arg(&child.name, parser)),
                    _ => {}
                }
            }
        }
        out.retain(|s| s.starts_with(&word) || s.strip_prefix("minecraft:").is_some_and(|r| r.starts_with(&word)));
        out.sort();
        out.dedup();
        (start as u32, out.into_iter().map(|s| (s, None)).collect())
    }

    /// Candidates the server knows for an argument (the client completes the rest itself).
    fn suggest_arg(&self, name: &str, parser: &crate::command::tree::Parser) -> Vec<String> {
        use crate::command::tree::Parser as P;
        match parser {
            P::Objective => self.cmd.scores.objectives.iter().map(|o| o.name.clone()).collect(),
            P::Team => self.cmd.scores.teams.iter().map(|t| t.name.clone()).collect(),
            P::ScoreHolder { .. } | P::Entity { .. } | P::GameProfile => self.players.all().map(|p| p.snap.name.to_string()).collect(),
            P::ResourceLocation if name == "target" || name == "source" => self.cmd.storage.keys(),
            P::ResourceLocation if name == "sequence" => self.sequences.names(),
            P::Function => self.cmd.fns.suggestions(),
            // What `/summon` takes: clients list the game's own by themselves, and ask when there
            // are plugins' mobs among it.
            P::Resource(reg) if name == "entity" && reg.ends_with("entity_type") => {
                let games = crate::game::mob::types_gen::TYPES.iter().filter(|t| t.has(crate::game::mob::MobType::SUMMON)).map(|t| format!("minecraft:{}", t.name));
                games.chain(crate::plugin::content::get().into_iter().flat_map(|c| c.mobs()).map(|m| m.id.clone())).collect()
            }
            P::LootTable(_) => crate::game::loot::ids("loot_table"),
            P::LootModifier(_) => crate::game::loot::ids("item_modifier"),
            _ => Vec::new(),
        }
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
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Commands { level: self.cmd.admin.level(p.snap.uuid, &p.snap.name), tree });
        }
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
        let h = src.entity.and_then(|id| self.ent(id)).map(|e| e.eye).unwrap_or(0.0);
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
        let b = [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32];
        if !self.world.is_loaded(ChunkPos::of_block(b[0], b[2])) {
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
        match a.get(name) {
            Some(Arg::Pos2([x, z], false)) => Ok([x.resolve(src.pos[0]), z.resolve(src.pos[2])]),
            _ => Err(CmdError::key("argument.pos2d.incomplete")),
        }
    }

    /// A rotation argument (yaw, pitch) for this source.
    pub(super) fn arg_rot(&self, a: &Args, name: &str, src: &Source) -> Option<[f32; 2]> {
        match a.get(name)? {
            Arg::Pos2([y, p], _) => Some([y.resolve(src.rot[0] as f64) as f32, p.resolve(src.rot[1] as f64) as f32]),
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
