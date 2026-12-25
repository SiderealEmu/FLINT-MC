//! Command blocks: vanilla `CommandBlock` (impulse, chain and repeating), its block entity
//! (`CommandBlockEntity`, `BaseCommandBlock`) and the editor packet
//! (`handleSetCommandBlock`).
//!
//! Everything a command block knows lives in its block entity under vanilla's names
//! (`Command`, `SuccessCount`, `auto`, `powered`, `conditionMet`...), so saves, `/data`
//! and vanilla worlds agree. Nothing is cached: a block reads its data when a neighbour
//! changes or its tick comes up.
//!
//! Like vanilla, a command runs inside the level's block ticks. The one far-reaching step
//! is `cb_run` (it calls `run_command`, which may touch anything); the rest only reads and
//! writes the block itself and schedules its own tick.

use super::super::update::{P, fl, opposite, rel};
use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::kind;
use crate::nbt::{Compound, Tag};
use std::sync::OnceLock;

/// `CommandBlockEntity.Mode`, in the order the editor packet numbers them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::game::sim) enum Mode {
    /// Chain: runs when the block pointing at it ran.
    Sequence,
    /// Repeating: runs every tick while powered (or always active).
    Auto,
    /// Impulse: runs once when it gets powered.
    Redstone,
}

impl Mode {
    fn block(self) -> &'static str {
        match self {
            Mode::Sequence => "chain_command_block",
            Mode::Auto => "repeating_command_block",
            Mode::Redstone => "command_block",
        }
    }
}

/// The command block whose command is running: where its feedback goes
/// (`BaseCommandBlock.CloseableCommandBlockSource`).
pub(in crate::game::sim) struct Run {
    /// `TrackOutput`: without it the block hears nothing (`CommandSource.NULL`).
    track: bool,
    /// The block's name in `/say` and admin broadcasts ("@" unless renamed).
    name: Text,
    /// The last message it was sent (`LastOutput`).
    out: Option<Text>,
    /// Commands that succeeded (the source's callback).
    successes: i32,
}

/// Whether a kind of block runs commands.
pub(in crate::game::sim) fn is_command_block(kind: u16) -> bool {
    static ALL: std::sync::LazyLock<Vec<u16>> = std::sync::LazyLock::new(|| [Mode::Sequence, Mode::Auto, Mode::Redstone].iter().filter_map(|m| crate::data::blocks::registry().block(m.block()).map(|b| crate::game::kind::block(b.default))).collect());
    ALL.contains(&kind)
}

/// The saved fields of `BaseCommandBlock` and `CommandBlockEntity`.
#[derive(Clone, Debug, PartialEq)]
struct Cb {
    command: String,
    success: i32,
    name: Option<Tag>,
    track: bool,
    last_output: Option<Tag>,
    update_last: bool,
    /// The game time of the last run, -1 for never.
    last_exec: i64,
    powered: bool,
    condition_met: bool,
    auto: bool,
}

fn flag(c: &Compound, k: &str, default: bool) -> bool {
    c.bool(k).unwrap_or(default)
}

impl Cb {
    /// `loadAdditional`: missing fields take vanilla's defaults.
    fn read(c: &Compound) -> Cb {
        let track = flag(c, "TrackOutput", true);
        let update_last = flag(c, "UpdateLastExecution", true);
        Cb {
            command: c.str("Command").unwrap_or("").to_string(),
            success: c.int("SuccessCount").unwrap_or(0) as i32,
            name: c.get("CustomName").cloned(),
            track,
            last_output: if track { c.get("LastOutput").cloned() } else { None },
            update_last,
            last_exec: if update_last { c.long("LastExecution").unwrap_or(-1) } else { -1 },
            powered: flag(c, "powered", false),
            condition_met: flag(c, "conditionMet", false),
            auto: flag(c, "auto", false),
        }
    }

    /// `saveAdditional`.
    fn write(&self, c: &mut Compound) {
        c.insert("Command", Tag::String(self.command.clone()));
        c.insert("SuccessCount", Tag::Int(self.success));
        c.remove("CustomName");
        if let Some(n) = &self.name {
            c.insert("CustomName", n.clone());
        }
        c.insert("TrackOutput", Tag::Byte(self.track as i8));
        c.remove("LastOutput");
        if let (true, Some(o)) = (self.track, &self.last_output) {
            c.insert("LastOutput", o.clone());
        }
        c.insert("UpdateLastExecution", Tag::Byte(self.update_last as i8));
        c.remove("LastExecution");
        if self.update_last && self.last_exec != -1 {
            c.insert("LastExecution", Tag::Long(self.last_exec));
        }
        c.insert("powered", Tag::Byte(self.powered as i8));
        c.insert("conditionMet", Tag::Byte(self.condition_met as i8));
        c.insert("auto", Tag::Byte(self.auto as i8));
    }
}

/// The block indices of the impulse, chain and repeating command blocks.
fn indices() -> &'static [u16; 3] {
    static I: OnceLock<[u16; 3]> = OnceLock::new();
    I.get_or_init(|| {
        let r = registry();
        [Mode::Redstone, Mode::Sequence, Mode::Auto].map(|m| r.block(m.block()).map_or(u16::MAX, |b| r.block_index(b.base)))
    })
}

/// Which command block a state is, if any (three compares for every other block).
#[inline]
pub(in crate::game::sim) fn mode_of(state: u16) -> Option<Mode> {
    let b = kind::block(state);
    let i = indices();
    if b == i[0] {
        Some(Mode::Redstone)
    } else if b == i[1] {
        Some(Mode::Sequence)
    } else if b == i[2] {
        Some(Mode::Auto)
    } else {
        None
    }
}

fn conditional(state: u16) -> bool {
    registry().prop(state, "conditional") == Some("true")
}

fn facing(state: u16) -> u8 {
    registry().prop(state, "facing").and_then(crate::game::place::dir_by_name).unwrap_or(2)
}

/// `Direction.toYRot`: up and down count as east.
fn facing_yaw(dir: u8) -> f32 {
    match dir {
        2 => 180.0,
        3 => 0.0,
        4 => 90.0,
        _ => 270.0,
    }
}

/// The wall clock as vanilla stamps it on `LastOutput` ("[HH:mm:ss] "). Display only:
/// nothing in the game reads it back as a time.
fn stamp() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) % 86400;
    format!("[{:02}:{:02}:{:02}] ", secs / 3600, secs / 60 % 60, secs % 60)
}

/// A text the way vanilla's component codec stores it: a plain literal is a string, and so
/// is a plain argument of a translation, unless it is a whole number (vanilla passes
/// counts and scores as numbers; a name made of digits alone is the one case this gets
/// wrong, and only in how `/data get` prints `LastOutput`).
fn stored(t: Tag, arg: bool) -> Tag {
    let plain = |s: String| match s.parse::<i32>() {
        Ok(n) if arg && n.to_string() == s => Tag::Int(n),
        _ => Tag::String(s),
    };
    match t {
        Tag::Compound(mut c) => {
            if let ([(k, Tag::String(_))], true) = (c.0.as_slice(), c.0.len() == 1) {
                if k == "text" {
                    let Some((_, Tag::String(text))) = c.0.pop() else { unreachable!() };
                    return plain(text);
                }
            }
            for (k, v) in c.0.iter_mut() {
                if let (true, Tag::List(_, items)) = (k == "extra" || k == "with", v) {
                    for i in items.iter_mut() {
                        *i = stored(std::mem::replace(i, Tag::Byte(0)), k == "with");
                    }
                }
            }
            Tag::Compound(c)
        }
        Tag::String(s) => plain(s),
        other => other,
    }
}

/// `/data get block` shows the fields vanilla always saves.
pub(super) fn data_defaults(c: &mut Compound) {
    let mut full = Compound::new();
    Cb::read(c).write(&mut full);
    for (k, v) in full.0 {
        if c.get(&k).is_none() {
            c.insert(k, v);
        }
    }
}

impl Sim {
    fn cb_at(&self, p: P) -> Option<(Compound, Cb)> {
        let c = self.world.block_entity(p[0], p[1], p[2])?;
        let cb = Cb::read(&c);
        Some((c, cb))
    }

    fn cb_put(&mut self, p: P, mut c: Compound, cb: &Cb) {
        cb.write(&mut c);
        self.world.set_block_entity(p[0], p[1], p[2], "command_block", c);
    }

    /// `canUseGameMasterBlocks`: a creative-mode operator of level 2 or more.
    pub(in crate::game::sim) fn game_master(&self, id: i32) -> bool {
        self.players.get(&id).is_some_and(|p| p.gamemode == 1) && self.level_of(id) >= 2
    }

    /// `CommandBlockEntity.markConditionMet`: a conditional block needs the command block
    /// behind it to have succeeded.
    fn cb_condition(&self, state: u16, p: P) -> bool {
        if !conditional(state) {
            return true;
        }
        let behind = rel(p, opposite(facing(state)));
        mode_of(self.bs(behind)).is_some() && self.world.block_entity(behind[0], behind[1], behind[2]).is_some_and(|c| c.int("SuccessCount").unwrap_or(0) > 0)
    }

    /// `CommandBlockEntity.scheduleTick`.
    fn cb_schedule(&mut self, state: u16, p: P, c: Compound, mut cb: Cb) {
        cb.condition_met = self.cb_condition(state, p);
        self.cb_put(p, c, &cb);
        self.schedule_block(p, kind::block(state), 1, 0);
    }

    /// `CommandBlock.neighborChanged`.
    pub(in crate::game::sim) fn command_block_neighbor_changed(&mut self, state: u16, p: P) {
        if let Some(mode) = mode_of(state) {
            let powered = self.has_neighbor_signal(p);
            self.cb_set_powered(state, mode, p, powered);
        }
    }

    /// `CommandBlock.setPoweredAndUpdate`: an impulse or repeating block that just got
    /// powered runs on the next tick.
    fn cb_set_powered(&mut self, state: u16, mode: Mode, p: P, powered: bool) {
        let Some((c, mut cb)) = self.cb_at(p) else { return };
        if cb.powered == powered {
            return;
        }
        cb.powered = powered;
        if powered && !cb.auto && mode != Mode::Sequence {
            self.cb_schedule(state, p, c, cb);
        } else {
            self.cb_put(p, c, &cb);
        }
    }

    /// `CommandBlock.tick`. True when the block was a command block.
    pub(in crate::game::sim) fn command_block_tick(&mut self, state: u16, p: P) -> bool {
        let Some(mode) = mode_of(state) else { return false };
        let Some((c, mut cb)) = self.cb_at(p) else { return true };
        let command_set = !cb.command.is_empty();
        match mode {
            Mode::Auto => {
                // What it found the last time decides whether it runs now.
                let met = std::mem::replace(&mut cb.condition_met, self.cb_condition(state, p));
                if !met && conditional(state) {
                    cb.success = 0;
                }
                self.cb_put(p, c, &cb);
                if met {
                    self.cb_execute(state, p, command_set);
                }
                // The command may have changed this very block.
                if self.cb_at(p).is_some_and(|(_, cb)| cb.powered || cb.auto) {
                    self.schedule_block(p, kind::block(state), 1, 0);
                }
            }
            Mode::Redstone => {
                if cb.condition_met {
                    self.cb_execute(state, p, command_set);
                } else if conditional(state) {
                    cb.success = 0;
                    self.cb_put(p, c, &cb);
                }
            }
            Mode::Sequence => {}
        }
        self.update_neighbour_for_output_signal(p, kind::block(state));
        true
    }

    /// `CommandBlock.execute`: run the command, then the chain it points at.
    fn cb_execute(&mut self, state: u16, p: P, command_set: bool) {
        if command_set {
            self.cb_perform(p);
        } else if let Some((c, mut cb)) = self.cb_at(p) {
            cb.success = 0;
            self.cb_put(p, c, &cb);
        }
        self.cb_chain(p, facing(state));
    }

    /// `CommandBlock.executeChain`: follow chain command blocks, each in the direction the
    /// last one faces, at most `max_command_sequence_length` of them.
    fn cb_chain(&mut self, start: P, mut dir: u8) {
        let limit = self.rules.int("max_command_sequence_length");
        let mut left = limit;
        let mut p = start;
        loop {
            let go = left > 0;
            left -= 1;
            if !go {
                break;
            }
            p = rel(p, dir);
            let state = self.bs(p);
            if mode_of(state) != Some(Mode::Sequence) {
                break;
            }
            let Some((c, mut cb)) = self.cb_at(p) else { break };
            if cb.powered || cb.auto {
                cb.condition_met = self.cb_condition(state, p);
                let met = cb.condition_met;
                if !met && conditional(state) {
                    cb.success = 0;
                }
                self.cb_put(p, c, &cb);
                if met {
                    if !self.cb_perform(p) {
                        break;
                    }
                    self.update_neighbour_for_output_signal(p, kind::block(state));
                }
            }
            dir = facing(state);
        }
        if left <= 0 {
            log::warn!("Command Block chain tried to execute more than {} steps!", limit.max(0));
        }
    }

    /// `BaseCommandBlock.performCommand`. False when the block already ran this tick (a
    /// chain looping back on itself stops there).
    fn cb_perform(&mut self, p: P) -> bool {
        let Some((c, mut cb)) = self.cb_at(p) else { return false };
        let now = self.world.game_time() as i64;
        if now == cb.last_exec {
            return false;
        }
        if cb.command.eq_ignore_ascii_case("Searge") {
            cb.last_output = Some(Tag::String("#itzlipofutzli".into()));
            cb.success = 1;
            self.cb_put(p, c, &cb);
            return true;
        }
        cb.success = 0;
        let run = self.rules.bool("command_blocks_work") && !cb.command.is_empty();
        if run {
            cb.last_output = None;
        }
        // Stored before the command runs: a command reading this block sees the count at 0.
        self.cb_put(p, c, &cb);
        if run {
            let (successes, out) = self.cb_run(p, &cb);
            // The command may have rewritten or removed this block: count on what is there.
            let Some(now_there) = self.cb_at(p).filter(|_| mode_of(self.bs(p)).is_some()) else { return true };
            let (c, mut cb) = now_there;
            cb.success += successes;
            if let Some(o) = out {
                cb.last_output = Some(o);
            }
            cb.last_exec = if cb.update_last { now } else { -1 };
            self.cb_put(p, c, &cb);
        } else if let Some((c, mut cb)) = self.cb_at(p) {
            cb.last_exec = if cb.update_last { now } else { -1 };
            self.cb_put(p, c, &cb);
        }
        true
    }

    /// Run a command block's command as the block (`createCommandSourceStack`: level 2, at
    /// the block's centre, looking where it faces). Returns how many commands succeeded and
    /// the last message the block was sent.
    ///
    /// The far-reaching step: the command may change any level. On return the block's own
    /// level is the active one again.
    fn cb_run(&mut self, p: P, cb: &Cb) -> (i32, Option<Tag>) {
        let dim = self.world.dim();
        let yaw = facing_yaw(facing(self.bs(p)));
        let src = Source {
            origin: Origin::Block,
            level: 2,
            entity: None,
            pos: [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5],
            rot: [yaw, 0.0],
            eyes: false,
            silent: false,
            told: Default::default(),
            dim,
        };
        let name = cb.name.clone().map_or_else(|| Text::plain("@"), Text);
        self.run_as_command_block(src, &cb.command, cb.track, name)
    }

    /// Run `command` from `src` as a command block runs its own (`performPrefixedCommand`
    /// with the block as the command source, used by command block minecarts too): messages
    /// become its last output when it tracks output, and every command that succeeds is
    /// counted (the source's callback). Returns that count and the last message.
    ///
    /// The far-reaching step: the command may change any level. On return the caller's
    /// level is the active one again.
    pub(in crate::game::sim) fn run_as_command_block(&mut self, mut src: Source, command: &str, track: bool, name: Text) -> (i32, Option<Tag>) {
        let dim = self.world.dim();
        src.origin = Origin::Block;
        src.told = chain::counted();
        let outer = self.cmd.block.replace(Run { track, name, out: None, successes: 0 });
        let (cause, behind) = (self.plugins.cause, self.plugins.behind);
        self.with_whole_level(|s| s.own_chain(|s| s.run_command(src, command)));
        (self.plugins.cause, self.plugins.behind) = (cause, behind);
        self.enter(dim);
        let run = std::mem::replace(&mut self.cmd.block, outer);
        run.map_or((0, None), |r| (r.successes, r.out.map(|t| t.0)))
    }

    // ---------- the running block as a command source ----------

    /// A message for the running command block (`sendSystemMessage`): it keeps the last one.
    pub(super) fn cb_message(&mut self, msg: Text) {
        if let Some(run) = self.cmd.block.as_mut().filter(|r| r.track) {
            run.out = Some(Text(stored(Text::plain(stamp()).append(msg).0, false)));
        }
    }

    /// One command of the running block succeeded.
    pub(super) fn cb_success(&mut self) {
        if let Some(run) = self.cmd.block.as_mut() {
            run.successes += 1;
        }
    }

    /// `acceptsSuccess`, `acceptsFailure` and `shouldInformAdmins` hang on `TrackOutput`.
    pub(super) fn cb_tracks(&self) -> bool {
        self.cmd.block.as_ref().is_some_and(|r| r.track)
    }

    pub(super) fn cb_name(&self) -> Text {
        self.cmd.block.as_ref().map_or_else(|| Text::plain("@"), |r| r.name.clone())
    }

    // ---------- placing and loading ----------

    /// A command block's data was loaded while it stands in the world (`/setblock` and
    /// `/data` with NBT, `/clone`, templates, items with block data): vanilla's
    /// `loadAdditional` ends in `setAutomatic`, so a block that became always active starts
    /// to tick. `was_auto` is what it was before (None: a new block entity).
    pub(in crate::game::sim) fn command_block_loaded(&mut self, p: P, was_auto: Option<bool>) {
        let state = self.bs(p);
        let Some(mode) = mode_of(state) else { return };
        let Some((c, cb)) = self.cb_at(p) else { return };
        let was_auto = was_auto.unwrap_or(mode == Mode::Sequence);
        if !was_auto && cb.auto && !cb.powered && mode != Mode::Sequence {
            self.cb_schedule(state, p, c, cb);
        }
    }

    /// What `command_block_loaded` needs to know before new data is written at `p` as a
    /// block of `state`: the `auto` the block entity object would have.
    pub(in crate::game::sim) fn command_block_auto(&self, p: P, state: u16) -> Option<bool> {
        let old = self.bs(p);
        if mode_of(state).is_some() && kind::block(old) == kind::block(state) { self.cb_at(p).map(|(_, cb)| cb.auto) } else { None }
    }

    /// `CommandBlock.setPlacedBy`: a block placed by hand tracks output if the world sends
    /// command feedback, and looks for power at once.
    pub(in crate::game::sim) fn command_block_placed(&mut self, p: P, stack: &ItemStack) {
        let state = self.bs(p);
        let Some(mode) = mode_of(state) else { return };
        let Some((c, mut cb)) = self.cb_at(p) else { return };
        if stack.component("block_entity_data").is_none() {
            cb.track = self.rules.bool("send_command_feedback");
            cb.auto = mode == Mode::Sequence;
            self.cb_put(p, c, &cb);
        }
        let powered = self.has_neighbor_signal(p);
        self.cb_set_powered(state, mode, p, powered);
    }

    /// `CommandBlock.getAnalogOutputSignal`: comparators read the success count.
    pub(in crate::game::sim) fn command_block_signal(&self, p: P) -> i32 {
        self.world.block_entity(p[0], p[1], p[2]).and_then(|c| c.int("SuccessCount")).unwrap_or(0) as i32
    }

    // ---------- players ----------

    /// `CommandBlock.useWithoutItem`: a game master gets the block's data (the Java client
    /// opens the editor itself and fills it from this). False: the click passes on.
    pub(in crate::game::sim) fn command_block_use(&self, id: i32, p: P, state: u16) -> bool {
        if mode_of(state).is_none() || !self.game_master(id) {
            return false;
        }
        let Some((_, cb)) = self.cb_at(p) else { return false };
        let mut data = Compound::new();
        cb.write(&mut data);
        if let Some(pl) = self.players.get(&id) {
            pl.send(Event::Cmd(Arc::new(CmdEvent::CommandBlock { pos: p, state, data: Arc::new(data) })));
        }
        true
    }

    /// `handleSetCommandBlock`: the editor's Done button. `mode` is the packet's enum
    /// (0 chain, 1 repeating, 2 impulse).
    pub(in crate::game::sim) fn set_command_block(&mut self, id: i32, p: P, command: String, mode: u8, track: bool, cond: bool, automatic: bool) {
        let tell = |s: &Sim, t: Text| {
            if let Some(pl) = s.players.get(&id) {
                pl.send(Event::Message { text: Arc::new(t), overlay: false });
            }
        };
        if !self.game_master(id) {
            tell(self, Text::key("advMode.notAllowed"));
            return;
        }
        if !self.world.is_loaded(crate::world::ChunkPos::of_block(p[0], p[2])) {
            return;
        }
        let current = self.bs(p);
        let Some(old_mode) = mode_of(current) else { return };
        let Some((c, mut cb)) = self.cb_at(p) else { return };
        let mode = match mode {
            0 => Mode::Sequence,
            1 => Mode::Auto,
            _ => Mode::Redstone,
        };
        let r = registry();
        let Some(base) = r.block(mode.block()) else { return };
        let mut state = r.with_prop(base.default, "facing", r.prop(current, "facing").unwrap_or("north"));
        state = r.with_prop(state, "conditional", if cond { "true" } else { "false" });
        if state != current {
            // Vanilla keeps the block entity through the change of block (flag 2: no
            // neighbour updates); it is written back below.
            self.set_block_flags(p, state, fl::CLIENTS);
        }
        // `setCommand` resets the count.
        cb.command = command.clone();
        cb.success = 0;
        cb.track = track;
        if !track {
            cb.last_output = None;
        }
        // `setAutomatic`, then `onModeSwitch`: both may start the block.
        let was_auto = std::mem::replace(&mut cb.auto, automatic);
        let start = (!was_auto && automatic && !cb.powered && mode != Mode::Sequence) || (old_mode != mode && mode == Mode::Auto && (cb.powered || cb.auto));
        if start {
            self.cb_schedule(state, p, c, cb);
        } else {
            self.cb_put(p, c, &cb);
        }
        if !command.is_empty() {
            let key = if self.rules.bool("command_blocks_work") { "advMode.setCommand.success" } else { "advMode.setCommand.disabled" };
            tell(self, Text::tr(key, vec![Text::plain(command)]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::environment_tests::join;
    use super::super::super::redstone_tests::sim;
    use super::*;

    fn cb(s: &Sim, p: P) -> Cb {
        s.cb_at(p).expect("a command block").1
    }

    /// A command block at `p` holding `nbt` (SNBT), set the way `/setblock` does.
    fn place(s: &mut Sim, p: P, block: &str, nbt: &str) {
        let out = s.console_command(&format!("setblock {} {} {} {block}{nbt}", p[0], p[1], p[2]), false);
        assert!(out.iter().any(|l| l.starts_with("Changed the block")), "{out:?}");
    }

    fn score(s: &mut Sim, who: &str) -> String {
        s.console_command(&format!("scoreboard players get {who} t"), false).join(" ")
    }

    fn setup(name: &str) -> super::super::super::redstone_tests::TestSim {
        let mut s = sim(name);
        s.console_command("scoreboard objectives add t dummy", false);
        s
    }

    #[test]
    fn impulse_block_runs_once_when_powered() {
        let mut s = setup("cb-impulse");
        place(&mut s, [0, -60, 0], "command_block", "{Command:\"scoreboard players add a t 1\"}");
        s.run(3);
        assert!(score(&mut s, "a").contains("Can't get value"), "nothing ran without power");
        s.console_command("setblock 0 -59 0 redstone_block", false);
        assert!(cb(&s, [0, -60, 0]).powered && cb(&s, [0, -60, 0]).condition_met);
        s.run(5);
        assert!(score(&mut s, "a").contains("a has 1 "), "{}", score(&mut s, "a"));
        let b = cb(&s, [0, -60, 0]);
        assert_eq!(b.success, 1);
        assert!(b.last_exec >= 0 && b.last_output.is_some());
        // Losing and regaining power runs it again.
        s.console_command("setblock 0 -59 0 air", false);
        assert!(!cb(&s, [0, -60, 0]).powered);
        s.console_command("setblock 0 -59 0 redstone_block", false);
        s.run(2);
        assert!(score(&mut s, "a").contains("a has 2 "));
    }

    #[test]
    fn chains_follow_facing_and_conditions() {
        let mut s = setup("cb-chain");
        place(&mut s, [0, -60, 0], "command_block[facing=east]", "{Command:\"scoreboard players set a t 1\"}");
        place(&mut s, [1, -60, 0], "chain_command_block[facing=east]", "{Command:\"scoreboard players add a t 10\",auto:1b}");
        // Fails: the conditional block after it is skipped, the one after that still runs.
        place(&mut s, [2, -60, 0], "chain_command_block[facing=east]", "{Command:\"scoreboard players get nobody t\",auto:1b}");
        place(&mut s, [3, -60, 0], "chain_command_block[facing=east,conditional=true]", "{Command:\"scoreboard players add a t 100\",auto:1b,SuccessCount:5}");
        place(&mut s, [4, -60, 0], "chain_command_block[facing=up]", "{Command:\"scoreboard players add a t 1000\",auto:1b}");
        // Not always active and not powered: skipped, but the chain goes on through it.
        place(&mut s, [4, -59, 0], "chain_command_block[facing=west]", "{Command:\"scoreboard players add a t 10000\"}");
        place(&mut s, [3, -59, 0], "chain_command_block[facing=west]", "{Command:\"scoreboard players add a t 100000\",auto:1b}");
        s.console_command("setblock 0 -59 0 redstone_block", false);
        s.run(3);
        assert!(score(&mut s, "a").contains("a has 101011 "), "{}", score(&mut s, "a"));
        assert_eq!(cb(&s, [2, -60, 0]).success, 0);
        assert_eq!(cb(&s, [3, -60, 0]).success, 0, "a skipped conditional block loses its count");
        assert!(!cb(&s, [3, -60, 0]).condition_met);
    }

    #[test]
    fn repeating_blocks_run_every_tick_while_active() {
        let mut s = setup("cb-repeat");
        s.console_command("scoreboard players set r t 0", false);
        // `auto` in the tag starts it at once (`loadAdditional` ends in `setAutomatic`).
        place(&mut s, [0, -60, 0], "repeating_command_block", "{Command:\"scoreboard players add r t 1\",auto:1b}");
        s.run(10);
        assert!(score(&mut s, "r").contains("r has 10 "), "{}", score(&mut s, "r"));
        s.console_command("data merge block 0 -60 0 {auto:0b}", false);
        s.run(5);
        assert!(score(&mut s, "r").contains("r has 11 "), "one more tick was already scheduled: {}", score(&mut s, "r"));
        s.console_command("data merge block 0 -60 0 {auto:1b}", false);
        s.run(5);
        assert!(score(&mut s, "r").contains("r has 16 "), "{}", score(&mut s, "r"));
    }

    #[test]
    fn the_rule_and_the_same_tick_guard_stop_commands() {
        let mut s = setup("cb-rule");
        s.console_command("gamerule command_blocks_work false", false);
        place(&mut s, [0, -60, 0], "command_block", "{Command:\"scoreboard players add a t 1\"}");
        s.console_command("setblock 0 -59 0 redstone_block", false);
        s.run(3);
        assert!(score(&mut s, "a").contains("Can't get value"));
        assert!(cb(&s, [0, -60, 0]).last_exec >= 0, "it still counts as run");
        // A chain that loops back on itself stops at the block that already ran this tick.
        s.console_command("gamerule command_blocks_work true", false);
        place(&mut s, [5, -60, 0], "command_block[facing=east]", "{Command:\"scoreboard players add l t 1\"}");
        place(&mut s, [6, -60, 0], "chain_command_block[facing=west]", "{Command:\"scoreboard players add l t 1\",auto:1b}");
        s.console_command("setblock 5 -59 0 redstone_block", false);
        s.run(3);
        assert!(score(&mut s, "l").contains("l has 2 "), "{}", score(&mut s, "l"));
    }

    #[test]
    fn output_is_kept_unless_tracking_is_off() {
        let mut s = setup("cb-output");
        place(&mut s, [0, -60, 0], "command_block", "{Command:\"scoreboard players set a t 7\",CustomName:\"Bob\"}");
        place(&mut s, [2, -60, 0], "command_block", "{Command:\"scoreboard players set b t 7\",TrackOutput:0b}");
        place(&mut s, [4, -60, 0], "command_block", "{Command:\"nonsense\"}");
        place(&mut s, [6, -60, 0], "command_block", "{Command:\"Searge\"}");
        for x in [0, 2, 4, 6] {
            s.console_command(&format!("setblock {x} -59 0 redstone_block"), false);
        }
        s.run(3);
        let text = |s: &Sim, x: i32| cb(s, [x, -60, 0]).last_output.map(|t| Text(t).to_plain());
        let out = text(&s, 0).expect("output");
        assert!(out.starts_with('[') && out.ends_with("] Set [t] for a to 7"), "{out}");
        assert_eq!(text(&s, 2), None);
        assert_eq!(cb(&s, [2, -60, 0]).success, 1, "it ran all the same");
        assert!(text(&s, 4).is_some_and(|t| t.ends_with("nonsense<--[HERE]")), "{:?}", text(&s, 4));
        assert_eq!(cb(&s, [4, -60, 0]).success, 0);
        assert_eq!(text(&s, 6).as_deref(), Some("#itzlipofutzli"));
        // Vanilla stores plain arguments as strings and numbers.
        let Some(Tag::Compound(c)) = cb(&s, [0, -60, 0]).last_output else { panic!("a compound") };
        let Some(Tag::Compound(msg)) = c.list("extra").and_then(|e| e.first()) else { panic!("the message") };
        let with = msg.list("with").expect("arguments");
        assert_eq!(with[1], Tag::String("a".into()));
        assert_eq!(with[2], Tag::Int(7));
    }

    #[test]
    fn comparators_read_the_success_count() {
        let mut s = setup("cb-comparator");
        place(&mut s, [0, -60, 0], "command_block", "{Command:\"scoreboard players set a t 1\"}");
        assert_eq!(s.command_block_signal([0, -60, 0]), 0);
        s.console_command("setblock 0 -59 0 redstone_block", false);
        s.run(3);
        let state = s.bs([0, -60, 0]);
        assert_eq!(s.analog_signal(state, [0, -60, 0]), 1);
    }

    #[test]
    fn new_chain_blocks_are_always_active_and_tags_replace_everything() {
        let mut s = setup("cb-defaults");
        s.console_command("setblock 0 -60 0 chain_command_block", false);
        assert!(cb(&s, [0, -60, 0]).auto, "vanilla's newBlockEntity");
        s.console_command("setblock 2 -60 0 command_block", false);
        assert!(!cb(&s, [2, -60, 0]).auto);
        // With a tag the block entity is loaded from the tag alone.
        place(&mut s, [0, -60, 0], "chain_command_block", "{Command:\"say x\"}");
        assert!(!cb(&s, [0, -60, 0]).auto);
        place(&mut s, [0, -60, 0], "chain_command_block", "{TrackOutput:0b}");
        assert_eq!(cb(&s, [0, -60, 0]).command, "");
        let shown = s.console_command("data get block 2 -60 0", false).join(" ");
        for key in ["Command: \"\"", "SuccessCount: 0", "TrackOutput: 1b", "UpdateLastExecution: 1b", "auto: 0b", "powered: 0b", "conditionMet: 0b"] {
            assert!(shown.contains(key), "{key} in {shown}");
        }
    }

    #[test]
    fn only_game_masters_edit_command_blocks() {
        let mut s = setup("cb-editor");
        let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
        place(&mut s, [2, -60, 0], "command_block[facing=up]", "{Command:\"say old\"}");
        let said = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>| {
            let mut out = Vec::new();
            while let Ok(e) = rx.try_recv() {
                if let Event::Message { text, .. } = &*e {
                    out.push(text.to_plain());
                }
            }
            out
        };
        // Creative, but no operator.
        s.players.get_mut(&id).unwrap().gamemode = 1;
        said(&mut rx);
        s.set_command_block(id, [2, -60, 0], "say new".into(), 1, true, true, false);
        assert_eq!(cb(&s, [2, -60, 0]).command, "say old");
        assert_eq!(said(&mut rx), ["Must be an opped player in creative mode"]);
        assert!(!s.command_block_use(id, [2, -60, 0], s.bs([2, -60, 0])), "the click passes on");
        // An operator in creative mode.
        let (uuid, name) = (s.players[&id].snap.uuid, s.players[&id].snap.name.clone());
        s.cmd.admin.ops.push(super::super::admin::OpEntry { uuid, name: name.to_string(), level: 2, bypasses_limit: false });
        assert!(s.command_block_use(id, [2, -60, 0], s.bs([2, -60, 0])));
        s.set_command_block(id, [2, -60, 0], "scoreboard players add e t 1".into(), 1, false, true, true);
        let state = s.bs([2, -60, 0]);
        assert_eq!(mode_of(state), Some(Mode::Auto));
        assert_eq!((registry().prop(state, "facing"), registry().prop(state, "conditional")), (Some("up"), Some("true")));
        let b = cb(&s, [2, -60, 0]);
        assert!(b.auto && !b.track && b.command == "scoreboard players add e t 1");
        assert_eq!(said(&mut rx), ["Command set: scoreboard players add e t 1"]);
        // Always active and conditional with nothing behind it: it ticks, but never runs.
        s.run(3);
        assert!(score(&mut s, "e").contains("Can't get value"));
        s.set_command_block(id, [2, -60, 0], "scoreboard players add e t 1".into(), 1, false, false, true);
        s.run(3);
        assert!(score(&mut s, "e").contains("e has "), "{}", score(&mut s, "e"));
        // The screens of test blocks open for game masters alone; others click on with what they hold.
        for (x, b) in [(6, "test_block"), (8, "test_instance_block")] {
            place(&mut s, [x, -60, 0], b, "{}");
            let state = s.bs([x, -60, 0]);
            assert!(s.game_master_block_use(id, [x, -60, 0], state), "{b}");
            s.players.get_mut(&id).unwrap().gamemode = 0;
            assert!(!s.game_master_block_use(id, [x, -60, 0], state), "{b}");
            s.players.get_mut(&id).unwrap().gamemode = 1;
        }
    }

    #[test]
    fn a_conditional_repeating_block_goes_by_what_it_last_found() {
        let mut s = setup("cb-last-found");
        place(&mut s, [3, -60, 0], "command_block[facing=up]", "{SuccessCount:1}");
        place(&mut s, [4, -60, 0], "repeating_command_block[facing=east,conditional=true]", "{Command:\"scoreboard players add r t 1\",auto:1b}");
        let count = |s: &mut Sim| score(s, "r").split(' ').find_map(|w| w.parse::<i32>().ok()).unwrap_or(0);
        s.run(4);
        let n = count(&mut s);
        assert!(n > 1, "{n}");
        s.console_command("data merge block 3 -60 0 {SuccessCount:0}", false);
        s.run(1);
        assert_eq!(count(&mut s), n + 1, "once more");
        assert_eq!(cb(&s, [4, -60, 0]).success, 1);
        s.run(3);
        assert_eq!((count(&mut s), cb(&s, [4, -60, 0]).success), (n + 1, 0));
    }
}
